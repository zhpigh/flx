use std::collections::VecDeque;
use std::io;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;

/// Maximum number of tracked active/recent connections retained in the bounded ring buffer.
pub const MAX_TRACKED_CONNECTIONS: usize = 64;

/// Real-time aggregate throughput & connection telemetry returned by `traffic.stats`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrafficStats {
    pub up_bps: u64,
    pub down_bps: u64,
    pub total_up_bytes: u64,
    pub total_down_bytes: u64,
    pub active_connections: u64,
}

/// Snapshot of a single active or recently closed connection returned by `connections.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrafficConnectionRecord {
    pub id: String,
    pub target: String,
    pub protocol: String,
    pub outbound: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub outbound_protocol: String,
    pub rule_match: String,
    pub up_bytes: u64,
    pub down_bytes: u64,
    pub active: bool,
    pub started_at_ms: u64,
}

#[derive(Debug)]
struct LiveTrafficEntry {
    id: String,
    target: String,
    protocol: String,
    outbound: String,
    outbound_protocol: String,
    rule_match: String,
    up_bytes: Arc<AtomicU64>,
    down_bytes: Arc<AtomicU64>,
    active: Arc<AtomicBool>,
    started_at_ms: u64,
}

#[derive(Debug)]
struct RateWindow {
    last_sample: Instant,
    last_up: u64,
    last_down: u64,
    up_bps: u64,
    down_bps: u64,
}

impl Default for RateWindow {
    fn default() -> Self {
        Self {
            last_sample: Instant::now(),
            last_up: 0,
            last_down: 0,
            up_bps: 0,
            down_bps: 0,
        }
    }
}

#[derive(Debug)]
struct TrafficTrackerInner {
    total_up: Arc<AtomicU64>,
    total_down: Arc<AtomicU64>,
    active_conns: Arc<AtomicU64>,
    next_id: AtomicU64,
    rate: Mutex<RateWindow>,
    recent: Mutex<VecDeque<LiveTrafficEntry>>,
}

/// Zero-lock hot-path traffic & bounded recent-connection tracker for `MixedInbound`.
#[derive(Debug, Clone)]
pub struct TrafficTracker {
    inner: Arc<TrafficTrackerInner>,
}

