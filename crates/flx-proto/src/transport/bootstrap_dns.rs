//! Bootstrap UDP DNS resolver with 120s preferred-IP cache and multi-candidate TLS failover.
//!
//! Solves poisoned or wrong-geo `getaddrinfo` results for public proxy relay domains (e.g. IEPL
//! endpoints) by falling back to clean UDP Bootstrap DNS (`223.5.5.5:53`, `119.29.29.29:53`) with
//! strict SSRF filtering and full TLS certificate verification on every candidate IP.

use flx_core::vec_map::VecMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex as StdMutex, OnceLock};
use std::time::{Duration, Instant};

use flx_core::outbound::BoxedStream;
use flx_core::{OutboundError, TargetAddr, Transport};
use rustls::pki_types::ServerName;
use tokio::net::lookup_host;
use tokio_rustls::TlsConnector;

pub use super::bootstrap_dns_wire::{
    DNS_TYPE_A, DNS_TYPE_AAAA, DNS_TYPE_CNAME, encode_dns_query, is_public_domain,
    is_safe_bootstrap_ip, parse_dns_response, query_udp_dns,
};
use super::bootstrap_dns_wire::{push_unique_ip, query_udp_dns_with_bind};
use super::egress::{detect_physical_egress_v4, query_doh_dns};

pub const DEFAULT_BOOTSTRAP_TIMEOUT: Duration = Duration::from_millis(800);
pub const DEFAULT_BOOTSTRAP_CACHE_TTL: Duration = Duration::from_secs(120);
pub const DEFAULT_CANDIDATE_DIAL_TIMEOUT: Duration = Duration::from_secs(4);
/// Maximum total candidate IPs attempted per `dial_tls` call (bounds DoS from hostile DNS responses).
pub const MAX_BOOTSTRAP_CANDIDATES: usize = 8;
const MAX_INITIAL_CANDIDATES: usize = 4;
const SYSTEM_LOOKUP_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_CACHE_ENTRIES: usize = 256;

/// Default clean Bootstrap DNS resolvers (Alibaba DNS, DNSPod, Cloudflare, Google).
pub fn default_bootstrap_servers() -> Vec<SocketAddr> {
    vec![
        SocketAddr::new(IpAddr::V4(Ipv4Addr::new(223, 5, 5, 5)), 53),
        SocketAddr::new(IpAddr::V4(Ipv4Addr::new(119, 29, 29, 29)), 53),
        SocketAddr::new(IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1)), 53),
        SocketAddr::new(IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8)), 53),
    ]
}

#[derive(Debug, Clone, Copy)]
pub(super) struct CachedIp {
    ip: IpAddr,
    expires_at: Instant,
}

#[derive(Debug, Clone)]
pub(super) struct CachedCandidates {
    ips: Vec<IpAddr>,
    expires_at: Instant,
}

/// Bootstrap UDP DNS resolver with 120s preferred-IP cache and multi-candidate TLS/TCP failover.
#[derive(Debug)]
pub struct BootstrapResolver {
    servers: Vec<SocketAddr>,
    pub(super) query_timeout: Duration,
    cache_ttl: Duration,
    dial_timeout: Duration,
    cache: StdMutex<VecMap<String, CachedIp>>,
    resolved_cache: StdMutex<VecMap<String, CachedCandidates>>,
}

impl BootstrapResolver {
    /// Process-wide singleton backed by `223.5.5.5:53` and `119.29.29.29:53` (800ms timeout, 120s TTL).
    pub fn global() -> Arc<Self> {
        static GLOBAL: OnceLock<Arc<BootstrapResolver>> = OnceLock::new();
        Arc::clone(GLOBAL.get_or_init(|| Arc::new(Self::with_servers(default_bootstrap_servers()))))
    }

    pub fn with_servers(servers: Vec<SocketAddr>) -> Self {
        Self {
            servers,
            query_timeout: DEFAULT_BOOTSTRAP_TIMEOUT,
            cache_ttl: DEFAULT_BOOTSTRAP_CACHE_TTL,
            dial_timeout: DEFAULT_CANDIDATE_DIAL_TIMEOUT,
            cache: StdMutex::new(VecMap::new()),
            resolved_cache: StdMutex::new(VecMap::new()),
        }
    }

    pub fn with_timeouts(mut self, query_timeout: Duration, dial_timeout: Duration) -> Self {
        self.query_timeout = query_timeout;
        self.dial_timeout = dial_timeout;
        self
    }

    pub fn preferred_ip(&self, host: &str) -> Option<IpAddr> {
        let key = normalize_host_key(host);
        let now = Instant::now();
        let mut guard = self.cache.lock().ok()?;
        if let Some(entry) = guard.get(&key) {
            if now < entry.expires_at {
                return Some(entry.ip);
            }
            guard.remove(&key);
        }
        None
    }

