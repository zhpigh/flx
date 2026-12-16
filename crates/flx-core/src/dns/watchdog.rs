//! Lightweight zero-dependency Smart DNS / Fake-IP self-healing watchdog (`DnsHealthWatchdog`).
//!
//! Detects upstream DNS timeouts, poisoned/bogon answers for public domains, and Fake-IP
//! (`198.18.0.0/15`) loopback pollution; automatically fails over to clean `BootstrapResolver`
//! upstreams and switches back to primary upstreams once consecutive clean probes recover.
//! All wire-facing types follow RSI #06 (Serialize-only).

use std::net::{IpAddr, Ipv4Addr};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};

pub use crate::dns::types::{
    DEFAULT_DNS_FAILURE_THRESHOLD, DEFAULT_DNS_FALLBACK_COOLDOWN, DEFAULT_DNS_RECOVERY_PROBES,
    DnsAnomalyKind, DnsHealthSnapshot, DnsHealthState, DnsWatchdogConfig,
};

const MAX_DNS_FALLBACK_COOLDOWN_SECS: u64 = 86_400;

#[derive(Debug)]
struct WatchdogInner {
    config: DnsWatchdogConfig,
    state: DnsHealthState,
    fallback_until: Option<Instant>,
    consecutive_anomalies: u32,
    consecutive_clean_probes: u32,
    total_timeouts: u64,
    total_poisoned_detected: u64,
    total_fake_ip_loopbacks: u64,
    fallback_switches: u64,
    recovery_switches: u64,
    last_anomaly: Option<DnsAnomalyKind>,
}

impl WatchdogInner {
    fn effective_state(&self, now: Instant) -> DnsHealthState {
        match self.state {
            DnsHealthState::FallbackBootstrap => {
                if self.fallback_until.is_some_and(|until| now >= until) {
                    DnsHealthState::ProbingRecovery
                } else {
                    DnsHealthState::FallbackBootstrap
                }
            }
            other => other,
        }
    }

    fn record_anomaly(&mut self, kind: DnsAnomalyKind, now: Instant) -> DnsHealthState {
        self.last_anomaly = Some(kind);
        self.consecutive_clean_probes = 0;
        self.consecutive_anomalies = self.consecutive_anomalies.saturating_add(1);
        match kind {
            DnsAnomalyKind::UpstreamTimeout => {
                self.total_timeouts = self.total_timeouts.saturating_add(1);
            }
            DnsAnomalyKind::PoisonedAnswer => {
                self.total_poisoned_detected = self.total_poisoned_detected.saturating_add(1);
            }
            DnsAnomalyKind::FakeIpLoopback => {
                self.total_fake_ip_loopbacks = self.total_fake_ip_loopbacks.saturating_add(1);
            }
        }
        let eff = self.effective_state(now);
        let threshold = self.config.failure_threshold.max(1);
        let must_fallback = eff == DnsHealthState::ProbingRecovery
            || kind == DnsAnomalyKind::FakeIpLoopback
            || self.consecutive_anomalies >= threshold;
        if must_fallback {
            if eff != DnsHealthState::FallbackBootstrap {
                self.fallback_switches = self.fallback_switches.saturating_add(1);
            }
            let cd = self.config.fallback_cooldown.clamp(
                Duration::from_secs(1),
                Duration::from_secs(MAX_DNS_FALLBACK_COOLDOWN_SECS),
            );
            self.fallback_until = Some(now.checked_add(cd).unwrap_or(now));
            self.state = DnsHealthState::FallbackBootstrap;
        }
        self.effective_state(now)
    }

    fn record_clean(&mut self, now: Instant) -> DnsHealthState {
        self.consecutive_anomalies = 0;
        let eff = self.effective_state(now);
        match eff {
            DnsHealthState::Healthy => DnsHealthState::Healthy,
            DnsHealthState::FallbackBootstrap => DnsHealthState::FallbackBootstrap,
            DnsHealthState::ProbingRecovery => {
                self.state = DnsHealthState::ProbingRecovery;
                self.consecutive_clean_probes = self.consecutive_clean_probes.saturating_add(1);
                let needed = self.config.recovery_success_threshold.max(1);
                if self.consecutive_clean_probes >= needed {
                    self.state = DnsHealthState::Healthy;
                    self.fallback_until = None;
                    self.consecutive_clean_probes = 0;
                    self.recovery_switches = self.recovery_switches.saturating_add(1);
                }
                self.state
            }
        }
    }

