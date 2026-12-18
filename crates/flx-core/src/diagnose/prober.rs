//! Bounded-concurrency real TCP handshake latency prober with zero-fake-0ms guarantees.
//!
//! Uses `tokio::net::TcpStream` + `tokio::sync::Semaphore` + strict timeouts, enforces
//! `ProbeLatency::ReachableMs(NonZeroU32)` (`>= 1 ms` ceiling even on fast loopback),
//! strictly skips non-dialable protocols and SSRF-forbidden hosts (with explicit test-only
//! loopback override), and integrates directly with `AdaptiveNodeScorer` EWMA smoothing.

use std::net::{IpAddr, SocketAddr};
use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Serialize;
use tokio::net::{TcpStream, lookup_host};
use tokio::sync::Semaphore;
use tokio::time::timeout;

use crate::config::{OutboundNode, OutboundProtocol, is_info_placeholder_name};
use crate::routing::AdaptiveNodeScorer;
use crate::subscription::guard::{
    is_globally_routable_node_ip, is_strict_loopback_ip, validate_imported_node_host_with_loopback,
};

pub const DEFAULT_PROBE_CONCURRENCY: usize = 16;
pub const MAX_PROBE_CONCURRENCY: usize = 64;
pub const DEFAULT_PROBE_TIMEOUT_MS: u64 = 3_000;
pub const MIN_PROBE_TIMEOUT_MS: u64 = 50;
pub const MAX_PROBE_TIMEOUT_MS: u64 = 30_000;

/// Strongly typed probe latency state that makes deceptive `0 ms` results unrepresentable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize)]
#[serde(tag = "status", content = "latency_ms", rename_all = "snake_case")]
pub enum ProbeLatency {
    #[default]
    Untested,
    /// Real observed TCP handshake latency in milliseconds, strictly `>= 1 ms` (sub-ms rounded up).
    ReachableMs(NonZeroU32),
    Timeout,
    Unreachable,
}

impl ProbeLatency {
    /// Convert a measured `Duration` into `ReachableMs(>= 1)`, rounding sub-millisecond
    /// durations up to `1 ms` so loopback/LAN probes never report a misleading `0 ms`.
    pub fn from_elapsed(elapsed: Duration) -> Self {
        let ceil_ms = elapsed.as_nanos().div_ceil(1_000_000);
        let clamped = ceil_ms.clamp(1, u32::MAX as u128) as u32;
        Self::ReachableMs(NonZeroU32::new(clamped).unwrap_or(NonZeroU32::MIN))
    }

    pub const fn millis(self) -> Option<u32> {
        match self {
            Self::ReachableMs(ms) => Some(ms.get()),
            Self::Untested | Self::Timeout | Self::Unreachable => None,
        }
    }

    pub const fn is_reachable(self) -> bool {
        matches!(self, Self::ReachableMs(_))
    }
}

/// Configuration for `TcpLatencyProber`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TcpLatencyProberConfig {
    pub max_concurrency: usize,
    pub timeout: Duration,
    /// Production default is strictly `false` (all non-global / loopback targets blocked by SSRF guard).
    /// Set to `true` ONLY via `with_loopback_allowed_for_test()` in local loopback tests.
    pub allow_loopback_for_test: bool,
}

impl Default for TcpLatencyProberConfig {
    fn default() -> Self {
        Self {
            max_concurrency: DEFAULT_PROBE_CONCURRENCY,
            timeout: Duration::from_millis(DEFAULT_PROBE_TIMEOUT_MS),
            allow_loopback_for_test: false,
        }
    }
}

impl TcpLatencyProberConfig {
    pub fn sanitized(self) -> Self {
        let min_t = Duration::from_millis(MIN_PROBE_TIMEOUT_MS);
        let max_t = Duration::from_millis(MAX_PROBE_TIMEOUT_MS);
        Self {
            max_concurrency: self.max_concurrency.clamp(1, MAX_PROBE_CONCURRENCY),
            timeout: self.timeout.clamp(min_t, max_t),
            allow_loopback_for_test: self.allow_loopback_for_test,
        }
    }

    /// Test-only helper permitting strict native loopback (`127.0.0.0/8` / `::1`) targets
    /// while still blocking private RFC1918, cloud metadata, link-local, ULA, and NAT64 hosts.
    pub fn with_loopback_allowed_for_test(mut self) -> Self {
        self.allow_loopback_for_test = true;
        self
    }
}

/// Per-node probe result (RSI #06 Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NodeProbeResult {
    pub node_name: String,
    pub latency: ProbeLatency,
    pub skipped: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skip_reason: Option<String>,
}

/// Reusable bounded-concurrency TCP latency prober.
#[derive(Debug, Clone)]
pub struct TcpLatencyProber {
    config: TcpLatencyProberConfig,
}

impl Default for TcpLatencyProber {
    fn default() -> Self {
        Self::new(TcpLatencyProberConfig::default())
    }
}

impl TcpLatencyProber {
    pub fn new(config: TcpLatencyProberConfig) -> Self {
        Self {
            config: config.sanitized(),
        }
    }

    pub const fn config(&self) -> TcpLatencyProberConfig {
        self.config
    }