    pub fn record_success(&self, host: &str, ip: IpAddr) {
        let key = normalize_host_key(host);
        if let Ok(mut guard) = self.cache.lock() {
            let now = Instant::now();
            if guard.len() >= MAX_CACHE_ENTRIES {
                guard.retain(|_, v| now < v.expires_at);
                if guard.len() >= MAX_CACHE_ENTRIES {
                    let _ = guard.pop_first();
                }
            }
            guard.insert(
                key,
                CachedIp {
                    ip,
                    expires_at: now + self.cache_ttl,
                },
            );
        }
    }

    pub fn invalidate_if_matches(&self, host: &str, ip: IpAddr) {
        let key = normalize_host_key(host);
        if let Ok(mut guard) = self.cache.lock()
            && guard.get(&key).is_some_and(|e| e.ip == ip)
        {
            guard.remove(&key);
        }
    }

    /// Clear all cached preferred IPs and resolved candidate lists (invoked on sleep-wake / network change).
    pub fn clear_cache(&self) -> usize {
        let preferred_cleared = if let Ok(mut guard) = self.cache.lock() {
            let count = guard.len();
            guard.clear();
            count
        } else {
            0
        };
        let resolved_cleared = if let Ok(mut guard) = self.resolved_cache.lock() {
            let count = guard.len();
            guard.clear();
            count
        } else {
            0
        };
        preferred_cleared + resolved_cleared
    }

    pub fn cache_len(&self) -> usize {
        let preferred = self.cache.lock().map(|g| g.len()).unwrap_or(0);
        let resolved = self.resolved_cache.lock().map(|g| g.len()).unwrap_or(0);
        preferred + resolved
    }

    pub(crate) fn cached_candidates(&self, host: &str) -> Option<Vec<IpAddr>> {
        let key = normalize_host_key(host);
        let now = Instant::now();
        let mut guard = self.resolved_cache.lock().ok()?;
        if let Some(entry) = guard.get(&key) {
            if now < entry.expires_at {
                return Some(entry.ips.clone());
            }
            guard.remove(&key);
        }
        None
    }

    pub(crate) fn record_candidates(&self, host: &str, ips: Vec<IpAddr>) {
        if ips.is_empty() {
            return;
        }
        let key = normalize_host_key(host);
        if let Ok(mut guard) = self.resolved_cache.lock() {
            let now = Instant::now();
            if guard.len() >= MAX_CACHE_ENTRIES {
                guard.retain(|_, v| now < v.expires_at);
                if guard.len() >= MAX_CACHE_ENTRIES {
                    let _ = guard.pop_first();
                }
            }
            guard.insert(
                key,
                CachedCandidates {
                    ips,
                    expires_at: now + self.cache_ttl,
                },
            );
        }
    }

    pub(super) fn invalidate_candidates(&self, host: &str) {
        let key = normalize_host_key(host);
        if let Ok(mut guard) = self.resolved_cache.lock() {
            guard.remove(&key);
        }
    }

    /// Concurrently query all configured Bootstrap DNS servers (A first, AAAA fallback if empty).
    pub async fn query_bootstrap(&self, domain: &str) -> Vec<IpAddr> {
        let mut merged = self.query_bootstrap_qtype(domain, DNS_TYPE_A).await;
        if merged.is_empty() {
            merged = self.query_bootstrap_qtype(domain, DNS_TYPE_AAAA).await;
        }
        merged
    }

    async fn query_bootstrap_qtype(&self, domain: &str, qtype: u16) -> Vec<IpAddr> {
        if self.servers.is_empty() {
            return Vec::new();
        }
        let has_public_server = self.servers.iter().any(|s| !s.ip().is_loopback());
        let phys_v4 = if has_public_server {
            detect_physical_egress_v4()
        } else {
            None
        };
        let mut receivers = Vec::with_capacity(self.servers.len());
        for &srv in &self.servers {
            let dom = domain.to_string();
            let timeout = self.query_timeout;
            let bind_v4 = if srv.ip().is_loopback() {
                None
            } else {
                phys_v4
            };
            let (tx, rx) = tokio::sync::oneshot::channel();
            flx_core::spawn_boxed(async move {
                let _ = tx.send(query_udp_dns_with_bind(srv, &dom, qtype, timeout, bind_v4).await);
            });
            receivers.push(rx);
        }
        let mut merged = Vec::new();
        for rx in receivers {
            if let Ok(ips) = rx.await {
                for ip in ips {
                    if merged.len() >= MAX_BOOTSTRAP_CANDIDATES {
                        break;
                    }
                    push_unique_ip(&mut merged, ip);
                }
            }
        }
        if merged.is_empty() && has_public_server {
            let doh_timeout = self.query_timeout.max(Duration::from_millis(1500));
            for ip in query_doh_dns(domain, qtype, doh_timeout, phys_v4).await {
                if merged.len() >= MAX_BOOTSTRAP_CANDIDATES {
                    break;
                }
                push_unique_ip(&mut merged, ip);
            }
        }
        merged
    }