    fn is_in_fake_ip_pool(&self, ip: Ipv4Addr) -> bool {
        let prefix = self.config.fake_ip_prefix.clamp(15, 28);
        let mask = !0u32 << (32 - prefix);
        let base = u32::from(self.config.fake_ip_base) & mask;
        let size = 1u32 << (32 - prefix);
        let raw = u32::from(ip);
        raw >= base && raw < base.saturating_add(size)
    }
}

/// Thread-safe, zero-dependency Smart DNS & Fake-IP self-healing watchdog.
#[derive(Debug, Clone)]
pub struct DnsHealthWatchdog {
    inner: Arc<StdMutex<WatchdogInner>>,
}

impl Default for DnsHealthWatchdog {
    fn default() -> Self {
        Self::new(DnsWatchdogConfig::default())
    }
}

impl DnsHealthWatchdog {
    pub fn new(mut config: DnsWatchdogConfig) -> Self {
        config.fallback_cooldown = config.fallback_cooldown.clamp(
            Duration::from_secs(1),
            Duration::from_secs(MAX_DNS_FALLBACK_COOLDOWN_SECS),
        );
        Self {
            inner: Arc::new(StdMutex::new(WatchdogInner {
                config,
                state: DnsHealthState::Healthy,
                fallback_until: None,
                consecutive_anomalies: 0,
                consecutive_clean_probes: 0,
                total_timeouts: 0,
                total_poisoned_detected: 0,
                total_fake_ip_loopbacks: 0,
                fallback_switches: 0,
                recovery_switches: 0,
                last_anomaly: None,
            })),
        }
    }

    /// Inspect an upstream DNS answer for Fake-IP loopback or bogon/poisoned IPs.
    pub fn inspect_answer(
        &self,
        resolved_ip: IpAddr,
        expect_public: bool,
    ) -> Option<DnsAnomalyKind> {
        let Ok(g) = self.inner.lock() else {
            return None;
        };
        let canonical = match resolved_ip {
            IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(IpAddr::V6(v6), IpAddr::V4),
            v4 => v4,
        };
        match canonical {
            IpAddr::V4(v4) => {
                if g.is_in_fake_ip_pool(v4) {
                    return Some(DnsAnomalyKind::FakeIpLoopback);
                }
                let oct = v4.octets();
                if expect_public
                    && (v4.is_loopback()
                        || oct[0] == 0
                        || v4.is_private()
                        || v4.is_link_local()
                        || v4.is_broadcast()
                        || v4.is_multicast()
                        || (oct[0] == 100 && (oct[1] & 0xc0) == 64)
                        || (oct[0] & 0xf0) == 240)
                {
                    return Some(DnsAnomalyKind::PoisonedAnswer);
                }
                None
            }
            IpAddr::V6(v6) => {
                let s0 = v6.segments()[0];
                if expect_public
                    && (v6.is_loopback()
                        || v6.is_unspecified()
                        || v6.is_multicast()
                        || crate::host::is_nat64_v6(v6)
                        || crate::host::is_ipv4_compat_v6(v6)
                        || (s0 & 0xfe00) == 0xfc00
                        || (s0 & 0xffc0) == 0xfe80
                        || (s0 & 0xffc0) == 0xfec0)
                {
                    return Some(DnsAnomalyKind::PoisonedAnswer);
                }
                None
            }
        }
    }

    /// Record an upstream DNS timeout or transport failure.
    pub fn record_upstream_timeout(&self) -> DnsHealthState {
        self.record_upstream_timeout_at(Instant::now())
    }

    pub fn record_upstream_timeout_at(&self, now: Instant) -> DnsHealthState {
        let Ok(mut g) = self.inner.lock() else {
            return DnsHealthState::Healthy;
        };
        g.record_anomaly(DnsAnomalyKind::UpstreamTimeout, now)
    }

    /// Observe an upstream DNS answer; triggers bootstrap fallback on pollution/Fake-IP loopback
    /// and drives automatic switchback once clean probes succeed after cooldown.
    pub fn observe_upstream_answer(
        &self,
        resolved_ip: IpAddr,
        expect_public: bool,
    ) -> Result<DnsHealthState, DnsAnomalyKind> {
        self.observe_upstream_answer_at(resolved_ip, expect_public, Instant::now())
    }

