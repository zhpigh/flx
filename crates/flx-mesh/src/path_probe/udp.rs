//! Real async UDP loopback/LAN probe responder & prober (`tokio::net::UdpSocket`,
//! `127.0.0.1:0`) with CSPRNG 16-byte nonce verification and `ReplayWindow` anti-replay.

use std::collections::BTreeMap;
use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde::Serialize;
use tokio::net::UdpSocket;
use tokio::task::JoinHandle;
use tokio::time::timeout;

use crate::replay::ReplayWindow;

use super::wire::{PathProbeError, UDP_PROBE_PACKET_LEN, UdpProbeKind, UdpProbePacket};

const MAX_RESPONDER_PEERS: usize = 256;

/// One completed UDP round-trip probe sample.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct UdpProbeSample {
    pub seq: u64,
    pub rtt_us: u64,
    pub jitter_us: u64,
}

/// Aggregated pure-integer telemetry for a batch of real UDP probes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct UdpProbeStats {
    pub sent: u64,
    pub received: u64,
    pub lost: u64,
    pub loss_rate_bps: u16,
    pub min_rtt_us: u64,
    pub p50_rtt_us: u64,
    pub p99_rtt_us: u64,
    pub max_rtt_us: u64,
    pub p50_rtt_ms: u32,
    pub p99_rtt_ms: u32,
    pub avg_jitter_us: u64,
    pub spoofed_or_replayed_rejected: u64,
}

/// Real async UDP probe echo responder bound to `127.0.0.1:0` with bounded per-peer anti-replay.
#[derive(Debug)]
pub struct UdpProbeResponder {
    pub listen_addr: SocketAddr,
    pongs_sent: Arc<AtomicU64>,
    replays_dropped: Arc<AtomicU64>,
    task: JoinHandle<()>,
}

impl UdpProbeResponder {
    pub async fn start_loopback() -> io::Result<Self> {
        Self::start_on("127.0.0.1:0").await
    }

    pub async fn start_on(bind_addr: &str) -> io::Result<Self> {
        let sock = UdpSocket::bind(bind_addr).await?;
        let listen_addr = sock.local_addr()?;
        let pongs_sent = Arc::new(AtomicU64::new(0));
        let replays_dropped = Arc::new(AtomicU64::new(0));
        let pongs_ctr = Arc::clone(&pongs_sent);
        let replays_ctr = Arc::clone(&replays_dropped);

        let task = flx_core::spawn_boxed(async move {
            let mut buf = [0u8; 256];
            let mut peers: BTreeMap<SocketAddr, (ReplayWindow, u64)> = BTreeMap::new();
            let mut tick: u64 = 0;

            while let Ok((n, src)) = sock.recv_from(&mut buf).await {
                let Ok(pkt) = UdpProbePacket::decode(&buf[..n]) else {
                    continue;
                };
                if pkt.kind != UdpProbeKind::Ping {
                    continue;
                }
                tick = tick.saturating_add(1);
                if !peers.contains_key(&src)
                    && peers.len() >= MAX_RESPONDER_PEERS
                    && let Some(oldest) = peers
                        .iter()
                        .min_by_key(|(_, (_, t))| *t)
                        .map(|(&addr, _)| addr)
                {
                    peers.remove(&oldest);
                }
                let entry = peers
                    .entry(src)
                    .or_insert_with(|| (ReplayWindow::new(), tick));
                entry.1 = tick;
                if entry.0.check_and_accept(pkt.seq).is_err() {
                    replays_ctr.fetch_add(1, Ordering::Relaxed);
                    continue;
                }
                let pong = pkt.pong_for().encode();
                if sock.send_to(&pong, src).await.is_ok() {
                    pongs_ctr.fetch_add(1, Ordering::Relaxed);
                }
            }
        });

        Ok(Self {
            listen_addr,
            pongs_sent,
            replays_dropped,
            task,
        })
    }

    pub fn pongs_sent(&self) -> u64 {
        self.pongs_sent.load(Ordering::Relaxed)
    }

    pub fn replays_dropped(&self) -> u64 {
        self.replays_dropped.load(Ordering::Relaxed)
    }
}

impl Drop for UdpProbeResponder {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Real async UDP prober measuring genuine round-trip latency and inter-packet jitter.
#[derive(Debug)]
pub struct UdpPathProber {
    sock: UdpSocket,
    origin: Instant,
    next_seq: u64,
    replay_window: ReplayWindow,
    last_rtt_us: Option<u64>,
    spoofed_or_replayed_rejected: u64,
}

impl UdpPathProber {
    pub async fn bind_loopback() -> io::Result<Self> {
        let sock = UdpSocket::bind("127.0.0.1:0").await?;
        Ok(Self::from_socket(sock))
    }

