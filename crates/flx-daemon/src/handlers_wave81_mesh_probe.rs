//! Real async UDP prober & `RelayDirectUpgradeSession` executor with strict SSRF validation
//! for Wave 81A `mesh.path_probe` (zero locks held across network I/O).

use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant};

use flx_core::GuardrailError;
use flx_mesh::{
    DirectUpgradeConfig, PathProbeObservation, PathSwitchConfig, PathSwitchDecision,
    PathSwitchEngine, PathTier, RelayDirectUpgradeSession, UdpPathProber,
};
use flx_proto::BootstrapResolver;
use tokio::net::UdpSocket;

use crate::handlers_wave81_mesh_path_state::measured_rtt_ms;
use crate::http_fetch::resolve_subscription_ips_with_resolver;
use crate::runtime::DaemonRuntime;
use crate::tunnel::TunnelVia;
use crate::tunnel::guard::{parse_target_host_port, validate_tunnel_target};

/// Measured outcome of one real async UDP probe + hysteresis upgrade evaluation.
pub(crate) struct ProbeOutcome {
    pub active_tier: PathTier,
    pub p50_rtt_us: u64,
    pub p99_rtt_us: u64,
    pub p50_rtt_ms: Option<u32>,
    pub p99_rtt_ms: Option<u32>,
    pub probes_sent: u64,
    pub probes_succeeded: u64,
    pub probes_failed: u64,
    pub loss_rate_bps: u16,
    pub promotions: u64,
    pub fallbacks: u64,
    pub control_delivered: u64,
    pub zero_control_loss: bool,
}

/// Parse and enforce full SSRF validation on a `host:port` UDP probe endpoint.
/// Loopback (`127.0.0.1`/`::1`) is strictly refused unless `rt.allow_loopback_sub_fetch()` is set.
pub(crate) async fn resolve_and_validate_udp_target(
    rt: &DaemonRuntime,
    field: &'static str,
    raw: &str,
) -> Result<SocketAddr, GuardrailError> {
    let (host, port) = parse_target_host_port(raw).map_err(|e| {
        GuardrailError::invalid_argument(field, e.diagnostic.as_deref().unwrap_or("invalid addr"))
    })?;
    let allow_loopback = rt.allow_loopback_sub_fetch();
    let validated =
        validate_tunnel_target(rt, &host, port, &TunnelVia::Direct, allow_loopback).await?;
    let ip: IpAddr = match validated.dial_ip {
        Some(ip) => ip,
        None => {
            let resolver = BootstrapResolver::global();
            let ips = resolve_subscription_ips_with_resolver(
                &validated.host,
                validated.port,
                allow_loopback,
                &resolver,
            )
            .await?;
            *ips.first().ok_or_else(|| {
                GuardrailError::sub_ssrf_blocked(
                    &validated.host,
                    "no allowed public IP resolved for mesh.path_probe target",
                )
            })?
        }
    };
    Ok(SocketAddr::new(ip, validated.port))
}

/// Execute real async UDP probes & Relay->Direct auto-upgrade evaluation:
/// - Loopback IPv4 test mode uses `flx_mesh::RelayDirectUpgradeSession` end-to-end (Relay first
///   connect + real async UDP `FLXP` hole-punching + `FLXC` reliable control frames).
/// - Public WAN targets (and IPv6) use `flx_mesh::UdpPathProber` + `PathSwitchEngine`.
pub(crate) async fn execute_udp_upgrade_probe(
    session_id: [u8; 16],
    direct_sa: SocketAddr,
    relay_sa: Option<SocketAddr>,
    rounds: usize,
    previous_tier: PathTier,
) -> Result<ProbeOutcome, GuardrailError> {
    let promote_streak = (rounds as u32).clamp(1, 3);
    if direct_sa.is_ipv4() && direct_sa.ip().is_loopback() {
        return run_loopback_upgrade_session(
            session_id,
            direct_sa,
            relay_sa,
            rounds,
            promote_streak,
        )
        .await;
    }

    let bind_addr = match direct_sa {
        SocketAddr::V4(_) => "0.0.0.0:0",
        SocketAddr::V6(v6) if v6.ip().is_loopback() => "[::1]:0",
        SocketAddr::V6(_) => "[::]:0",
    };
    let sock = UdpSocket::bind(bind_addr)
        .await
        .map_err(|e| GuardrailError::conflict(&format!("udp probe bind failed: {e}")))?;
    let mut prober = UdpPathProber::from_socket(sock);
    let batch = prober
        .probe_batch(direct_sa, rounds, Duration::from_millis(120))
        .await;

    let mut engine = PathSwitchEngine::new(
        session_id,
        previous_tier,
        PathSwitchConfig {
            lan_promote_streak: promote_streak,
            min_dwell_samples: promote_streak.min(2),
            ..PathSwitchConfig::default()
        },
    );
    let mut promotions = 0u64;
    let mut fallbacks = 0u64;
    for idx in 0..rounds {
        let obs = if (idx as u64) < batch.received {
            PathProbeObservation::success(
                PathTier::LanDirect,
                batch.p50_rtt_us,
                batch.loss_rate_bps,
            )
        } else {
            PathProbeObservation::timeout(PathTier::LanDirect)
        };
        if let PathSwitchDecision::Switched { from, to, .. } = engine.observe(obs) {
            if from == PathTier::RelayFallback && to != PathTier::RelayFallback {
                promotions += 1;
            } else if to == PathTier::RelayFallback && from != PathTier::RelayFallback {
                fallbacks += 1;
            }
        }
    }
    Ok(ProbeOutcome {
        active_tier: engine.active_path(),
        p50_rtt_us: batch.p50_rtt_us,
        p99_rtt_us: batch.p99_rtt_us,
        p50_rtt_ms: measured_rtt_ms(batch.p50_rtt_us, batch.received),
        p99_rtt_ms: measured_rtt_ms(batch.p99_rtt_us, batch.received),
        probes_sent: batch.sent,
        probes_succeeded: batch.received,
        probes_failed: batch.lost,
        loss_rate_bps: batch.loss_rate_bps,
        promotions,
        fallbacks,
        control_delivered: 0,
        zero_control_loss: true,
    })
}

