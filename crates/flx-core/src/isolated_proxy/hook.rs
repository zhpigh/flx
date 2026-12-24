//! Lightweight zero-dependency connection tracking & cancellation hook for `IsolatedProxyManager`
//! and `MixedInbound` so higher layers (`flx-daemon::conn_tracker`) can observe live streams,
//! record real byte counts, and cancel active connections without violating the one-way crate DAG.

use std::fmt::Debug;
use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt, ReadBuf, copy_bidirectional};
use tokio::net::TcpStream;
use tokio::sync::watch;

use crate::outbound::{BoxedStream, TargetAddr};

/// Metadata describing a newly opened proxied connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProxyConnMeta {
    pub network: String,
    pub host: String,
    pub port: u16,
    pub rule_type: String,
    pub rule_payload: String,
    pub group: Option<String>,
    pub outbound: String,
    pub circle_id: Option<String>,
}

impl ProxyConnMeta {
    pub fn from_target(
        target: &TargetAddr,
        rule_type: impl Into<String>,
        rule_payload: impl Into<String>,
        outbound: impl Into<String>,
    ) -> Self {
        let (host, port) = match target {
            TargetAddr::Socket(sa) => (sa.ip().to_string(), sa.port()),
            TargetAddr::Domain(h, p) => (h.clone(), *p),
        };
        Self {
            network: "tcp".to_string(),
            host,
            port,
            rule_type: rule_type.into(),
            rule_payload: rule_payload.into(),
            group: None,
            outbound: outbound.into(),
            circle_id: None,
        }
    }
}

/// Active connection handle returned by [`ProxyConnHook::on_open`].
/// Dropping the guard finalizes the connection and moves it into bounded history.
pub trait ProxyConnGuard: Send + Sync {
    fn add_bytes(&self, upload: u64, download: u64);
    fn cancel_rx(&self) -> watch::Receiver<bool>;
}

/// Observer hook registered by `flx-daemon` on `IsolatedProxyManager` and `MixedInbound`.
pub trait ProxyConnHook: Send + Sync + Debug {
    fn on_open(&self, meta: ProxyConnMeta) -> Option<Box<dyn ProxyConnGuard>>;
}

/// Wait until a `watch::Receiver<bool>` observes `true` (or sender closes).
pub async fn wait_cancel_rx(rx: &mut watch::Receiver<bool>) {
    if *rx.borrow() {
        return;
    }
    while rx.changed().await.is_ok() {
        if *rx.borrow() {
            return;
        }
    }
}

/// Copy bidirectionally between `client` and `upstream`, reporting live upload/download bytes
/// and immediately aborting the stream if the tracker's cancellation token fires.
pub async fn relay_with_optional_hook(
    client: &mut TcpStream,
    upstream: &mut BoxedStream,
    hook: Option<&Arc<dyn ProxyConnHook>>,
    meta: ProxyConnMeta,
    initial_up_bytes: u64,
) {
    let guard = hook.and_then(|h| h.on_open(meta));
    if let Some(ref g) = guard {
        if initial_up_bytes > 0 {
            g.add_bytes(initial_up_bytes, 0);
        }
        let mut cancel_rx = g.cancel_rx();
        let mut counted = HookCountingStream {
            inner: client,
            guard: g.as_ref(),
        };
        const CANCEL_SHUTDOWN_TIMEOUT: Duration = Duration::from_millis(150);
        tokio::select! {
            biased;
            _ = wait_cancel_rx(&mut cancel_rx) => {
                let _ = tokio::time::timeout(CANCEL_SHUTDOWN_TIMEOUT, async {
                    let _ = tokio::join!(counted.inner.shutdown(), upstream.shutdown());
                })
                .await;
            }
            _ = copy_bidirectional(&mut counted, upstream) => {}
        }
    } else {
        let _ = copy_bidirectional(client, upstream).await;
    }
}

struct HookCountingStream<'a> {
    inner: &'a mut TcpStream,
    guard: &'a dyn ProxyConnGuard,
}

impl AsyncRead for HookCountingStream<'_> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buf.filled().len();
        let poll = Pin::new(&mut *self.inner).poll_read(cx, buf);
        if let Poll::Ready(Ok(())) = &poll {
            let delta = buf.filled().len().saturating_sub(before) as u64;
            if delta > 0 {
                self.guard.add_bytes(delta, 0);
            }
        }
        poll
    }
}

impl AsyncWrite for HookCountingStream<'_> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let poll = Pin::new(&mut *self.inner).poll_write(cx, buf);
        if let Poll::Ready(Ok(n)) = &poll
            && *n > 0
        {
            self.guard.add_bytes(0, *n as u64);
        }
        poll
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut *self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut *self.inner).poll_shutdown(cx)
    }
}
