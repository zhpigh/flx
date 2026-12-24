//! Accept loop, real-time byte-counting stream wrapper, and graceful connection draining
//! for `TunnelManager` (`tokio::io::copy_bidirectional`, zero `unsafe`).

use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::task::{Context, Poll};
use std::time::Duration;

use flx_core::VecMap;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf, copy_bidirectional};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{RwLock, watch};
use tokio::task::{JoinHandle, JoinSet};

use crate::conn_tracker::{ConnOpenSpec, LiveConnGuard, sanitize_conn_host_lossy};
use crate::runtime::DaemonRuntime;
use crate::tunnel::chain::{DialTunnelSpec, dial_tunnel_upstream};
use crate::tunnel::guard::ValidatedTunnelTarget;
use crate::tunnel::hops::ValidatedHop;
use crate::tunnel::{ActiveTunnelEntry, MAX_CONNS_PER_TUNNEL, TunnelStats, TunnelVia, unix_now_ms};

pub(crate) struct TunnelLoopArgs {
    pub(crate) tunnel_id: String,
    pub(crate) listener: TcpListener,
    pub(crate) ttl: Duration,
    pub(crate) max_idle_secs: Option<u64>,
    pub(crate) rt: DaemonRuntime,
    pub(crate) via: TunnelVia,
    pub(crate) target: ValidatedTunnelTarget,
    pub(crate) hops: Vec<ValidatedHop>,
    pub(crate) allow_loopback: bool,
    pub(crate) allow_loopback_hops: bool,
    pub(crate) enable_keepalive: bool,
    pub(crate) stats: Arc<TunnelStats>,
    pub(crate) idle_reaped: Arc<AtomicU64>,
    pub(crate) shutdown_tx: watch::Sender<bool>,
    pub(crate) shutdown_rx: watch::Receiver<bool>,
    pub(crate) daemon_rx: Option<watch::Receiver<bool>>,
    pub(crate) entries: Arc<RwLock<VecMap<String, ActiveTunnelEntry>>>,
}

pub(crate) fn spawn_tunnel_loop(mut args: TunnelLoopArgs) -> JoinHandle<()> {
    flx_core::spawn_boxed(async move {
        let mut conns = JoinSet::new();
        let sleep = tokio::time::sleep(args.ttl);
        tokio::pin!(sleep);
        let mut idle_tick = args.max_idle_secs.map(|s| {
            let period_ms = (s.saturating_mul(1000) / 4).clamp(100, 1000);
            tokio::time::interval(Duration::from_millis(period_ms))
        });
        let hops_shared = Arc::new(args.hops);
        let mut idle_expired = false;
        loop {
            while conns.try_join_next().is_some() {}
            tokio::select! {
                biased;
                _ = &mut sleep => break,
                _ = wait_shutdown(&mut args.shutdown_rx) => break,
                _ = wait_opt_shutdown(&mut args.daemon_rx) => break,
                _ = wait_idle_tick(&mut idle_tick) => {
                    if let Some(max_idle) = args.max_idle_secs
                        && args.stats.active_conns.load(Ordering::Acquire) == 0
                        && unix_now_ms().saturating_sub(
                            args.stats.last_activity_ms.load(Ordering::Acquire)
                        ) >= max_idle.saturating_mul(1000)
                    {
                        let mut guard = args.entries.write().await;
                        if args.stats.active_conns.load(Ordering::Acquire) == 0
                            && unix_now_ms().saturating_sub(
                                args.stats.last_activity_ms.load(Ordering::Acquire)
                            ) >= max_idle.saturating_mul(1000)
                        {
                            args.stats.idle_expired_flag.store(true, Ordering::Release);
                            if guard.remove(&args.tunnel_id).is_some() {
                                args.idle_reaped.fetch_add(1, Ordering::Relaxed);
                            }
                            idle_expired = true;
                            break;
                        }
                    }
                }
                accepted = args.listener.accept() => {
                    let Ok((stream, _peer)) = accepted else { break };
                    let _ = stream.set_nodelay(true);
                    args.stats.touch_activity();
                    let Some(guard) =
                        ActiveConnGuard::try_enter(Arc::clone(&args.stats), MAX_CONNS_PER_TUNNEL)
                    else {
                        drop(stream);
                        continue;
                    };
                    let conn_rx = args.shutdown_rx.clone();
                    let rt_c = args.rt.clone();
                    let via_c = args.via.clone();
                    let target_c = args.target.clone();
                    let hops_c = Arc::clone(&hops_shared);
                    let stats_c = Arc::clone(&args.stats);
                    let allow_lb = args.allow_loopback;
                    let allow_lb_hops = args.allow_loopback_hops;
                    let keepalive = args.enable_keepalive;
                    conns.spawn(async move {
                        let _guard = guard;
                        run_forwarded_conn(
                            stream,
                            ForwardConnArgs {
                                rt: rt_c,
                                via: via_c,
                                target: target_c,
                                hops: hops_c,
                                allow_loopback: allow_lb,
                                allow_loopback_hops: allow_lb_hops,
                                enable_keepalive: keepalive,
                                stats: stats_c,
                            },
                            conn_rx,
                        )
                        .await;
                    });
                }
            }
        }
        drop(args.listener);
        let _ = args.shutdown_tx.send(true);
        let drain = async { while conns.join_next().await.is_some() {} };
        if tokio::time::timeout(Duration::from_millis(500), drain)
            .await
            .is_err()
        {
            conns.abort_all();
            while conns.join_next().await.is_some() {}
        }
        if args.entries.write().await.remove(&args.tunnel_id).is_some() && idle_expired {
            args.idle_reaped.fetch_add(1, Ordering::Relaxed);
        }
    })
}