    /// Probe a batch of `OutboundNode`s concurrently with bounded parallelism (`Semaphore`).
    /// Preserves input ordering, strictly skips non-dialable protocols & SSRF-forbidden hosts.
    pub async fn probe_nodes(&self, nodes: &[OutboundNode]) -> Vec<NodeProbeResult> {
        let cfg = self.config;
        let sem = Arc::new(Semaphore::new(cfg.max_concurrency));
        let mut results: Vec<Option<NodeProbeResult>> = vec![None; nodes.len()];
        let mut pending = Vec::new();

        for (idx, node) in nodes.iter().enumerate() {
            let name = node.name.clone();
            if let Some(reason) = preflight_skip_reason(node, cfg.allow_loopback_for_test) {
                results[idx] = Some(NodeProbeResult {
                    node_name: name,
                    latency: ProbeLatency::Untested,
                    skipped: true,
                    skip_reason: Some(reason.to_string()),
                });
                continue;
            }
            let server = node.server.trim().to_string();
            let port = node.port;
            let sem_clone = Arc::clone(&sem);
            let (tx, rx) = tokio::sync::oneshot::channel();
            crate::spawn_boxed(async move {
                let res = match sem_clone.acquire_owned().await {
                    Ok(_permit) => {
                        let (latency, skip_reason) = probe_single_tcp(
                            &server,
                            port,
                            cfg.timeout,
                            cfg.allow_loopback_for_test,
                        )
                        .await;
                        NodeProbeResult {
                            node_name: name,
                            latency,
                            skipped: skip_reason.is_some(),
                            skip_reason: skip_reason.map(String::from),
                        }
                    }
                    Err(_) => NodeProbeResult {
                        node_name: name,
                        latency: ProbeLatency::Unreachable,
                        skipped: false,
                        skip_reason: None,
                    },
                };
                let _ = tx.send(res);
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

    /// Probe `nodes` concurrently and feed all non-skipped results into `AdaptiveNodeScorer`
    /// (EWMA latency/jitter smoothing & failure circuit-breaker).
    pub async fn probe_nodes_and_update_scorer(
        &self,
        nodes: &[OutboundNode],
        scorer: &AdaptiveNodeScorer,
    ) -> Vec<NodeProbeResult> {
        let results = self.probe_nodes(nodes).await;
        apply_probe_results_to_scorer(&results, scorer);
        results
    }
}

/// Apply completed probe results to an `AdaptiveNodeScorer` (EWMA smoother).
/// Skipped / `Untested` nodes are ignored so they never pollute latency scores or trip circuits.
pub fn apply_probe_results_to_scorer(results: &[NodeProbeResult], scorer: &AdaptiveNodeScorer) {
    let now = Instant::now();
    for res in results {
        match res.latency {
            ProbeLatency::ReachableMs(ms) => {
                scorer.record_success_at(&res.node_name, u64::from(ms.get()), now);
            }
            ProbeLatency::Timeout | ProbeLatency::Unreachable => {
                scorer.record_failure_at(&res.node_name, now);
            }
            ProbeLatency::Untested => {}
        }
    }
}

fn preflight_skip_reason(node: &OutboundNode, allow_loopback: bool) -> Option<&'static str> {
    if matches!(
        node.protocol,
        OutboundProtocol::Direct | OutboundProtocol::Reject
    ) || !node.protocol.is_dialable()
    {
        return Some("non_dialable_protocol");
    }
    if is_info_placeholder_name(&node.name) {
        return Some("info_placeholder_node");
    }
    if node.port == 0 {
        return Some("invalid_port");
    }
    if validate_imported_node_host_with_loopback(&node.server, true, allow_loopback).is_err() {
        return Some("ssrf_host_rejected");
    }
    None
}

fn is_allowed_resolved_ip(ip: IpAddr, allow_loopback: bool) -> bool {
    is_globally_routable_node_ip(ip) || (allow_loopback && is_strict_loopback_ip(ip))
}

async fn probe_single_tcp(
    server: &str,
    port: u16,
    probe_timeout: Duration,
    allow_loopback: bool,
) -> (ProbeLatency, Option<&'static str>) {
    let unbracketed = server
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(server);

    let target_addr: SocketAddr = if let Ok(ip) = unbracketed.parse::<IpAddr>() {
        if !is_allowed_resolved_ip(ip, allow_loopback) {
            return (ProbeLatency::Untested, Some("ssrf_host_rejected"));
        }
        SocketAddr::new(ip, port)
    } else {
        let Ok(Ok(addrs)) = timeout(probe_timeout, lookup_host((unbracketed, port))).await else {
            return (ProbeLatency::Unreachable, None);
        };
        let mut chosen = None;
        for addr in addrs {
            if !is_allowed_resolved_ip(addr.ip(), allow_loopback) {
                return (ProbeLatency::Untested, Some("ssrf_dns_resolved_non_global"));
            }
            if chosen.is_none() {
                chosen = Some(addr);
            }
        }
        let Some(sa) = chosen else {
            return (ProbeLatency::Unreachable, None);
        };
        sa
    };

    let started = Instant::now();
    match timeout(probe_timeout, TcpStream::connect(target_addr)).await {
        Ok(Ok(stream)) => {
            drop(stream);
            (ProbeLatency::from_elapsed(started.elapsed()), None)
        }
        Ok(Err(_)) => (ProbeLatency::Unreachable, None),
        Err(_) => (ProbeLatency::Timeout, None),
    }
}
