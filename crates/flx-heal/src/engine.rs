//! `SelfHealEngine` — Orchestrates Captive Portal isolation, DNS heal, PMTU clamping,
//! and the ordered Protocol Escalation Ladder with real bidirectional verification.

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use flx_capture::KillSwitch;
use flx_core::AntiSelfLockoutPins;
use serde::{Deserialize, Serialize};

use crate::causes::{
    CaptivePortalStatus, probe_captive_portal, probe_pmtu_and_clamp, resolve_with_dns_heal,
};
use crate::ladder::{
    EscalationCandidate, EscalationTier, FailureRootCause, HealState, ProbeAttemptRecord,
};
use crate::probe::verify_candidate;

/// Configuration for a single `SelfHealEngine::run_heal` invocation.
#[derive(Debug, Clone)]
pub struct HealRequest {
    pub target: String,
    pub candidates: Vec<EscalationCandidate>,
    pub probe_timeout: Duration,
    pub min_throughput_kbps: u32,
    pub captive_portal_probe: Option<(SocketAddr, String)>,
    pub dns_heal: Option<(String, u16, SocketAddr, SocketAddr)>,
    pub pmtu_probe: Option<(SocketAddr, u16)>,
    /// Optional wall-clock total budget capping sequential escalation probes.
    pub total_budget: Option<Duration>,
}

impl HealRequest {
    pub fn simple(target: impl Into<String>, candidates: Vec<EscalationCandidate>) -> Self {
        Self {
            target: target.into(),
            candidates,
            probe_timeout: Duration::from_millis(800),
            min_throughput_kbps: 200,
            captive_portal_probe: None,
            dns_heal: None,
            pmtu_probe: None,
            total_budget: None,
        }
    }
}

/// Complete machine-readable healing report obeying End-State Truth.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealReport {
    pub target: String,
    pub state: HealState,
    pub detected_causes: Vec<FailureRootCause>,
    pub winning_candidate: Option<String>,
    pub winning_tier: Option<EscalationTier>,
    pub winning_protocol: Option<String>,
    pub verified_rtt_ms: Option<u32>,
    pub verified_throughput_kbps: Option<u32>,
    pub verified_bidirectional_bytes: usize,
    pub effective_mtu: Option<u16>,
    pub effective_mss: Option<u16>,
    pub captive_portal_url: Option<String>,
    pub captive_portal_allowed_domain: Option<String>,
    pub kill_switch_kept_armed: bool,
    pub attempts: Vec<ProbeAttemptRecord>,
}

/// Stateful self-healing engine guarded by `AntiSelfLockoutPins` and `KillSwitch`.
#[derive(Debug, Clone)]
pub struct SelfHealEngine {
    pins: AntiSelfLockoutPins,
    last_report: Option<HealReport>,
}

impl Default for SelfHealEngine {
    fn default() -> Self {
        Self::new(AntiSelfLockoutPins::default())
    }
}

impl SelfHealEngine {
    pub fn new(pins: AntiSelfLockoutPins) -> Self {
        Self {
            pins,
            last_report: None,
        }
    }

    pub fn last_report(&self) -> Option<&HealReport> {
        self.last_report.as_ref()
    }

    pub fn pins(&self) -> &AntiSelfLockoutPins {
        &self.pins
    }