    /// Gather initial candidate `SocketAddr`s: cached preferred IP + safe system `lookup_host` IPs.
    pub async fn initial_candidates(&self, host: &str, port: u16) -> Vec<SocketAddr> {
        let mut ips = Vec::new();
        if let Some(cached) = self.preferred_ip(host) {
            push_unique_ip(&mut ips, cached);
        }
        if let Ok(Ok(addrs)) =
            tokio::time::timeout(SYSTEM_LOOKUP_TIMEOUT, lookup_host((host, port))).await
        {
            for sa in addrs {
                if ips.len() >= MAX_INITIAL_CANDIDATES {
                    break;
                }
                if is_safe_bootstrap_ip(sa.ip()) {
                    push_unique_ip(&mut ips, sa.ip());
                }
            }
        }
        ips.into_iter()
            .map(|ip| SocketAddr::new(ip, port))
            .collect()
    }

    /// Query clean UDP Bootstrap DNS and return deduplicated `SocketAddr`s not in `exclude`.
    pub async fn bootstrap_candidates(
        &self,
        host: &str,
        port: u16,
        exclude: &[IpAddr],
        max_total: usize,
    ) -> Vec<SocketAddr> {
        let mut out = Vec::new();
        for ip in self.query_bootstrap(host).await {
            if exclude.len() + out.len() >= max_total {
                break;
            }
            if !exclude.contains(&ip) {
                out.push(SocketAddr::new(ip, port));
            }
        }
        out
    }

    /// Dial a public relay domain over `inner` + TLS with candidate failover:
    /// 1. Cached preferred IP (120s TTL) -> system `lookup_host` candidates;
    /// 2. On TCP/TLS failure, concurrently query clean UDP Bootstrap DNS and try remaining candidates.
    ///
    /// Every candidate enforces the full `TlsConnector` verification policy (`PinnedCertVerifier`/WebPKI).
    pub async fn dial_tls(
        &self,
        inner: &dyn Transport,
        host: &str,
        port: u16,
        connector: &TlsConnector,
        server_name: ServerName<'static>,
    ) -> Result<BoxedStream, OutboundError> {
        let initial = self.initial_candidates(host, port).await;

        let mut tried = Vec::new();
        let mut last_err: Option<OutboundError> = None;
        for sa in initial {
            if tried.len() >= MAX_BOOTSTRAP_CANDIDATES {
                break;
            }
            tried.push(sa.ip());
            match try_candidate_tls(inner, sa, connector, server_name.clone(), self.dial_timeout)
                .await
            {
                Ok(tls) => {
                    self.record_success(host, sa.ip());
                    return Ok(tls);
                }
                Err(err) => {
                    self.invalidate_if_matches(host, sa.ip());
                    last_err = Some(err);
                }
            }
        }

        for sa in self
            .bootstrap_candidates(host, port, &tried, MAX_BOOTSTRAP_CANDIDATES)
            .await
        {
            tried.push(sa.ip());
            match try_candidate_tls(inner, sa, connector, server_name.clone(), self.dial_timeout)
                .await
            {
                Ok(tls) => {
                    self.record_success(host, sa.ip());
                    return Ok(tls);
                }
                Err(err) => {
                    last_err = Some(err);
                }
            }
        }

        Err(last_err.unwrap_or_else(|| {
            OutboundError::HandshakeFailed(format!("no reachable IP candidates for {host}:{port}"))
        }))
    }
}

async fn try_candidate_tls(
    inner: &dyn Transport,
    sa: SocketAddr,
    connector: &TlsConnector,
    server_name: ServerName<'static>,
    timeout: Duration,
) -> Result<BoxedStream, OutboundError> {
    let target = TargetAddr::Socket(sa);
    let work = async {
        let stream = inner.dial(&target).await?;
        let tls_stream = connector
            .connect(server_name, stream)
            .await
            .map_err(|e| OutboundError::HandshakeFailed(format!("TLS handshake failed: {e}")))?;
        Ok(Box::new(tls_stream) as BoxedStream)
    };
    tokio::time::timeout(timeout, work)
        .await
        .map_err(|_| OutboundError::HandshakeFailed(format!("TLS dial timeout for {sa}")))?
}

pub(super) fn normalize_host_key(host: &str) -> String {
    host.trim().trim_end_matches('.').to_ascii_lowercase()
}
