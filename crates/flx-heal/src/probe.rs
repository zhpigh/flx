//! Real wire verification probes for `SelfHealEngine` candidates (UDP/QUIC, TCP/TLS/Fragment,
//! 443 Relay, and corporate HTTP CONNECT proxy chaining).

use std::io::ErrorKind;
use std::time::{Duration, Instant};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpStream, UdpSocket};
use tokio::time::timeout;

use crate::causes::{dial_via_http_connect_proxy, udp_bind_addr_for};
use crate::ladder::{
    CandidateTransport, EscalationCandidate, FailureRootCause, ProbeAttemptRecord,
};

const VERIFY_PROBE_BYTES: usize = 4096;

pub(crate) async fn verify_candidate(
    cand: &EscalationCandidate,
    wait: Duration,
    min_kbps: u32,
) -> ProbeAttemptRecord {
    match &cand.transport {
        CandidateTransport::UdpQuicProbe => verify_udp_candidate(cand, wait, min_kbps).await,
        CandidateTransport::HttpConnectProxy {
            proxy_addr,
            target_host,
            target_port,
        } => {
            let started = Instant::now();
            match dial_via_http_connect_proxy(*proxy_addr, target_host, *target_port, wait).await {
                Ok(stream) => verify_tcp_stream(cand, stream, None, wait, min_kbps, started).await,
                Err(e) => fail_record(
                    cand,
                    FailureRootCause::UpstreamFirewallRequiresProxy,
                    e.to_string(),
                ),
            }
        }
        CandidateTransport::DirectTcp => {
            verify_tcp_connect_and_echo(cand, None, false, wait, min_kbps).await
        }
        CandidateTransport::TcpTlsStream { fragment_bytes } => {
            verify_tcp_connect_and_echo(cand, *fragment_bytes, false, wait, min_kbps).await
        }
        CandidateTransport::Relay443 { is_primary } => {
            verify_tcp_connect_and_echo(cand, None, *is_primary, wait, min_kbps).await
        }
    }
}

async fn verify_udp_candidate(
    cand: &EscalationCandidate,
    wait: Duration,
    min_kbps: u32,
) -> ProbeAttemptRecord {
    let Ok(sock) = UdpSocket::bind(udp_bind_addr_for(cand.addr)).await else {
        return fail_record(cand, FailureRootCause::UdpBlocked, "udp bind failed".into());
    };
    let payload = vec![0x55u8; 1024];
    let started = Instant::now();
    if sock.send_to(&payload, cand.addr).await.is_err() {
        return fail_record(cand, FailureRootCause::UdpBlocked, "udp send failed".into());
    }
    let mut reply = vec![0u8; 1500];
    match timeout(wait, sock.recv_from(&mut reply)).await {
        Ok(Ok((n, _))) if n == payload.len() && reply[..n] == payload[..] => {
            let elapsed = started.elapsed();
            let kbps = calc_kbps(n, elapsed);
            if kbps < min_kbps {
                return ProbeAttemptRecord {
                    candidate: cand.name.clone(),
                    tier: cand.tier,
                    protocol_label: cand.protocol_label.clone(),
                    ok: false,
                    root_cause: FailureRootCause::IspThrottled,
                    rtt_ms: Some(elapsed.as_millis() as u32),
                    throughput_kbps: Some(kbps),
                    verified_bytes: n,
                    detail: format!("UDP throughput {kbps} kbps below floor {min_kbps} kbps"),
                };
            }
            ProbeAttemptRecord {
                candidate: cand.name.clone(),
                tier: cand.tier,
                protocol_label: cand.protocol_label.clone(),
                ok: true,
                root_cause: FailureRootCause::None,
                rtt_ms: Some(elapsed.as_millis() as u32),
                throughput_kbps: Some(kbps),
                verified_bytes: n,
                detail: "UDP/QUIC bidirectional probe verified".to_string(),
            }
        }
        _ => fail_record(
            cand,
            FailureRootCause::UdpBlocked,
            "UDP/QUIC packet dropped or timed out".to_string(),
        ),
    }
}