async fn wait_shutdown(rx: &mut watch::Receiver<bool>) {
    if *rx.borrow() {
        return;
    }
    while rx.changed().await.is_ok() {
        if *rx.borrow() {
            return;
        }
    }
}

async fn wait_opt_shutdown(rx: &mut Option<watch::Receiver<bool>>) {
    match rx {
        Some(r) => wait_shutdown(r).await,
        None => std::future::pending().await,
    }
}

async fn wait_idle_tick(tick: &mut Option<tokio::time::Interval>) {
    match tick {
        Some(t) => {
            t.tick().await;
        }
        None => std::future::pending().await,
    }
}

struct ActiveConnGuard(Arc<TunnelStats>);

impl ActiveConnGuard {
    fn try_enter(stats: Arc<TunnelStats>, max: usize) -> Option<Self> {
        let max_u64 = max as u64;
        let mut cur = stats.active_conns.load(Ordering::Acquire);
        loop {
            if cur >= max_u64 {
                return None;
            }
            match stats.active_conns.compare_exchange_weak(
                cur,
                cur + 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return Some(Self(stats)),
                Err(actual) => cur = actual,
            }
        }
    }
}

impl Drop for ActiveConnGuard {
    fn drop(&mut self) {
        self.0.touch_activity();
        self.0.active_conns.fetch_sub(1, Ordering::AcqRel);
    }
}

struct ForwardConnArgs {
    rt: DaemonRuntime,
    via: TunnelVia,
    target: ValidatedTunnelTarget,
    hops: Arc<Vec<ValidatedHop>>,
    allow_loopback: bool,
    allow_loopback_hops: bool,
    enable_keepalive: bool,
    stats: Arc<TunnelStats>,
}

