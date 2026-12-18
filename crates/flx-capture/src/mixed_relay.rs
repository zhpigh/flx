//! Tracked bidirectional relay helper wiring `ConnectionTracker`, `TrafficTracker`, and
//! optional `ProxyConnHook` (for Wave 60 `conn.*` cancellation and live byte accounting).

use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use flx_core::outbound::BoxedStream;
use flx_core::{
    ProxyConnGuard, ProxyConnHook, ProxyConnMeta, RouteQuery, TargetAddr, wait_cancel_rx,
};
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt, ReadBuf, copy_bidirectional};
use tokio::net::TcpStream;

use crate::tracker::ConnectionTracker;
use crate::traffic::{CountingTcpStream, TrafficTracker};

pub(crate) struct RelayMeta {
    pub(crate) target_addr: TargetAddr,
    pub(crate) protocol: &'static str,
    pub(crate) policy_outbound: String,
    pub(crate) actual_outbound: String,
    pub(crate) outbound_protocol: String,
    pub(crate) rule_match: String,
    pub(crate) initial_up_bytes: u64,
    pub(crate) conn_hook: Option<Arc<dyn ProxyConnHook>>,
}

fn classify_rule_type(rule_match: &str, outbound: &str) -> &'static str {
    let upper = rule_match.to_ascii_uppercase();
    if upper.contains("DOMAIN-SUFFIX") || upper.contains("DOMAIN_SUFFIX") {
        "DOMAIN-SUFFIX"
    } else if upper.contains("GEOIP") || upper.contains("CHINA_DIRECT") {
        "GEOIP"
    } else if upper.contains("IP-CIDR") || upper.contains("IP_CIDR") {
        "IP-CIDR"
    } else if rule_match == "mode:direct" || outbound.eq_ignore_ascii_case("direct") {
        "DIRECT"
    } else {
        "FINAL"
    }
}

pub(crate) async fn relay_tracked(
    client: &mut TcpStream,
    upstream: &mut BoxedStream,
    tracker: &ConnectionTracker,
    traffic: &TrafficTracker,
    query: RouteQuery,
    meta: RelayMeta,
) {
    let target_str = meta.target_addr.to_string();
    let group =
        (meta.policy_outbound != meta.actual_outbound).then(|| meta.policy_outbound.clone());
    let hook_guard = meta.conn_hook.as_ref().and_then(|h| {
        let mut cm = ProxyConnMeta::from_target(
            &meta.target_addr,
            classify_rule_type(&meta.rule_match, &meta.actual_outbound),
            meta.rule_match.clone(),
            meta.actual_outbound.clone(),
        );
        cm.group = group;
        h.on_open(cm)
    });
    if let Some(ref g) = hook_guard
        && meta.initial_up_bytes > 0
    {
        g.add_bytes(meta.initial_up_bytes, 0);
    }
    let (conn_id, cancel_rx) = tracker.register(query, meta.policy_outbound);
    let tconn = traffic.begin_connection_with_protocol(
        target_str,
        meta.protocol,
        meta.actual_outbound,
        meta.outbound_protocol,
        meta.rule_match,
    );
    tconn.add_up(meta.initial_up_bytes);
    let mut counted_client = HookedCountingStream {
        inner: tconn.wrap_client(client),
        guard: hook_guard.as_deref(),
    };
    let mut hook_cancel = hook_guard.as_ref().map(|g| g.cancel_rx());
    tokio::select! {
        biased;
        _ = cancel_rx => {
            let _ = counted_client.shutdown().await;
            let _ = upstream.shutdown().await;
        }
        _ = async {
            match hook_cancel.as_mut() {
                Some(rx) => wait_cancel_rx(rx).await,
                None => std::future::pending().await,
            }
        } => {
            let _ = counted_client.shutdown().await;
            let _ = upstream.shutdown().await;
        }
        _ = copy_bidirectional(&mut counted_client, upstream) => {}
    }
    drop(hook_guard);
    drop(tconn);
    tracker.unregister(&conn_id);
}

struct HookedCountingStream<'a> {
    inner: CountingTcpStream<'a>,
    guard: Option<&'a dyn ProxyConnGuard>,
}

impl AsyncRead for HookedCountingStream<'_> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let before = buf.filled().len();
        let res = Pin::new(&mut self.inner).poll_read(cx, buf);
        if let Poll::Ready(Ok(())) = &res
            && let Some(g) = self.guard
        {
            let delta = buf.filled().len().saturating_sub(before) as u64;
            if delta > 0 {
                g.add_bytes(delta, 0);
            }
        }
        res
    }
}

impl AsyncWrite for HookedCountingStream<'_> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        let res = Pin::new(&mut self.inner).poll_write(cx, buf);
        if let Poll::Ready(Ok(n)) = &res
            && *n > 0
            && let Some(g) = self.guard
        {
            g.add_bytes(0, *n as u64);
        }
        res
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}