    /// Execute full self-healing pipeline:
    /// 1. Captive Portal check (enters isolated `CaptivePortalAuth` WITHOUT disarming `KillSwitch`)
    /// 2. DNS pollution check & clean resolver failover
    /// 3. PMTU blackhole check & automatic MTU/MSS clamp
    /// 4. Ordered Escalation Ladder (`Direct -> UdpQuic -> TcpTls -> Relay443`) with real bidirectional echo verification
    pub async fn run_heal(
        &mut self,
        req: &HealRequest,
        kill_switch: Option<&KillSwitch>,
    ) -> HealReport {
        let started = Instant::now();
        let mut detected_causes = Vec::new();
        let mut attempts = Vec::new();
        let mut effective_mtu = None;
        let mut effective_mss = None;
        let ks_armed = kill_switch.map(|k| k.status().armed).unwrap_or(true);

        // Step 1: Captive Portal detection (isolated auth mode, NEVER disarms Kill Switch permanently)
        if let Some((probe_addr, ref probe_host)) = req.captive_portal_probe
            && let CaptivePortalStatus::PortalDetected {
                portal_url,
                allowed_probe_domain,
                ..
            } = probe_captive_portal(probe_addr, probe_host, req.probe_timeout).await
        {
            detected_causes.push(FailureRootCause::CaptivePortalDetected);
            let report = HealReport {
                target: req.target.clone(),
                state: HealState::CaptivePortalAuth,
                detected_causes,
                winning_candidate: None,
                winning_tier: None,
                winning_protocol: None,
                verified_rtt_ms: None,
                verified_throughput_kbps: None,
                verified_bidirectional_bytes: 0,
                effective_mtu: None,
                effective_mss: None,
                captive_portal_url: Some(portal_url),
                captive_portal_allowed_domain: Some(allowed_probe_domain),
                kill_switch_kept_armed: ks_armed,
                attempts,
            };
            self.last_report = Some(report.clone());
            return report;
        }

        // Step 2: DNS pollution detection & automatic failover to clean resolver
        let mut extra_healed_candidates = Vec::new();
        if let Some((ref dom, port, primary_dns, clean_dns)) = req.dns_heal {
            match resolve_with_dns_heal(dom, port, primary_dns, clean_dns, req.probe_timeout).await
            {
                Ok(res) => {
                    if res.poisoned_detected {
                        detected_causes.push(FailureRootCause::DnsPoisoned);
                    }
                    extra_healed_candidates.push(EscalationCandidate::direct(
                        if res.used_fallback {
                            "dns-healed-direct"
                        } else {
                            "dns-primary-direct"
                        },
                        SocketAddr::new(res.resolved_ip, port),
                    ));
                }
                Err(_) => {
                    detected_causes.push(FailureRootCause::DnsPoisoned);
                }
            }
        }

        // Step 3: Automatic PMTU blackhole probe & clamping
        if let Some((pmtu_addr, init_mtu)) = req.pmtu_probe
            && let Ok(pmtu) = probe_pmtu_and_clamp(pmtu_addr, init_mtu, req.probe_timeout).await
        {
            if pmtu.blackhole_detected {
                detected_causes.push(FailureRootCause::PmtuBlackhole);
            }
            effective_mtu = Some(pmtu.effective_mtu);
            effective_mss = Some(pmtu.effective_mss);
        }

        // Step 4: Sort candidates strictly along the Escalation Ladder (`Direct -> UdpQuic -> TcpTls -> Relay443`)
        let mut ordered = req.candidates.clone();
        ordered.extend(extra_healed_candidates);
        flx_core::compact_sort_by_key(&mut ordered, |c| c.tier);

        for cand in &ordered {
            let attempt_timeout = if let Some(budget) = req.total_budget {
                let remaining = budget.saturating_sub(started.elapsed());
                if remaining.is_zero() {
                    break;
                }
                req.probe_timeout.min(remaining)
            } else {
                req.probe_timeout
            };
            let attempt = match tokio::time::timeout(
                attempt_timeout,
                verify_candidate(cand, attempt_timeout, req.min_throughput_kbps),
            )
            .await
            {
                Ok(rec) => rec,
                Err(_) => ProbeAttemptRecord {
                    candidate: cand.name.clone(),
                    tier: cand.tier,
                    protocol_label: cand.protocol_label.clone(),
                    ok: false,
                    root_cause: match cand.tier {
                        EscalationTier::UdpQuic => FailureRootCause::UdpBlocked,
                        EscalationTier::Relay443 => FailureRootCause::PrimaryRelayDown,
                        _ => FailureRootCause::DpiFirstPacketRst,
                    },
                    rtt_ms: None,
                    throughput_kbps: None,
                    verified_bytes: 0,
                    detail: format!(
                        "probe exceeded attempt budget ({} ms)",
                        attempt_timeout.as_millis()
                    ),
                },
            };
            let passed = attempt.ok;
            if !passed
                && attempt.root_cause != FailureRootCause::None
                && !detected_causes.contains(&attempt.root_cause)
            {
                detected_causes.push(attempt.root_cause);
            }
            attempts.push(attempt.clone());

            if passed {
                // Never mutate KillSwitch directly inside SelfHealEngine — callers must sync
                // KillSwitch state exclusively through ControlPlane with actor/taint audit (L-008/P1-1).
                let report = HealReport {
                    target: req.target.clone(),
                    state: HealState::HealthyVerified,
                    detected_causes,
                    winning_candidate: Some(cand.name.clone()),
                    winning_tier: Some(cand.tier),
                    winning_protocol: Some(cand.protocol_label.clone()),
                    verified_rtt_ms: attempt.rtt_ms,
                    verified_throughput_kbps: attempt.throughput_kbps,
                    verified_bidirectional_bytes: attempt.verified_bytes,
                    effective_mtu,
                    effective_mss,
                    captive_portal_url: None,
                    captive_portal_allowed_domain: None,
                    kill_switch_kept_armed: ks_armed,
                    attempts,
                };
                self.last_report = Some(report.clone());
                return report;
            }
        }

        if !detected_causes.contains(&FailureRootCause::AllCandidatesExhausted) {
            detected_causes.push(FailureRootCause::AllCandidatesExhausted);
        }
        let report = HealReport {
            target: req.target.clone(),
            state: if attempts.is_empty() {
                HealState::PendingVerify
            } else {
                HealState::Failed
            },
            detected_causes,
            winning_candidate: None,
            winning_tier: None,
            winning_protocol: None,
            verified_rtt_ms: None,
            verified_throughput_kbps: None,
            verified_bidirectional_bytes: 0,
            effective_mtu,
            effective_mss,
            captive_portal_url: None,
            captive_portal_allowed_domain: None,
            kill_switch_kept_armed: ks_armed,
            attempts,
        };
        self.last_report = Some(report.clone());
        report
    }
}