    pub fn observe_upstream_answer_at(
        &self,
        resolved_ip: IpAddr,
        expect_public: bool,
        now: Instant,
    ) -> Result<DnsHealthState, DnsAnomalyKind> {
        if let Some(anomaly) = self.inspect_answer(resolved_ip, expect_public) {
            if let Ok(mut g) = self.inner.lock() {
                g.record_anomaly(anomaly, now);
            }
            return Err(anomaly);
        }
        let Ok(mut g) = self.inner.lock() else {
            return Ok(DnsHealthState::Healthy);
        };
        Ok(g.record_clean(now))
    }

    /// On network change / sleep-wake, transition fallback immediately into recovery probing.
    pub fn notify_network_changed(&self) {
        if let Ok(mut g) = self.inner.lock()
            && g.state == DnsHealthState::FallbackBootstrap
        {
            g.state = DnsHealthState::ProbingRecovery;
            g.fallback_until = None;
            g.consecutive_clean_probes = 0;
        }
    }

    /// Return clean bootstrap upstreams while in `FallbackBootstrap`, otherwise `primary_upstreams`.
    pub fn effective_upstreams(&self, primary_upstreams: &[String]) -> Vec<String> {
        self.effective_upstreams_at(primary_upstreams, Instant::now())
    }

    pub fn effective_upstreams_at(
        &self,
        primary_upstreams: &[String],
        now: Instant,
    ) -> Vec<String> {
        let Ok(g) = self.inner.lock() else {
            return primary_upstreams.to_vec();
        };
        if g.effective_state(now) == DnsHealthState::FallbackBootstrap
            && !g.config.bootstrap_upstreams.is_empty()
        {
            g.config.bootstrap_upstreams.clone()
        } else {
            primary_upstreams.to_vec()
        }
    }

    /// Return encrypted overseas fallback upstreams while in `FallbackBootstrap` (never plaintext domestic UDP).
    pub fn effective_overseas_upstreams(&self, primary_upstreams: &[String]) -> Vec<String> {
        self.effective_overseas_upstreams_at(primary_upstreams, Instant::now())
    }

    pub fn effective_overseas_upstreams_at(
        &self,
        primary_upstreams: &[String],
        now: Instant,
    ) -> Vec<String> {
        let Ok(g) = self.inner.lock() else {
            return primary_upstreams.to_vec();
        };
        if g.effective_state(now) == DnsHealthState::FallbackBootstrap {
            let mut encrypted = Vec::new();
            for u in &g.config.overseas_bootstrap_upstreams {
                if u.starts_with("https://") || u.starts_with("tls://") || u.starts_with("quic://")
                {
                    encrypted.push(u.clone());
                }
            }
            if !encrypted.is_empty() {
                return encrypted;
            }
        }
        primary_upstreams.to_vec()
    }

    pub fn snapshot(&self) -> DnsHealthSnapshot {
        self.snapshot_at(Instant::now())
    }

    pub fn snapshot_at(&self, now: Instant) -> DnsHealthSnapshot {
        let Ok(g) = self.inner.lock() else {
            return DnsHealthSnapshot {
                state: DnsHealthState::Healthy,
                using_bootstrap_fallback: false,
                active_upstream_tier: "primary",
                consecutive_anomalies: 0,
                consecutive_clean_probes: 0,
                total_timeouts: 0,
                total_poisoned_detected: 0,
                total_fake_ip_loopbacks: 0,
                fallback_switches: 0,
                recovery_switches: 0,
                last_anomaly: None,
                fallback_remaining_ms: 0,
            };
        };
        let state = g.effective_state(now);
        let using_fallback = state == DnsHealthState::FallbackBootstrap;
        let remaining_ms = if using_fallback {
            g.fallback_until
                .filter(|&u| u > now)
                .map(|u| u.saturating_duration_since(now).as_millis() as u64)
                .unwrap_or(0)
        } else {
            0
        };
        DnsHealthSnapshot {
            state,
            using_bootstrap_fallback: using_fallback,
            active_upstream_tier: if using_fallback {
                "bootstrap_clean"
            } else {
                "primary"
            },
            consecutive_anomalies: g.consecutive_anomalies,
            consecutive_clean_probes: g.consecutive_clean_probes,
            total_timeouts: g.total_timeouts,
            total_poisoned_detected: g.total_poisoned_detected,
            total_fake_ip_loopbacks: g.total_fake_ip_loopbacks,
            fallback_switches: g.fallback_switches,
            recovery_switches: g.recovery_switches,
            last_anomaly: g.last_anomaly,
            fallback_remaining_ms: remaining_ms,
        }
    }
}
