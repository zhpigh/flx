//! Real end-to-end handshake latency prober with Fake-IP DNS bypass and SSRF enforcement.
//!
//! Solves two real-world failure modes when a transparent Fake-IP TUN (e.g. Clash Verge / Mihomo)
//! is active on the host:
//! 1. Public node domains resolving to `198.18.0.0/15` via system DNS are resolved via clean
//!    direct UDP/DoH Bootstrap DNS (bypassing TUN `:53` hijack), strictly validated as globally
//!    routable, and dialed over the physical default interface (falling back transparently to the
//!    Fake-IP if direct DNS is firewalled, rather than misclassifying as `ssrf_dns_resolved_non_global`).
//! 2. TLS-based protocols (`AnyTls`, `Trojan`, `Vless`/`Vmess`/`HttpConnect`/`Socks5`/`Shadowsocks`
//!    with TLS/REALITY) and QUIC protocols (`Hysteria2`, `Tuic`) perform a REAL TLS/QUIC handshake
//!    using the node's `sni` & `skip-cert-verify` policy instead of bare TCP connect, preventing
//!    fake `2 ms` local TUN TCP SYN-ACKs on dead or high-latency servers.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use flx_core::subscription::guard::{is_globally_routable_node_ip, is_strict_loopback_ip};
use flx_core::vec_map::VecMap;
use flx_core::{
    DEFAULT_PROBE_CONCURRENCY, DEFAULT_PROBE_TIMEOUT_MS, MAX_PROBE_CONCURRENCY,
    MAX_PROBE_TIMEOUT_MS, MIN_PROBE_TIMEOUT_MS, NodeProbeResult, OutboundNode, ProbeLatency,
    ResolvedProbeTarget, classify_resolved_node_addrs, is_fake_ip, is_public_external_hostname,
    probe_preflight_skip_reason,
};
use tokio::net::lookup_host;
use tokio::sync::Semaphore;
use tokio::time::timeout;

use crate::probe_handshake::execute_probe_handshake;
use crate::transport::{BootstrapResolver, detect_physical_egress_v4};

/// Configuration for protocol-aware real handshake latency probing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HandshakeProbeConfig {
    pub max_concurrency: usize,
    pub timeout: Duration,
    pub allow_loopback_for_test: bool,
}

impl Default for HandshakeProbeConfig {
    fn default() -> Self {
        Self {
            max_concurrency: DEFAULT_PROBE_CONCURRENCY,
            timeout: Duration::from_millis(DEFAULT_PROBE_TIMEOUT_MS),
            allow_loopback_for_test: false,
        }
    }
}

impl HandshakeProbeConfig {
    pub fn sanitized(self) -> Self {
        let min_t = Duration::from_millis(MIN_PROBE_TIMEOUT_MS);
        let max_t = Duration::from_millis(MAX_PROBE_TIMEOUT_MS);
        Self {
            max_concurrency: self.max_concurrency.clamp(1, MAX_PROBE_CONCURRENCY),
            timeout: self.timeout.clamp(min_t, max_t),
            allow_loopback_for_test: self.allow_loopback_for_test,
        }
    }
}

