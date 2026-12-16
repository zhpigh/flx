//! Symmetric NAT Birthday-Paradox UDP port prediction & multi-socket spray hole punching.

use std::collections::BTreeSet;
use std::io::{Error, ErrorKind};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::net::UdpSocket;
use tokio::sync::{mpsc, watch};
use tokio::time::timeout;

use crate::nat::DiscoFrame;
use crate::nat_traversal::NatStridePattern;

/// Configuration for Symmetric NAT Birthday-Paradox UDP hole punching.
#[derive(Debug, Clone)]
pub struct BirthdayPunchConfig {
    pub peer_ip: IpAddr,
    pub observed_base_port: u16,
    pub stride: NatStridePattern,
    pub probe_count: usize,
    pub local_spray_sockets: usize,
    pub rounds: usize,
    pub round_interval: Duration,
    pub port_range: (u16, u16),
}

/// Verified outcome of a Birthday-Paradox UDP hole punch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BirthdayPunchOutcome {
    pub local_addr: SocketAddr,
    pub remote_addr: SocketAddr,
    pub rtt_ms: u32,
    pub probes_sent: usize,
    pub matched_via_spray: bool,
}

/// Deterministically generate candidate target ports using observed stride prediction
/// followed by birthday-paradox spread across `port_range`.
pub fn generate_birthday_candidate_ports(
    base_port: u16,
    stride: NatStridePattern,
    count: usize,
    port_range: (u16, u16),
    seed: u64,
) -> Vec<u16> {
    let low = port_range.0.max(1);
    let high = port_range.1.max(low);
    let span = u32::from(high - low) + 1;
    let target_count = count.clamp(1, span as usize).min(512);
    let mut out = Vec::with_capacity(target_count);
    let mut seen = BTreeSet::new();
    let push_port = |p: u16, out: &mut Vec<u16>, seen: &mut BTreeSet<u16>| {
        if p >= low && p <= high && seen.insert(p) {
            out.push(p);
        }
    };

    if base_port >= low && base_port <= high {
        push_port(base_port, &mut out, &mut seen);
    }
    if let NatStridePattern::Sequential { delta } = stride {
        let mut cur = i32::from(base_port);
        for _ in 0..target_count {
            cur += delta;
            if cur >= i32::from(low) && cur <= i32::from(high) {
                push_port(cur as u16, &mut out, &mut seen);
            } else {
                break;
            }
        }
    }
    let mut state = seed ^ (u64::from(base_port) << 16) ^ 0x9E37_79B9_7F4A_7C15;
    let mut guard = 0usize;
    while out.len() < target_count && guard < target_count * 16 + 64 {
        guard += 1;
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        let p = low + ((z % u64::from(span)) as u16);
        push_port(p, &mut out, &mut seen);
    }
    out
}

/// Execute Symmetric NAT Birthday-Paradox UDP hole punching using `primary_sock` plus
/// optional auxiliary local spray sockets. Cleans up all background tasks before returning.
pub async fn birthday_paradox_udp_punch(
    primary_sock: Arc<UdpSocket>,
    cfg: &BirthdayPunchConfig,
    sender_tag: [u8; 8],
) -> Result<BirthdayPunchOutcome, Error> {
    let mut nonce = [0u8; 8];
    getrandom::fill(&mut nonce).map_err(|_| Error::other("csprng failure"))?;
    let seed = u64::from_be_bytes(nonce);
    let candidate_ports = generate_birthday_candidate_ports(
        cfg.observed_base_port,
        cfg.stride,
        cfg.probe_count,
        cfg.port_range,
        seed,
    );
    let bind_addr = if cfg.peer_ip.is_ipv6() {
        "[::]:0"
    } else {
        "0.0.0.0:0"
    };
    let spray_total = cfg.local_spray_sockets.clamp(1, 32);
    let mut sockets = Vec::with_capacity(spray_total);
    sockets.push(primary_sock);
    for _ in 1..spray_total {
        if let Ok(s) = UdpSocket::bind(bind_addr).await {
            sockets.push(Arc::new(s));
        }
    }

    let (stop_tx, stop_rx) = watch::channel(false);
    let (evt_tx, mut evt_rx) = mpsc::channel::<(usize, SocketAddr, DiscoFrame)>(128);
    let mut tasks = Vec::with_capacity(sockets.len());
    for (idx, sock) in sockets.iter().enumerate() {
        let s = Arc::clone(sock);
        let tx = evt_tx.clone();
        let mut stop = stop_rx.clone();
        tasks.push(tokio::spawn(async move {
            let mut buf = [0u8; 256];
            loop {
                tokio::select! {
                    biased;
                    _ = stop.changed() => break,
                    res = s.recv_from(&mut buf) => {
                        let Ok((n, src)) = res else { break };
                        if let Ok(frame) = DiscoFrame::decode(&buf[..n]) {
                            let _ = tx.try_send((idx, src, frame));
                        }
                    }
                }
            }
        }));
    }

    let ping_bytes = DiscoFrame::Ping { nonce, sender_tag }.encode();
    let started = Instant::now();
    let mut probes_sent = 0usize;
    let rounds = cfg.rounds.clamp(1, 10);
    let mut outcome: Option<BirthdayPunchOutcome> = None;

    'outer: for _ in 0..rounds {
        for (i, &port) in candidate_ports.iter().enumerate() {
            let sock = &sockets[i % sockets.len()];
            let dst = SocketAddr::new(cfg.peer_ip, port);
            if sock.send_to(&ping_bytes, dst).await.is_ok() {
                probes_sent += 1;
            }
        }
        let round_deadline = Instant::now() + cfg.round_interval;
        while let Some(rem) = round_deadline.checked_duration_since(Instant::now()) {
            match timeout(rem, evt_rx.recv()).await {
                Ok(Some((
                    idx,
                    src,
                    DiscoFrame::Ping {
                        nonce: peer_nonce, ..
                    },
                ))) => {
                    let pong = DiscoFrame::Pong {
                        nonce: peer_nonce,
                        responder_tag: sender_tag,
                    }
                    .encode();
                    let _ = sockets[idx].send_to(&pong, src).await;
                    let _ = sockets[idx].send_to(&ping_bytes, src).await;
                }
                Ok(Some((idx, src, DiscoFrame::Pong { nonce: reply, .. }))) if reply == nonce => {
                    let local_addr = sockets[idx]
                        .local_addr()
                        .unwrap_or_else(|_| SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0));
                    outcome = Some(BirthdayPunchOutcome {
                        local_addr,
                        remote_addr: src,
                        rtt_ms: started.elapsed().as_millis() as u32,
                        probes_sent,
                        matched_via_spray: idx > 0,
                    });
                    break 'outer;
                }
                Ok(Some(_)) => {}
                Ok(None) | Err(_) => break,
            }
        }
    }

    let _ = stop_tx.send(true);
    for t in tasks {
        let _ = t.await;
    }
    outcome.ok_or_else(|| Error::new(ErrorKind::TimedOut, "birthday paradox UDP punch timed out"))
}