async fn run_forwarded_conn(
    client: TcpStream,
    args: ForwardConnArgs,
    mut shutdown_rx: watch::Receiver<bool>,
) {
    if *shutdown_rx.borrow() {
        return;
    }
    let (rule_type, group, circle_id) = match &args.via {
        TunnelVia::Direct => ("DIRECT", None, None),
        TunnelVia::Group(g) => ("TUNNEL", Some(g.clone()), None),
        TunnelVia::Circle(c) => ("TUNNEL", None, Some(c.clone())),
        TunnelVia::Auto | TunnelVia::Outbound(_) => ("TUNNEL", None, None),
    };
    let host = sanitize_conn_host_lossy(&args.target.host);
    let conn_guard = (!host.is_empty()).then(|| {
        args.rt
            .conn_tracker
            .try_register(ConnOpenSpec {
                network: "tcp".to_string(),
                host,
                port: args.target.port,
                rule_type: rule_type.to_string(),
                rule_payload: args.via.label(),
                group,
                outbound: args.via.label(),
                circle_id,
            })
            .ok()
    });
    let conn_guard = conn_guard.flatten();
    let mut conn_cancel = conn_guard.as_ref().map(LiveConnGuard::cancel_rx);
    let pipe = async {
        let spec = DialTunnelSpec {
            via: &args.via,
            target: &args.target,
            hops: &args.hops,
            allow_loopback: args.allow_loopback,
            allow_loopback_hops: args.allow_loopback_hops,
            enable_keepalive: args.enable_keepalive,
        };
        let Ok(mut upstream) = dial_tunnel_upstream(&args.rt, &spec).await else {
            return;
        };
        let mut counted_client = CountingStream {
            inner: client,
            stats: args.stats,
            conn_guard: conn_guard.as_ref(),
        };
        let _ = copy_bidirectional(&mut counted_client, &mut upstream).await;
    };
    tokio::select! {
        biased;
        _ = wait_shutdown(&mut shutdown_rx) => {}
        _ = wait_opt_shutdown(&mut conn_cancel) => {}
        _ = pipe => {}
    }
}

struct CountingStream<'a> {
    inner: TcpStream,
    stats: Arc<TunnelStats>,
    conn_guard: Option<&'a LiveConnGuard>,
}

impl AsyncRead for CountingStream<'_> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buf.filled().len();
        let poll = Pin::new(&mut self.inner).poll_read(cx, buf);
        if let Poll::Ready(Ok(())) = &poll {
            let delta = buf.filled().len().saturating_sub(before) as u64;
            if delta > 0 {
                self.stats.bytes_tx.fetch_add(delta, Ordering::Relaxed);
                self.stats.touch_activity();
                if let Some(g) = self.conn_guard {
                    g.add_bytes(delta, 0);
                }
            }
        }
        poll
    }
}

impl AsyncWrite for CountingStream<'_> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let poll = Pin::new(&mut self.inner).poll_write(cx, buf);
        if let Poll::Ready(Ok(n)) = &poll
            && *n > 0
        {
            let delta = *n as u64;
            self.stats.bytes_rx.fetch_add(delta, Ordering::Relaxed);
            self.stats.touch_activity();
            if let Some(g) = self.conn_guard {
                g.add_bytes(0, delta);
            }
        }
        poll
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_conn_guard_enforces_exact_cap_without_burst_overshoot() {
        let stats = Arc::new(TunnelStats::default());
        let mut guards = Vec::new();
        for _ in 0..4 {
            guards.push(ActiveConnGuard::try_enter(Arc::clone(&stats), 4).unwrap());
        }
        assert_eq!(stats.active_conns.load(Ordering::Acquire), 4);
        assert!(ActiveConnGuard::try_enter(Arc::clone(&stats), 4).is_none());
        assert_eq!(stats.active_conns.load(Ordering::Acquire), 4);
        guards.pop();
        assert_eq!(stats.active_conns.load(Ordering::Acquire), 3);
        let extra = ActiveConnGuard::try_enter(Arc::clone(&stats), 4);
        assert!(extra.is_some());
        drop(extra);
        guards.clear();
        assert_eq!(stats.active_conns.load(Ordering::Acquire), 0);
    }
}