/// Probe `nodes` concurrently using real end-to-end TLS/QUIC/TCP handshakes with Fake-IP DNS bypass.
pub async fn probe_nodes_handshake_with_resolver(
    nodes: &[OutboundNode],
    config: HandshakeProbeConfig,
    resolver: Arc<BootstrapResolver>,
) -> Vec<NodeProbeResult> {
    let cfg = config.sanitized();
    let sem = Arc::new(Semaphore::new(cfg.max_concurrency));
    let phys_bind_v4 = detect_physical_egress_v4();

    prewarm_shared_probe_domains(nodes, &resolver, &sem, cfg.timeout).await;

    let mut results: Vec<Option<NodeProbeResult>> = vec![None; nodes.len()];
    let mut pending = Vec::new();

    for (idx, node) in nodes.iter().enumerate() {
        if let Some(reason) = probe_preflight_skip_reason(node, cfg.allow_loopback_for_test) {
            results[idx] = Some(NodeProbeResult {
                node_name: node.name.clone(),
                latency: ProbeLatency::Untested,
                skipped: true,
                skip_reason: Some(reason.to_string()),
            });
            continue;
        }
        let owned_node = node.clone();
        let sem_clone = Arc::clone(&sem);
        let res_clone = Arc::clone(&resolver);
        let (tx, rx) = tokio::sync::oneshot::channel();
        flx_core::spawn_boxed(async move {
            let out = match sem_clone.acquire_owned().await {
                Ok(_permit) => {
                    let (latency, skip_reason) = probe_single_node_handshake(
                        &owned_node,
                        cfg.timeout,
                        cfg.allow_loopback_for_test,
                        &res_clone,
                        phys_bind_v4,
                    )
                    .await;
                    NodeProbeResult {
                        node_name: owned_node.name,
                        latency,
                        skipped: skip_reason.is_some(),
                        skip_reason: skip_reason.map(String::from),
                    }
                }
                Err(_) => NodeProbeResult {
                    node_name: owned_node.name,
                    latency: ProbeLatency::Unreachable,
                    skipped: false,
                    skip_reason: None,
                },
            };
            let _ = tx.send(out);
        });
        pending.push((idx, rx));
    }

    for (idx, rx) in pending {
        let res = rx.await.unwrap_or_else(|_| NodeProbeResult {
            node_name: nodes
                .get(idx)
                .map(|n| n.name.clone())
                .unwrap_or_else(|| format!("node-{idx}")),
            latency: ProbeLatency::Unreachable,
            skipped: false,
            skip_reason: None,
        });
        results[idx] = Some(res);
    }
    results.into_iter().flatten().collect()
}

/// Pre-resolve public external domains shared by >= 2 nodes (e.g. 34 IEPL ports on one domain)
/// once concurrently so sibling nodes hit the 120 s resolver cache with zero duplicate DNS traffic.
async fn prewarm_shared_probe_domains(
    nodes: &[OutboundNode],
    resolver: &Arc<BootstrapResolver>,
    sem: &Arc<Semaphore>,
    probe_timeout: Duration,
) {
    let mut counts: VecMap<String, (usize, u16)> = VecMap::new();
    for node in nodes {
        if probe_preflight_skip_reason(node, false).is_some() {
            continue;
        }
        let host = unbracket_host(node.server.trim());
        if !is_public_external_hostname(host) {
            continue;
        }
        let key = host.trim_end_matches('.').to_ascii_lowercase();
        let entry = counts.entry(key).or_insert((0, node.port));
        entry.0 += 1;
    }

    let mut handles = Vec::new();
    for (host, (count, port)) in counts {
        if count < 2
            || resolver.preferred_ip(&host).is_some()
            || resolver.cached_candidates(&host).is_some()
        {
            continue;
        }
        let res = Arc::clone(resolver);
        let permit_sem = Arc::clone(sem);
        let dns_timeout = probe_timeout.min(Duration::from_secs(2));
        handles.push(flx_core::spawn_boxed(async move {
            if let Ok(_permit) = permit_sem.acquire_owned().await {
                let _ = resolve_public_host_candidates(&host, port, dns_timeout, &res).await;
            }
        }));
    }
    for h in handles {
        let _ = h.await;
    }
}

async fn probe_single_node_handshake(
    node: &OutboundNode,
    probe_timeout: Duration,
    allow_loopback: bool,
    resolver: &BootstrapResolver,
    phys_bind_v4: Option<Ipv4Addr>,
) -> (ProbeLatency, Option<&'static str>) {
    let host = unbracket_host(node.server.trim());
    let target = match resolve_probe_target(
        host,
        node.port,
        probe_timeout,
        allow_loopback,
        resolver,
    )
    .await
    {
        Ok(t) => t,
        Err(Some(reason)) => return (ProbeLatency::Untested, Some(reason)),
        Err(None) => return (ProbeLatency::Unreachable, None),
    };

    let bind_v4 = match target {
        ResolvedProbeTarget::Direct(sa)
            if sa.is_ipv4() && !sa.ip().is_loopback() && !is_fake_ip(sa.ip()) =>
        {
            phys_bind_v4
        }
        _ => None,
    };

    let latency = execute_probe_handshake(node, target.socket_addr(), probe_timeout, bind_v4).await;

    if latency.is_reachable()
        && let ResolvedProbeTarget::Direct(sa) = target
        && is_public_external_hostname(host)
        && is_globally_routable_node_ip(sa.ip())
    {
        resolver.record_success(host, sa.ip());
    }
    (latency, None)
}