async fn verify_tcp_connect_and_echo(
    cand: &EscalationCandidate,
    fragment_bytes: Option<usize>,
    is_primary_relay: bool,
    wait: Duration,
    min_kbps: u32,
) -> ProbeAttemptRecord {
    let started = Instant::now();
    match timeout(wait, TcpStream::connect(cand.addr)).await {
        Ok(Ok(stream)) => {
            verify_tcp_stream(cand, stream, fragment_bytes, wait, min_kbps, started).await
        }
        Ok(Err(e)) => {
            let cause = if is_primary_relay {
                FailureRootCause::PrimaryRelayDown
            } else {
                FailureRootCause::DpiFirstPacketRst
            };
            fail_record(cand, cause, e.to_string())
        }
        Err(_) => {
            let cause = if is_primary_relay {
                FailureRootCause::PrimaryRelayDown
            } else {
                FailureRootCause::DpiFirstPacketRst
            };
            fail_record(cand, cause, "TCP connect timed out".to_string())
        }
    }
}

async fn verify_tcp_stream(
    cand: &EscalationCandidate,
    mut stream: TcpStream,
    fragment_bytes: Option<usize>,
    wait: Duration,
    min_kbps: u32,
    started: Instant,
) -> ProbeAttemptRecord {
    let probe: Vec<u8> = (0..VERIFY_PROBE_BYTES).map(|i| (i & 0xFF) as u8).collect();
    let write_res = if let Some(frag) = fragment_bytes.filter(|&f| f > 0 && f < probe.len()) {
        // TLS ClientHello Fragment style split write to evade stateless DPI first-packet RST
        let r1 = timeout(wait, stream.write_all(&probe[..frag])).await;
        if let Ok(Ok(())) = r1 {
            tokio::time::sleep(Duration::from_millis(5)).await;
            timeout(wait, stream.write_all(&probe[frag..])).await
        } else {
            r1
        }
    } else {
        timeout(wait, stream.write_all(&probe)).await
    };

    if let Err(_) | Ok(Err(_)) = write_res {
        return fail_record(
            cand,
            FailureRootCause::DpiFirstPacketRst,
            "DPI first-packet write reset or timeout".to_string(),
        );
    }

    let mut echoed = vec![0u8; probe.len()];
    match timeout(wait, stream.read_exact(&mut echoed)).await {
        Ok(Ok(_)) if echoed == probe => {
            let elapsed = started.elapsed();
            let kbps = calc_kbps(probe.len(), elapsed);
            if kbps < min_kbps {
                return ProbeAttemptRecord {
                    candidate: cand.name.clone(),
                    tier: cand.tier,
                    protocol_label: cand.protocol_label.clone(),
                    ok: false,
                    root_cause: FailureRootCause::IspThrottled,
                    rtt_ms: Some(elapsed.as_millis() as u32),
                    throughput_kbps: Some(kbps),
                    verified_bytes: probe.len(),
                    detail: format!("throughput {kbps} kbps below threshold {min_kbps} kbps"),
                };
            }
            ProbeAttemptRecord {
                candidate: cand.name.clone(),
                tier: cand.tier,
                protocol_label: cand.protocol_label.clone(),
                ok: true,
                root_cause: FailureRootCause::None,
                rtt_ms: Some(elapsed.as_millis() as u32),
                throughput_kbps: Some(kbps),
                verified_bytes: probe.len(),
                detail: "bidirectional payload echo verified".to_string(),
            }
        }
        Ok(Err(e))
            if matches!(
                e.kind(),
                ErrorKind::ConnectionReset | ErrorKind::UnexpectedEof
            ) =>
        {
            fail_record(
                cand,
                FailureRootCause::DpiFirstPacketRst,
                format!("DPI first-packet RST/EOF: {e}"),
            )
        }
        _ => fail_record(
            cand,
            FailureRootCause::DpiFirstPacketRst,
            "echo verification failed or timed out".to_string(),
        ),
    }
}

fn calc_kbps(bytes: usize, elapsed: Duration) -> u32 {
    let secs = elapsed.as_secs_f64().max(0.000_1);
    let bits_per_sec = (bytes as f64 * 8.0) / secs;
    (bits_per_sec / 1000.0).min(u32::MAX as f64) as u32
}

fn fail_record(
    cand: &EscalationCandidate,
    cause: FailureRootCause,
    detail: String,
) -> ProbeAttemptRecord {
    ProbeAttemptRecord {
        candidate: cand.name.clone(),
        tier: cand.tier,
        protocol_label: cand.protocol_label.clone(),
        ok: false,
        root_cause: cause,
        rtt_ms: None,
        throughput_kbps: None,
        verified_bytes: 0,
        detail,
    }
}
