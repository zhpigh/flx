//! Wire-safe types and configuration for the single-kernel `UnifiedDnsEngine`.
//!
//! All decision/outcome/statistics structs follow RSI #06 (L-017): they derive `Serialize`
//! ONLY and never bare `Deserialize`, preventing untrusted payloads from forging DNS truth.

use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

use serde::Serialize;

/// Default Fake-IP RFC 2544 benchmark pool (`198.18.0.0/15`).
pub const DEFAULT_FAKE_IP_BASE: Ipv4Addr = Ipv4Addr::new(198, 18, 0, 0);
/// Default Fake-IP CIDR prefix (`/15` = 131,072 addresses).
pub const DEFAULT_FAKE_IP_PREFIX: u8 = 15;
/// Default bounded LRU Fake-IP capacity (strict OOM bound).
pub const DEFAULT_FAKE_IP_CAPACITY: usize = 4_096;
/// Default bounded LRU DNS response cache capacity.
pub const DEFAULT_DNS_CACHE_CAPACITY: usize = 2_048;
/// Default DNS cache & Fake-IP TTL in seconds.
pub const DEFAULT_DNS_TTL_SECS: u64 = 120;
/// Authoritative private Mesh DNS suffix (`*.flx.mesh`, never hijacked by Fake-IP).
pub const MESH_DNS_SUFFIX: &str = ".flx.mesh";

/// Authoritative source of a DNS resolution decision (RSI #06 Serialize-only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DnsResolutionSource {
    IpLiteral,
    Loopback,
    MeshPrivate,
    CustomRecord,
    FakeIp,
    CacheHit,
    DirectUpstream,
    SecureUpstream,
}

/// Anti-pollution DNS upstream routing classification (RSI #06 Serialize-only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DnsUpstreamRoute {
    LocalPrivate,
    ChinaDirect,
    OverseasSecure,
    BypassLoopback,
}

/// Authoritative single-query resolution outcome emitted by `dns.resolve` (RSI #06 Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DnsResolveOutcome {
    pub query: String,
    pub canonical_host: String,
    pub ip: Option<IpAddr>,
    pub source: DnsResolutionSource,
    pub upstream_route: DnsUpstreamRoute,
    pub upstream_servers: Vec<String>,
    pub fake_ip: bool,
    pub cache_hit: bool,
    pub ttl_secs: u64,
    pub matched_service_pack: Option<String>,
}

impl DnsResolveOutcome {
    pub(crate) fn new(
        query: &str,
        canonical_host: String,
        source: DnsResolutionSource,
        upstream_route: DnsUpstreamRoute,
    ) -> Self {
        Self {
            query: query.to_string(),
            canonical_host,
            ip: None,
            source,
            upstream_route,
            upstream_servers: Vec::new(),
            fake_ip: false,
            cache_hit: false,
            ttl_secs: 0,
            matched_service_pack: None,
        }
    }

    pub(crate) fn with_ip(mut self, ip: Option<IpAddr>) -> Self {
        self.ip = ip;
        self
    }

    pub(crate) fn with_upstreams(mut self, servers: Vec<String>) -> Self {
        self.upstream_servers = servers;
        self
    }

    pub(crate) fn with_flags(mut self, fake_ip: bool, cache_hit: bool, ttl_secs: u64) -> Self {
        self.fake_ip = fake_ip;
        self.cache_hit = cache_hit;
        self.ttl_secs = ttl_secs;
        self
    }

    pub(crate) fn with_service_pack(mut self, pack: Option<String>) -> Self {
        self.matched_service_pack = pack;
        self
    }

    pub(crate) fn local_hit(
        query: &str,
        canonical_host: String,
        source: DnsResolutionSource,
        route: DnsUpstreamRoute,
        ip: IpAddr,
        fake_ip: bool,
        ttl_secs: u64,
    ) -> Self {
        Self::new(query, canonical_host, source, route)
            .with_ip(Some(ip))
            .with_flags(fake_ip, false, ttl_secs)
    }
}

/// Read-only runtime telemetry snapshot emitted by `dns.stats` (RSI #06 Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DnsEngineStats {
    pub fake_ip_cidr: String,
    pub fake_ip_entries: usize,
    pub fake_ip_capacity: usize,
    pub fake_ip_evictions: u64,
    pub mesh_records_count: usize,
    pub custom_records_count: usize,
    pub cache_entries: usize,
    pub cache_capacity: usize,
    pub cache_hits: u64,
    pub cache_misses: u64,
    pub cache_flushes: u64,
    pub cache_expired_evicted: u64,
    pub poison_blocked: u64,
    pub private_hits: u64,
    pub china_direct_queries: u64,
    pub overseas_queries: u64,
    pub total_queries: u64,
}