async fn resolve_probe_target(
    host: &str,
    port: u16,
    probe_timeout: Duration,
    allow_loopback: bool,
    resolver: &BootstrapResolver,
) -> Result<ResolvedProbeTarget, Option<&'static str>> {
    if let Ok(ip) = host.parse::<IpAddr>() {
        if is_globally_routable_node_ip(ip) || (allow_loopback && is_strict_loopback_ip(ip)) {
            return Ok(ResolvedProbeTarget::Direct(SocketAddr::new(ip, port)));
        }
        return Err(Some("ssrf_host_rejected"));
    }

    if is_public_external_hostname(host) {
        return resolve_public_host_candidates(host, port, probe_timeout, resolver).await;
    }

    let Ok(Ok(addrs)) = timeout(probe_timeout, lookup_host((host, port))).await else {
        return Err(None);
    };
    let resolved: Vec<SocketAddr> = addrs.collect();
    classify_resolved_node_addrs(host, &resolved, allow_loopback)
}

async fn resolve_public_host_candidates(
    host: &str,
    port: u16,
    probe_timeout: Duration,
    resolver: &BootstrapResolver,
) -> Result<ResolvedProbeTarget, Option<&'static str>> {
    if let Some(cached) = resolver.preferred_ip(host)
        && is_globally_routable_node_ip(cached)
    {
        return Ok(ResolvedProbeTarget::Direct(SocketAddr::new(cached, port)));
    }
    if let Some(cands) = resolver.cached_candidates(host)
        && let Some(ip) = cands
            .into_iter()
            .find(|ip| is_globally_routable_node_ip(*ip))
    {
        return Ok(ResolvedProbeTarget::Direct(SocketAddr::new(ip, port)));
    }

    let dns_timeout = probe_timeout.min(Duration::from_secs(2));
    let sys_addrs: Vec<SocketAddr> = match timeout(dns_timeout, lookup_host((host, port))).await {
        Ok(Ok(iter)) => iter.collect(),
        _ => Vec::new(),
    };

    let sys_classified = if sys_addrs.is_empty() {
        Err(None)
    } else {
        classify_resolved_node_addrs(host, &sys_addrs, false)
    };

    match sys_classified {
        Err(Some(reason)) => Err(Some(reason)),
        Ok(ResolvedProbeTarget::Direct(sa)) => {
            let globals: Vec<IpAddr> = sys_addrs
                .iter()
                .map(SocketAddr::ip)
                .filter(|ip| is_globally_routable_node_ip(*ip))
                .collect();
            if !globals.is_empty() {
                resolver.record_candidates(host, globals);
            }
            Ok(ResolvedProbeTarget::Direct(sa))
        }
        Ok(ResolvedProbeTarget::FakeIpTransparent(fake_sa)) => {
            let real_ips: Vec<IpAddr> = resolver
                .query_bootstrap(host)
                .await
                .into_iter()
                .filter(|ip| is_globally_routable_node_ip(*ip))
                .collect();
            if let Some(&first_real) = real_ips.first() {
                resolver.record_candidates(host, real_ips);
                Ok(ResolvedProbeTarget::Direct(SocketAddr::new(
                    first_real, port,
                )))
            } else {
                Ok(ResolvedProbeTarget::FakeIpTransparent(fake_sa))
            }
        }
        Err(None) => {
            let real_ips: Vec<IpAddr> = resolver
                .query_bootstrap(host)
                .await
                .into_iter()
                .filter(|ip| is_globally_routable_node_ip(*ip))
                .collect();
            if let Some(&first_real) = real_ips.first() {
                resolver.record_candidates(host, real_ips);
                Ok(ResolvedProbeTarget::Direct(SocketAddr::new(
                    first_real, port,
                )))
            } else {
                Err(None)
            }
        }
    }
}

fn unbracket_host(server: &str) -> &str {
    server
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(server)
}