impl Default for TrafficTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl TrafficTracker {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(TrafficTrackerInner {
                total_up: Arc::new(AtomicU64::new(0)),
                total_down: Arc::new(AtomicU64::new(0)),
                active_conns: Arc::new(AtomicU64::new(0)),
                next_id: AtomicU64::new(0),
                rate: Mutex::new(RateWindow::default()),
                recent: Mutex::new(VecDeque::with_capacity(MAX_TRACKED_CONNECTIONS)),
            }),
        }
    }

    /// Begin tracking a new proxied connection and return a RAII handle updating live byte counters.
    pub fn begin_connection(
        &self,
        target: impl Into<String>,
        protocol: impl Into<String>,
        outbound: impl Into<String>,
        rule_match: impl Into<String>,
    ) -> TrafficConnHandle {
        self.begin_connection_with_protocol(target, protocol, outbound, "", rule_match)
    }

    /// Begin tracking a new proxied connection, recording both inbound & outbound protocols.
    pub fn begin_connection_with_protocol(
        &self,
        target: impl Into<String>,
        protocol: impl Into<String>,
        outbound: impl Into<String>,
        outbound_protocol: impl Into<String>,
        rule_match: impl Into<String>,
    ) -> TrafficConnHandle {
        let seq = self.inner.next_id.fetch_add(1, Ordering::Relaxed) + 1;
        let id = format!("tconn_{seq}");
        let up_bytes = Arc::new(AtomicU64::new(0));
        let down_bytes = Arc::new(AtomicU64::new(0));
        let active = Arc::new(AtomicBool::new(true));
        self.inner.active_conns.fetch_add(1, Ordering::Relaxed);

        if let Ok(mut ring) = self.inner.recent.lock() {
            if ring.len() >= MAX_TRACKED_CONNECTIONS {
                if let Some(pos) = ring.iter().position(|e| !e.active.load(Ordering::Relaxed)) {
                    ring.remove(pos);
                } else {
                    ring.pop_front();
                }
            }
            ring.push_back(LiveTrafficEntry {
                id,
                target: target.into(),
                protocol: protocol.into(),
                outbound: outbound.into(),
                outbound_protocol: outbound_protocol.into(),
                rule_match: rule_match.into(),
                up_bytes: Arc::clone(&up_bytes),
                down_bytes: Arc::clone(&down_bytes),
                active: Arc::clone(&active),
                started_at_ms: unix_now_ms(),
            });
        }

        TrafficConnHandle {
            conn_up: up_bytes,
            conn_down: down_bytes,
            total_up: Arc::clone(&self.inner.total_up),
            total_down: Arc::clone(&self.inner.total_down),
            active,
            active_conns: Arc::clone(&self.inner.active_conns),
        }
    }

    /// Compute current real-time upload/download rates and cumulative totals.
    pub fn stats(&self) -> TrafficStats {
        let total_up_bytes = self.inner.total_up.load(Ordering::Relaxed);
        let total_down_bytes = self.inner.total_down.load(Ordering::Relaxed);
        let active_connections = self.inner.active_conns.load(Ordering::Relaxed);

        let (up_bps, down_bps) = if let Ok(mut w) = self.inner.rate.lock() {
            let elapsed_ms = w.last_sample.elapsed().as_millis() as u64;
            let delta_up = total_up_bytes.saturating_sub(w.last_up);
            let delta_down = total_down_bytes.saturating_sub(w.last_down);
            if elapsed_ms >= 100 {
                w.up_bps = delta_up.saturating_mul(1000) / elapsed_ms;
                w.down_bps = delta_down.saturating_mul(1000) / elapsed_ms;
                w.last_up = total_up_bytes;
                w.last_down = total_down_bytes;
                w.last_sample = Instant::now();
                (w.up_bps, w.down_bps)
            } else if delta_up > 0 || delta_down > 0 {
                let denom = elapsed_ms.max(1);
                (
                    delta_up.saturating_mul(1000) / denom,
                    delta_down.saturating_mul(1000) / denom,
                )
            } else {
                (w.up_bps, w.down_bps)
            }
        } else {
            (0, 0)
        };

        TrafficStats {
            up_bps,
            down_bps,
            total_up_bytes,
            total_down_bytes,
            active_connections,
        }
    }

    /// Return up to `MAX_TRACKED_CONNECTIONS` (64) active and recent connections (newest first).
    pub fn list_connections(&self) -> Vec<TrafficConnectionRecord> {
        self.inner
            .recent
            .lock()
            .map(|ring| {
                ring.iter()
                    .rev()
                    .map(|e| TrafficConnectionRecord {
                        id: e.id.clone(),
                        target: e.target.clone(),
                        protocol: e.protocol.clone(),
                        outbound: e.outbound.clone(),
                        outbound_protocol: e.outbound_protocol.clone(),
                        rule_match: e.rule_match.clone(),
                        up_bytes: e.up_bytes.load(Ordering::Relaxed),
                        down_bytes: e.down_bytes.load(Ordering::Relaxed),
                        active: e.active.load(Ordering::Relaxed),
                        started_at_ms: e.started_at_ms,
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// RAII handle for a tracked connection that records lock-free byte deltas and marks inactive on drop.
#[derive(Debug)]
pub struct TrafficConnHandle {
    conn_up: Arc<AtomicU64>,
    conn_down: Arc<AtomicU64>,
    total_up: Arc<AtomicU64>,
    total_down: Arc<AtomicU64>,
    active: Arc<AtomicBool>,
    active_conns: Arc<AtomicU64>,
}

impl TrafficConnHandle {
    pub fn add_up(&self, bytes: u64) {
        if bytes > 0 {
            self.conn_up.fetch_add(bytes, Ordering::Relaxed);
            self.total_up.fetch_add(bytes, Ordering::Relaxed);
        }
    }

    pub fn add_down(&self, bytes: u64) {
        if bytes > 0 {
            self.conn_down.fetch_add(bytes, Ordering::Relaxed);
            self.total_down.fetch_add(bytes, Ordering::Relaxed);
        }
    }

    pub fn wrap_client<'a>(&self, stream: &'a mut TcpStream) -> CountingTcpStream<'a> {
        CountingTcpStream {
            inner: stream,
            conn_up: Arc::clone(&self.conn_up),
            conn_down: Arc::clone(&self.conn_down),
            total_up: Arc::clone(&self.total_up),
            total_down: Arc::clone(&self.total_down),
        }
    }
}

impl Drop for TrafficConnHandle {
    fn drop(&mut self) {
        if self.active.swap(false, Ordering::Relaxed) {
            self.active_conns.fetch_sub(1, Ordering::Relaxed);
        }
    }
}

/// Lock-free byte-counting wrapper around a client `TcpStream` (read = upload, write = download).
#[derive(Debug)]
pub struct CountingTcpStream<'a> {
    inner: &'a mut TcpStream,
    conn_up: Arc<AtomicU64>,
    conn_down: Arc<AtomicU64>,
    total_up: Arc<AtomicU64>,
    total_down: Arc<AtomicU64>,
}

impl AsyncRead for CountingTcpStream<'_> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buf.filled().len();
        let res = Pin::new(&mut *self.inner).poll_read(cx, buf);
        if let Poll::Ready(Ok(())) = &res {
            let delta = (buf.filled().len().saturating_sub(before)) as u64;
            if delta > 0 {
                self.conn_up.fetch_add(delta, Ordering::Relaxed);
                self.total_up.fetch_add(delta, Ordering::Relaxed);
            }
        }
        res
    }
}

impl AsyncWrite for CountingTcpStream<'_> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let res = Pin::new(&mut *self.inner).poll_write(cx, buf);
        if let Poll::Ready(Ok(n)) = &res
            && *n > 0
        {
            let delta = *n as u64;
            self.conn_down.fetch_add(delta, Ordering::Relaxed);
            self.total_down.fetch_add(delta, Ordering::Relaxed);
        }
        res
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut *self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut *self.inner).poll_shutdown(cx)
    }
}

fn unix_now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