impl DnsEngineStats {
    pub(crate) fn empty(cfg: &UnifiedDnsConfig) -> Self {
        Self {
            fake_ip_cidr: format!("{}/{}", cfg.fake_ip_base, cfg.fake_ip_prefix),
            fake_ip_entries: 0,
            fake_ip_capacity: cfg.fake_ip_capacity,
            fake_ip_evictions: 0,
            mesh_records_count: 0,
            custom_records_count: 0,
            cache_entries: 0,
            cache_capacity: cfg.cache_capacity,
            cache_hits: 0,
            cache_misses: 0,
            cache_flushes: 0,
            cache_expired_evicted: 0,
            poison_blocked: 0,
            private_hits: 0,
            china_direct_queries: 0,
            overseas_queries: 0,
            total_queries: 0,
        }
    }
}

/// Configuration for `UnifiedDnsEngine`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnifiedDnsConfig {
    pub fake_ip_base: Ipv4Addr,
    pub fake_ip_prefix: u8,
    pub fake_ip_capacity: usize,
    pub cache_capacity: usize,
    pub default_ttl_secs: u64,
    pub fake_ip_enabled: bool,
    pub china_upstreams: Vec<String>,
    pub overseas_upstreams: Vec<String>,
    pub overseas_fallback_upstreams: Vec<String>,
}

impl Default for UnifiedDnsConfig {
    fn default() -> Self {
        Self {
            fake_ip_base: DEFAULT_FAKE_IP_BASE,
            fake_ip_prefix: DEFAULT_FAKE_IP_PREFIX,
            fake_ip_capacity: DEFAULT_FAKE_IP_CAPACITY,
            cache_capacity: DEFAULT_DNS_CACHE_CAPACITY,
            default_ttl_secs: DEFAULT_DNS_TTL_SECS,
            fake_ip_enabled: true,
            china_upstreams: vec!["223.5.5.5:53".to_string(), "119.29.29.29:53".to_string()],
            overseas_upstreams: vec![
                "https://1.1.1.1/dns-query".to_string(),
                "https://8.8.8.8/dns-query".to_string(),
            ],
            overseas_fallback_upstreams: vec![
                "https://9.9.9.9/dns-query".to_string(),
                "tls://1.1.1.1:853".to_string(),
            ],
        }
    }
}

pub const DEFAULT_DNS_FAILURE_THRESHOLD: u32 = 2;
pub const DEFAULT_DNS_RECOVERY_PROBES: u32 = 2;
pub const DEFAULT_DNS_FALLBACK_COOLDOWN: Duration = Duration::from_secs(30);

/// Current state of the Smart DNS self-healing state machine (RSI #06 Serialize-only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DnsHealthState {
    Healthy,
    FallbackBootstrap,
    ProbingRecovery,
}

/// Detected DNS upstream anomaly category (RSI #06 Serialize-only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DnsAnomalyKind {
    UpstreamTimeout,
    PoisonedAnswer,
    FakeIpLoopback,
}

/// Configuration for `DnsHealthWatchdog`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DnsWatchdogConfig {
    pub failure_threshold: u32,
    pub recovery_success_threshold: u32,
    pub fallback_cooldown: Duration,
    pub fake_ip_base: Ipv4Addr,
    pub fake_ip_prefix: u8,
    pub bootstrap_upstreams: Vec<String>,
    pub overseas_bootstrap_upstreams: Vec<String>,
}

impl Default for DnsWatchdogConfig {
    fn default() -> Self {
        Self {
            failure_threshold: DEFAULT_DNS_FAILURE_THRESHOLD,
            recovery_success_threshold: DEFAULT_DNS_RECOVERY_PROBES,
            fallback_cooldown: DEFAULT_DNS_FALLBACK_COOLDOWN,
            fake_ip_base: DEFAULT_FAKE_IP_BASE,
            fake_ip_prefix: DEFAULT_FAKE_IP_PREFIX,
            bootstrap_upstreams: vec!["223.5.5.5:53".to_string(), "119.29.29.29:53".to_string()],
            overseas_bootstrap_upstreams: vec![
                "https://9.9.9.9/dns-query".to_string(),
                "tls://1.1.1.1:853".to_string(),
            ],
        }
    }
}

/// Read-only DNS self-healing telemetry snapshot exposed via `status` / `heal.status` / `dns.stats`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DnsHealthSnapshot {
    pub state: DnsHealthState,
    pub using_bootstrap_fallback: bool,
    pub active_upstream_tier: &'static str,
    pub consecutive_anomalies: u32,
    pub consecutive_clean_probes: u32,
    pub total_timeouts: u64,
    pub total_poisoned_detected: u64,
    pub total_fake_ip_loopbacks: u64,
    pub fallback_switches: u64,
    pub recovery_switches: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_anomaly: Option<DnsAnomalyKind>,
    pub fallback_remaining_ms: u64,
}
