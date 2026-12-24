//! Tracked bidirectional relay helper wiring `ConnectionTracker`, `TrafficTracker`, and
//! optional `ProxyConnHook` (for Wave 60 `conn.*` cancellation and live byte accounting).

use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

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
    const CANCEL_SHUTDOWN_TIMEOUT: Duration = Duration::from_millis(150);
    let mut hook_cancel = hook_guard.as_ref().map(|g| g.cancel_rx());
    tokio::select! {
        biased;
        _ = cancel_rx => {
            let _ = tokio::time::timeout(CANCEL_SHUTDOWN_TIMEOUT, async {
                let _ = tokio::join!(counted_client.shutdown(), upstream.shutdown());
            })
            .await;
        }
        _ = async {
            match hook_cancel.as_mut() {
                Some(rx) => wait_cancel_rx(rx).await,
                None => std::future::pending().await,
            }
        } => {
            let _ = tokio::time::timeout(CANCEL_SHUTDOWN_TIMEOUT, async {
                let _ = tokio::join!(counted_client.shutdown(), upstream.shutdown());
            })
            .await;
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::io;
    use std::time::Instant;
    use tokio::net::TcpListener;

    struct HangingShutdownStream;

    impl AsyncRead for HangingShutdownStream {
        fn poll_read(
            self: Pin<&mut Self>,
            _: &mut Context<'_>,
            _: &mut ReadBuf<'_>,
        ) -> Poll<io::Result<()>> {
            Poll::Pending
        }
    }

    impl AsyncWrite for HangingShutdownStream {
        fn poll_write(
            self: Pin<&mut Self>,
            _: &mut Context<'_>,
            buf: &[u8],
        ) -> Poll<io::Result<usize>> {
            Poll::Ready(Ok(buf.len()))
        }
        fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
            Poll::Ready(Ok(()))
        }
        fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
            Poll::Pending
        }
    }

    #[tokio::test]
    async fn mixed_relay_cancel_bounds_hanging_upstream_shutdown() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let accept = tokio::spawn(async move { listener.accept().await.unwrap().0 });
        let _peer = TcpStream::connect(addr).await.unwrap();
        let mut client = accept.await.unwrap();

        let tracker = Arc::new(ConnectionTracker::new());
        let traffic = TrafficTracker::new();
        let mut upstream: BoxedStream = Box::new(HangingShutdownStream);
        let meta = RelayMeta {
            target_addr: TargetAddr::Domain("blackhole.test".into(), 443),
            protocol: "https",
            policy_outbound: "direct".into(),
            actual_outbound: "direct".into(),
            outbound_protocol: "direct".into(),
            rule_match: "mode:direct".into(),
            initial_up_bytes: 0,
            conn_hook: None,
        };
        let t2 = Arc::clone(&tracker);
        let cancel_task = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(40)).await;
            let report = t2.reconcile_routing(
                &flx_core::RoutingEngine::compile(&[], "proxy-new"),
                flx_core::RoutingMode::Global,
                "proxy-new",
            );
            assert_eq!(report.invalidated_ids.len(), 1);
        });
        let started = Instant::now();
        tokio::time::timeout(
            Duration::from_secs(2),
            relay_tracked(
                &mut client,
                &mut upstream,
                &tracker,
                &traffic,
                RouteQuery::new(Some("blackhole.test".into()), None),
                meta,
            ),
        )
        .await
        .expect("mixed_relay cancel must not hang on blackhole poll_shutdown");
        cancel_task.await.unwrap();
        assert!(started.elapsed() < Duration::from_secs(1));
    }
}