    pub fn from_socket(sock: UdpSocket) -> Self {
        Self {
            sock,
            origin: Instant::now(),
            next_seq: 1,
            replay_window: ReplayWindow::new(),
            last_rtt_us: None,
            spoofed_or_replayed_rejected: 0,
        }
    }

    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.sock.local_addr()
    }

    pub fn spoofed_or_replayed_rejected(&self) -> u64 {
        self.spoofed_or_replayed_rejected
    }

    /// Execute one real UDP ping/pong probe, rejecting forged nonces, wrong senders, and replays.
    pub async fn probe_once(
        &mut self,
        target: SocketAddr,
        wait: Duration,
    ) -> Result<UdpProbeSample, PathProbeError> {
        let (pkt, started) = self.build_next_ping()?;
        let wire = pkt.encode();
        self.sock
            .send_to(&wire, target)
            .await
            .map_err(|e| PathProbeError::Io(e.to_string()))?;

        let deadline = started + wait;
        let mut buf = [0u8; 256];
        loop {
            let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
                return Err(PathProbeError::Timeout);
            };
            let recv = timeout(remaining, self.sock.recv_from(&mut buf))
                .await
                .map_err(|_| PathProbeError::Timeout)?
                .map_err(|e| PathProbeError::Io(e.to_string()))?;
            let (n, src) = recv;
            if src != target || n != UDP_PROBE_PACKET_LEN {
                self.spoofed_or_replayed_rejected += 1;
                continue;
            }
            let Ok(reply) = UdpProbePacket::decode(&buf[..n]) else {
                self.spoofed_or_replayed_rejected += 1;
                continue;
            };
            if reply.kind != UdpProbeKind::Pong
                || reply.seq != pkt.seq
                || reply.nonce != pkt.nonce
                || reply.sent_at_us != pkt.sent_at_us
            {
                self.spoofed_or_replayed_rejected += 1;
                continue;
            }
            if self.replay_window.check_and_accept(reply.seq).is_err() {
                self.spoofed_or_replayed_rejected += 1;
                continue;
            }
            let rtt_us = started.elapsed().as_micros().min(u64::MAX as u128) as u64;
            let jitter_us = self.last_rtt_us.map_or(0, |prev| rtt_us.abs_diff(prev));
            self.last_rtt_us = Some(rtt_us);
            return Ok(UdpProbeSample {
                seq: reply.seq,
                rtt_us,
                jitter_us,
            });
        }
    }

    /// Run `count` sequential real UDP round-trip probes and aggregate latency/loss stats.
    pub async fn probe_batch(
        &mut self,
        target: SocketAddr,
        count: usize,
        per_probe_timeout: Duration,
    ) -> UdpProbeStats {
        let mut rtts = Vec::with_capacity(count);
        let mut jitters = Vec::with_capacity(count);
        let rejected_before = self.spoofed_or_replayed_rejected;

        for _ in 0..count {
            if let Ok(sample) = self.probe_once(target, per_probe_timeout).await {
                rtts.push(sample.rtt_us);
                jitters.push(sample.jitter_us);
            }
        }
        summarize_probe_stats(
            count as u64,
            &mut rtts,
            &jitters,
            self.spoofed_or_replayed_rejected - rejected_before,
        )
    }

    /// Run `count` pipelined real UDP probes with up to `max_inflight` concurrent probes in flight.
    pub async fn probe_concurrent(
        &mut self,
        target: SocketAddr,
        count: usize,
        max_inflight: usize,
        per_probe_timeout: Duration,
    ) -> Result<UdpProbeStats, PathProbeError> {
        let inflight_cap = max_inflight.clamp(1, 32);
        let mut rtts = Vec::with_capacity(count);
        let mut jitters = Vec::with_capacity(count);
        let rejected_before = self.spoofed_or_replayed_rejected;
        let mut remaining = count;
        let mut buf = [0u8; 256];

        while remaining > 0 {
            let batch = remaining.min(inflight_cap);
            remaining -= batch;
            let mut pending: BTreeMap<u64, ([u8; 16], u64, Instant)> = BTreeMap::new();
            for _ in 0..batch {
                let (pkt, started) = self.build_next_ping()?;
                let wire = pkt.encode();
                self.sock
                    .send_to(&wire, target)
                    .await
                    .map_err(|e| PathProbeError::Io(e.to_string()))?;
                pending.insert(pkt.seq, (pkt.nonce, pkt.sent_at_us, started));
            }
            let deadline = Instant::now() + per_probe_timeout;
            while !pending.is_empty() {
                let Some(left) = deadline.checked_duration_since(Instant::now()) else {
                    break;
                };
                match timeout(left, self.sock.recv_from(&mut buf)).await {
                    Ok(Ok((n, src))) => {
                        if src != target || n != UDP_PROBE_PACKET_LEN {
                            self.spoofed_or_replayed_rejected += 1;
                            continue;
                        }
                        let Ok(reply) = UdpProbePacket::decode(&buf[..n]) else {
                            self.spoofed_or_replayed_rejected += 1;
                            continue;
                        };
                        let matches = reply.kind == UdpProbeKind::Pong
                            && pending.get(&reply.seq).is_some_and(|&(n, ts, _)| {
                                n == reply.nonce && ts == reply.sent_at_us
                            });
                        if !matches || self.replay_window.check_and_accept(reply.seq).is_err() {
                            self.spoofed_or_replayed_rejected += 1;
                            continue;
                        }
                        if let Some((_, _, started)) = pending.remove(&reply.seq) {
                            let rtt_us = started.elapsed().as_micros().min(u64::MAX as u128) as u64;
                            let jitter_us = self.last_rtt_us.map_or(0, |p| rtt_us.abs_diff(p));
                            self.last_rtt_us = Some(rtt_us);
                            rtts.push(rtt_us);
                            jitters.push(jitter_us);
                        }
                    }
                    Ok(Err(e)) => return Err(PathProbeError::Io(e.to_string())),
                    Err(_) => break,
                }
            }
        }
        Ok(summarize_probe_stats(
            count as u64,
            &mut rtts,
            &jitters,
            self.spoofed_or_replayed_rejected - rejected_before,
        ))
    }

    fn build_next_ping(&mut self) -> Result<(UdpProbePacket, Instant), PathProbeError> {
        let mut nonce = [0u8; 16];
        getrandom::fill(&mut nonce).map_err(|_| PathProbeError::RngFailure)?;
        let seq = self.next_seq;
        self.next_seq = self.next_seq.saturating_add(1).max(1);
        let started = Instant::now();
        let sent_at_us = self.origin.elapsed().as_micros().min(u64::MAX as u128) as u64;
        Ok((UdpProbePacket::ping(seq, nonce, sent_at_us), started))
    }
}