async fn run_loopback_upgrade_session(
    session_id: [u8; 16],
    direct_sa: SocketAddr,
    relay_sa: Option<SocketAddr>,
    rounds: usize,
    promote_streak: u32,
) -> Result<ProbeOutcome, GuardrailError> {
    let eff_relay = relay_sa.unwrap_or(direct_sa);
    let cfg = DirectUpgradeConfig {
        switch: PathSwitchConfig {
            lan_promote_streak: promote_streak,
            min_dwell_samples: promote_streak.min(2),
            ..PathSwitchConfig::default()
        },
        direct_tier: PathTier::LanDirect,
        probe_interval: Duration::from_millis(10),
        probe_timeout: Duration::from_millis(25),
        control_retransmit_interval: Duration::from_millis(15),
        max_send_wait: Duration::from_millis(80),
    };
    let session = RelayDirectUpgradeSession::start_loopback(session_id, eff_relay, direct_sa, cfg)
        .await
        .map_err(|e| GuardrailError::conflict(&format!("upgrade session failed: {e}")))?;

    let ctrl_supported = if relay_sa.is_some() {
        session
            .send_control(b"w81a-relay-ctrl-1".to_vec())
            .await
            .is_ok()
    } else {
        false
    };

    let deadline = Instant::now() + Duration::from_millis(400);
    let mut tel = session
        .telemetry()
        .await
        .map_err(|e| GuardrailError::conflict(&e.to_string()))?;
    while Instant::now() < deadline {
        let completed = tel.probes_succeeded.saturating_add(tel.probes_failed);
        if tel.active_path != PathTier::RelayFallback
            || completed >= (rounds as u64).max(promote_streak as u64)
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
        tel = session
            .telemetry()
            .await
            .map_err(|e| GuardrailError::conflict(&e.to_string()))?;
    }
    let mut ctrl_loss_free = true;
    if ctrl_supported {
        ctrl_loss_free = session
            .send_control(b"w81a-direct-ctrl-2".to_vec())
            .await
            .is_ok();
        tel = session
            .telemetry()
            .await
            .map_err(|e| GuardrailError::conflict(&e.to_string()))?;
    }
    let total_done = tel.probes_succeeded.saturating_add(tel.probes_failed);
    let loss_rate_bps = tel
        .probes_failed
        .saturating_mul(10_000)
        .checked_div(total_done)
        .unwrap_or(0)
        .min(10_000) as u16;
    Ok(ProbeOutcome {
        active_tier: tel.active_path,
        p50_rtt_us: tel.direct_p50_rtt_us,
        p99_rtt_us: tel.direct_p99_rtt_us,
        p50_rtt_ms: measured_rtt_ms(tel.direct_p50_rtt_us, tel.direct_samples as u64),
        p99_rtt_ms: measured_rtt_ms(tel.direct_p99_rtt_us, tel.direct_samples as u64),
        probes_sent: tel.probes_sent,
        probes_succeeded: tel.probes_succeeded,
        probes_failed: tel.probes_failed,
        loss_rate_bps,
        promotions: tel.promotions,
        fallbacks: tel.fallbacks,
        control_delivered: if ctrl_supported {
            tel.delivered_control_frames
        } else {
            0
        },
        zero_control_loss: !ctrl_supported || (ctrl_loss_free && tel.pending_control_frames == 0),
    })
}
