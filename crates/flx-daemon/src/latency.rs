//! Concurrent TCP latency prober backed by `BootstrapResolver` and bounded by a Semaphore (<= 16).

use std::io::ErrorKind;
use std::sync::Arc;
use std::time::Duration;

use flx_core::vec_map::VecMap;
use flx_core::{
    NodeProbeResult, OutboundError, OutboundNode, OutboundProtocol, ProbeLatency, Transport,
};
use flx_proto::{
    BootstrapResolver, HandshakeProbeConfig, is_public_domain, probe_nodes_handshake_with_resolver,
};
use serde::Serialize;
use tokio::sync::Semaphore;

pub const MAX_LATENCY_CONCURRENCY: usize = 16;

#[derive(Debug, Clone, Serialize)]
pub struct NodeLatencyResult {
    pub name: String,
    pub host: String,
    pub port: u16,
    pub reachable: bool,
    pub rtt_ms: Option<u64>,
    pub latency: ProbeLatency,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Probe TCP connect RTT concurrently across `targets` using the shared global `BootstrapResolver`.
pub async fn probe_nodes_latency(
    targets: Vec<OutboundNode>,
    timeout_ms: u64,
) -> Vec<NodeLatencyResult> {
    probe_nodes_latency_with_resolver(targets, timeout_ms, BootstrapResolver::global()).await
}

/// Probe TCP connect RTT concurrently across `targets` with a caller-supplied `BootstrapResolver`.
pub async fn probe_nodes_latency_with_resolver(
    targets: Vec<OutboundNode>,
    timeout_ms: u64,
    resolver: Arc<BootstrapResolver>,
) -> Vec<NodeLatencyResult> {
    let sem = Arc::new(Semaphore::new(MAX_LATENCY_CONCURRENCY));
    prewarm_shared_domains(&targets, &resolver, &sem).await;
    let timeout = Duration::from_millis(timeout_ms);
    let mut receivers = Vec::with_capacity(targets.len());
    for node in targets {
        let permit_sem = Arc::clone(&sem);
        let node_resolver = Arc::clone(&resolver);
        let (tx, rx) = tokio::sync::oneshot::channel();
        flx_core::spawn_boxed(async move {
            let _ = tx.send(probe_single_node_tcp(node, permit_sem, timeout, node_resolver).await);
        });
        receivers.push(rx);
    }
    collect_probe_receivers(receivers).await
}

/// Probe TCP connect RTT concurrently across `targets` over an explicit `Transport` (used by
/// deterministic loopback-mapped failover tests while exercising real Bootstrap UDP DNS & caching).
pub async fn probe_nodes_latency_with_transport(
    targets: Vec<OutboundNode>,
    timeout_ms: u64,
    resolver: Arc<BootstrapResolver>,
    transport: Arc<dyn Transport>,
) -> Vec<NodeLatencyResult> {
    let sem = Arc::new(Semaphore::new(MAX_LATENCY_CONCURRENCY));
    prewarm_shared_domains(&targets, &resolver, &sem).await;
    let timeout = Duration::from_millis(timeout_ms);
    let mut receivers = Vec::with_capacity(targets.len());
    for node in targets {
        let permit_sem = Arc::clone(&sem);
        let node_resolver = Arc::clone(&resolver);
        let node_transport = Arc::clone(&transport);
        let (tx, rx) = tokio::sync::oneshot::channel();
        flx_core::spawn_boxed(async move {
            let res = probe_single_node_transport(
                node,
                permit_sem,
                timeout,
                node_resolver,
                node_transport,
            )
            .await;
            let _ = tx.send(res);
        });
        receivers.push(rx);
    }
    collect_probe_receivers(receivers).await
}

async fn collect_probe_receivers(
    receivers: Vec<tokio::sync::oneshot::Receiver<NodeLatencyResult>>,
) -> Vec<NodeLatencyResult> {
    let mut results = Vec::with_capacity(receivers.len());
    for rx in receivers {
        if let Ok(res) = rx.await {
            results.push(res);
        }
    }
    results
}

/// Pre-resolve public domains shared by multiple nodes (e.g. `Hong Kong 01..10` on one IEPL host)
/// once concurrently so multi-port sibling nodes hit the 120s cache without redundant DNS queries.
async fn prewarm_shared_domains(
    targets: &[OutboundNode],
    resolver: &Arc<BootstrapResolver>,
    sem: &Arc<Semaphore>,
) {
    let mut counts: VecMap<String, (usize, u16)> = VecMap::new();
    for node in targets {
        if node.name == "direct"
            || node.protocol == OutboundProtocol::Direct
            || node.protocol == OutboundProtocol::Reject
            || node.server.is_empty()
            || node.port == 0
            || !is_public_domain(&node.server)
        {
            continue;
        }
        let key = node
            .server
            .trim()
            .trim_end_matches('.')
            .to_ascii_lowercase();
        let entry = counts.entry(key).or_insert((0, node.port));
        entry.0 += 1;
    }

    let mut handles = Vec::new();
    for (host, (count, port)) in counts {
        if count < 2 || resolver.preferred_ip(&host).is_some() {
            continue;
        }
        let res = Arc::clone(resolver);
        let permit_sem = Arc::clone(sem);
        handles.push(flx_core::spawn_boxed(async move {
            if let Ok(_permit) = permit_sem.acquire_owned().await {
                let _ = res.resolve_candidates(&host, port).await;
            }
        }));
    }
    for h in handles {
        let _ = h.await;
    }
}

fn short_circuit_builtin(node: &OutboundNode) -> Option<NodeLatencyResult> {
    if node.name == "direct" || node.protocol == OutboundProtocol::Direct {
        return Some(NodeLatencyResult {
            name: node.name.clone(),
            host: "direct".to_string(),
            port: 0,
            reachable: true,
            rtt_ms: Some(0),
            latency: ProbeLatency::Untested,
            error: None,
        });
    }
    if !node.protocol.is_dialable()
        || node.protocol == OutboundProtocol::Reject
        || node.server.is_empty()
        || node.port == 0
    {
        return Some(NodeLatencyResult {
            name: node.name.clone(),
            host: node.server.clone(),
            port: node.port,
            reachable: false,
            rtt_ms: None,
            latency: ProbeLatency::Untested,
            error: Some("non-dialable outbound".to_string()),
        });
    }
    None
}

fn outcome_to_result(node: OutboundNode, outcome: Result<Duration, String>) -> NodeLatencyResult {
    match outcome {
        Ok(rtt) => {
            let latency = ProbeLatency::from_elapsed(rtt);
            NodeLatencyResult {
                name: node.name,
                host: node.server,
                port: node.port,
                reachable: true,
                rtt_ms: latency.millis().map(u64::from),
                latency,
                error: None,
            }
        }
        Err(err_msg) => {
            let latency = if err_msg == "timeout" {
                ProbeLatency::Timeout
            } else {
                ProbeLatency::Unreachable
            };
            NodeLatencyResult {
                name: node.name,
                host: node.server,
                port: node.port,
                reachable: false,
                rtt_ms: None,
                latency,
                error: Some(err_msg),
            }
        }
    }
}

fn core_probe_to_result(node: &OutboundNode, res: &NodeProbeResult) -> NodeLatencyResult {
    match res.latency {
        ProbeLatency::ReachableMs(ms) => NodeLatencyResult {
            name: node.name.clone(),
            host: node.server.clone(),
            port: node.port,
            reachable: true,
            rtt_ms: Some(u64::from(ms.get())),
            latency: res.latency,
            error: None,
        },
        ProbeLatency::Timeout => NodeLatencyResult {
            name: node.name.clone(),
            host: node.server.clone(),
            port: node.port,
            reachable: false,
            rtt_ms: None,
            latency: ProbeLatency::Timeout,
            error: Some("timeout".to_string()),
        },
        ProbeLatency::Unreachable => NodeLatencyResult {
            name: node.name.clone(),
            host: node.server.clone(),
            port: node.port,
            reachable: false,
            rtt_ms: None,
            latency: ProbeLatency::Unreachable,
            error: Some("unreachable".to_string()),
        },
        ProbeLatency::Untested => NodeLatencyResult {
            name: node.name.clone(),
            host: node.server.clone(),
            port: node.port,
            reachable: false,
            rtt_ms: None,
            latency: ProbeLatency::Untested,
            error: res
                .skip_reason
                .clone()
                .or_else(|| Some("untested".to_string())),
        },
    }
}

/// Probe `targets` concurrently via real end-to-end TLS/QUIC/TCP handshakes (`NonZeroU32` >= 1 ms
/// ceiling, single bounded Semaphore concurrency `<= MAX_LATENCY_CONCURRENCY`, strict SSRF guards,
/// and Fake-IP `198.18.0.0/15` transparent bypass via clean Bootstrap UDP/DoH DNS).
///
/// Production entry point: loopback targets are ALWAYS rejected (`allow_loopback_for_test = false`).
pub async fn probe_nodes_latency_core(
    targets: Vec<OutboundNode>,
    timeout_ms: u64,
) -> (Vec<NodeLatencyResult>, Vec<NodeProbeResult>) {
    probe_nodes_latency_core_with_loopback(targets, timeout_ms, false).await
}

/// Internal latency probe entry point permitting literal loopback targets ONLY when explicitly
/// enabled by the daemon runtime's test-only flag (`DaemonRuntime::allow_loopback_sub_fetch`),
/// using a single bounded semaphore so total concurrency never exceeds `MAX_LATENCY_CONCURRENCY`.
pub(crate) async fn probe_nodes_latency_core_with_loopback(
    targets: Vec<OutboundNode>,
    timeout_ms: u64,
    allow_loopback_for_test: bool,
) -> (Vec<NodeLatencyResult>, Vec<NodeProbeResult>) {
    probe_nodes_latency_handshake_with_resolver(
        targets,
        timeout_ms,
        allow_loopback_for_test,
        BootstrapResolver::global(),
    )
    .await
}

/// Real handshake latency prober accepting a caller-supplied `BootstrapResolver` for deterministic
/// end-to-end tests of Fake-IP DNS bypass and TLS/AnyTLS handshake timing.
pub async fn probe_nodes_latency_handshake_with_resolver(
    targets: Vec<OutboundNode>,
    timeout_ms: u64,
    allow_loopback_for_test: bool,
    resolver: Arc<BootstrapResolver>,
) -> (Vec<NodeLatencyResult>, Vec<NodeProbeResult>) {
    let mut slots: Vec<Option<NodeLatencyResult>> = vec![None; targets.len()];
    let mut probe_idx = Vec::new();
    let mut probe_nodes = Vec::new();

    for (idx, node) in targets.iter().enumerate() {
        if let Some(res) = short_circuit_builtin(node) {
            slots[idx] = Some(res);
        } else {
            probe_idx.push(idx);
            probe_nodes.push(node.clone());
        }
    }

    let cfg = HandshakeProbeConfig {
        max_concurrency: MAX_LATENCY_CONCURRENCY,
        timeout: Duration::from_millis(timeout_ms),
        allow_loopback_for_test,
    };

    let probed = if probe_nodes.is_empty() {
        Vec::new()
    } else {
        probe_nodes_handshake_with_resolver(&probe_nodes, cfg, resolver).await
    };

    let mut core_results = Vec::with_capacity(probed.len());
    for (idx, probe) in probe_idx.into_iter().zip(probed) {
        slots[idx] = Some(core_probe_to_result(&targets[idx], &probe));
        core_results.push(probe);
    }

    let results = slots.into_iter().flatten().collect();
    (results, core_results)
}

async fn probe_single_node_tcp(
    node: OutboundNode,
    permit_sem: Arc<Semaphore>,
    timeout: Duration,
    resolver: Arc<BootstrapResolver>,
) -> NodeLatencyResult {
    if let Some(res) = short_circuit_builtin(&node) {
        return res;
    }
    let Ok(_permit) = permit_sem.acquire_owned().await else {
        return outcome_to_result(node, Err("semaphore closed".to_string()));
    };
    let outcome = match resolver.dial_tcp(&node.server, node.port, timeout).await {
        Ok((stream, _sa, rtt)) => {
            drop(stream);
            Ok(rtt)
        }
        Err(e) if e.kind() == ErrorKind::TimedOut => Err("timeout".to_string()),
        Err(e) => Err(e.kind().to_string()),
    };
    outcome_to_result(node, outcome)
}

async fn probe_single_node_transport(
    node: OutboundNode,
    permit_sem: Arc<Semaphore>,
    timeout: Duration,
    resolver: Arc<BootstrapResolver>,
    transport: Arc<dyn Transport>,
) -> NodeLatencyResult {
    if let Some(res) = short_circuit_builtin(&node) {
        return res;
    }
    let Ok(_permit) = permit_sem.acquire_owned().await else {
        return outcome_to_result(node, Err("semaphore closed".to_string()));
    };
    let outcome = match resolver
        .dial_tcp_with_transport(transport, &node.server, node.port, timeout)
        .await
    {
        Ok((stream, _sa, rtt)) => {
            drop(stream);
            Ok(rtt)
        }
        Err(OutboundError::Io(e)) if e.kind() == ErrorKind::TimedOut => Err("timeout".to_string()),
        Err(OutboundError::Io(e)) => Err(e.kind().to_string()),
        Err(e) => Err(e.to_string()),
    };
    outcome_to_result(node, outcome)
}