pub(crate) fn percentile_u64(sorted: &[u64], pct: usize) -> u64 {
    if sorted.is_empty() {
        return 0;
    }
    let idx = (sorted.len().saturating_mul(pct))
        .div_ceil(100)
        .saturating_sub(1)
        .min(sorted.len() - 1);
    sorted[idx]
}

fn summarize_probe_stats(
    sent: u64,
    rtts: &mut [u64],
    jitters: &[u64],
    spoofed_or_replayed_rejected: u64,
) -> UdpProbeStats {
    rtts.sort_unstable();
    let received = rtts.len() as u64;
    let lost = sent.saturating_sub(received);
    let loss_rate_bps = lost
        .saturating_mul(10_000)
        .checked_div(sent)
        .unwrap_or(0)
        .min(10_000) as u16;
    let min_rtt_us = rtts.first().copied().unwrap_or(0);
    let max_rtt_us = rtts.last().copied().unwrap_or(0);
    let p50_rtt_us = percentile_u64(rtts, 50);
    let p99_rtt_us = percentile_u64(rtts, 99);
    let avg_jitter_us = if jitters.is_empty() {
        0
    } else {
        let sum: u128 = jitters.iter().map(|&j| j as u128).sum();
        (sum / jitters.len() as u128).min(u64::MAX as u128) as u64
    };
    UdpProbeStats {
        sent,
        received,
        lost,
        loss_rate_bps,
        min_rtt_us,
        p50_rtt_us,
        p99_rtt_us,
        max_rtt_us,
        p50_rtt_ms: (p50_rtt_us / 1_000).min(u32::MAX as u64) as u32,
        p99_rtt_ms: (p99_rtt_us / 1_000).min(u32::MAX as u64) as u32,
        avg_jitter_us,
        spoofed_or_replayed_rejected,
    }
}
