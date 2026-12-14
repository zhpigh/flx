//! Concurrent TCP latency prober bounded by a Semaphore (<= 8 in-flight dials).

use std::sync::Arc;
use std::time::{Duration, Instant};

use flx_core::{OutboundNode, OutboundProtocol};
use serde::Serialize;
use tokio::net::TcpStream;
use tokio::sync::Semaphore;

const MAX_LATENCY_CONCURRENCY: usize = 8;

#[derive(Debug, Clone, Serialize)]
pub(crate) struct NodeLatencyResult {
    pub name: String,
    pub host: String,
    pub port: u16,
    pub reachable: bool,
    pub rtt_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Probe TCP connect RTT concurrently across `targets` with bounded concurrency (<= 8).
pub(crate) async fn probe_nodes_latency(
    targets: Vec<OutboundNode>,
    timeout_ms: u64,
) -> Vec<NodeLatencyResult> {
    let sem = Arc::new(Semaphore::new(MAX_LATENCY_CONCURRENCY));
    let timeout = Duration::from_millis(timeout_ms);
    let mut handles = Vec::with_capacity(targets.len());

    for node in targets {
        let permit_sem = Arc::clone(&sem);
        handles.push(tokio::spawn(async move {
            probe_single_node(node, permit_sem, timeout).await
        }));
    }

    let mut results = Vec::with_capacity(handles.len());
    for h in handles {
        if let Ok(res) = h.await {
            results.push(res);
        }
    }
    results
}

async fn probe_single_node(
    node: OutboundNode,
    permit_sem: Arc<Semaphore>,
    timeout: Duration,
) -> NodeLatencyResult {
    if node.name == "direct" || node.protocol == OutboundProtocol::Direct {
        return NodeLatencyResult {
            name: node.name,
            host: "direct".to_string(),
            port: 0,
            reachable: true,
            rtt_ms: Some(0),
            error: None,
        };
    }
    if node.protocol == OutboundProtocol::Reject || node.server.is_empty() || node.port == 0 {
        return NodeLatencyResult {
            name: node.name,
            host: node.server,
            port: node.port,
            reachable: false,
            rtt_ms: None,
            error: Some("non-dialable outbound".to_string()),
        };
    }

    let _permit = match permit_sem.acquire_owned().await {
        Ok(p) => p,
        Err(_) => {
            return NodeLatencyResult {
                name: node.name,
                host: node.server,
                port: node.port,
                reachable: false,
                rtt_ms: None,
                error: Some("semaphore closed".to_string()),
            };
        }
    };

    let started = Instant::now();
    match tokio::time::timeout(
        timeout,
        TcpStream::connect((node.server.as_str(), node.port)),
    )
    .await
    {
        Ok(Ok(stream)) => {
            drop(stream);
            let rtt = started.elapsed().as_millis() as u64;
            NodeLatencyResult {
                name: node.name,
                host: node.server,
                port: node.port,
                reachable: true,
                rtt_ms: Some(rtt),
                error: None,
            }
        }
        Ok(Err(e)) => NodeLatencyResult {
            name: node.name,
            host: node.server,
            port: node.port,
            reachable: false,
            rtt_ms: None,
            error: Some(e.kind().to_string()),
        },
        Err(_) => NodeLatencyResult {
            name: node.name,
            host: node.server,
            port: node.port,
            reachable: false,
            rtt_ms: None,
            error: Some("timeout".to_string()),
        },
    }
}
