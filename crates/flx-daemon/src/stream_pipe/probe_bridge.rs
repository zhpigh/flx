//! Wave 73 real async UDP path probe bridge (`stream.probe`) reusing
//! `flx_mesh::path_probe::UdpPathProber`, `tunnel::guard` SSRF/circle validation,
//! and `stream_pipe` integer ABR + seamless path-switcher feedback.

use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use flx_core::GuardrailError;
use flx_mesh::{UdpPathProber, UdpProbeStats};
use flx_proto::BootstrapResolver;
use serde::Serialize;
use tokio::net::UdpSocket;

use crate::handlers_wave8::now_unix_ms;
use crate::http_fetch::resolve_subscription_ips_with_resolver;
use crate::runtime::DaemonRuntime;
use crate::tunnel::TunnelVia;
use crate::tunnel::guard::{parse_target_host_port, validate_tunnel_target};

use super::StreamPipeManager;

use super::abr::{
    MAX_FEEDBACK_JITTER_MS, MAX_FEEDBACK_RTT_MS, StreamActivePath, StreamFeedbackInput,
    StreamFeedbackReceipt,
};

/// Default UDP probe count per `stream.probe` call.
pub const DEFAULT_STREAM_PROBE_COUNT: usize = 4;
/// Hard upper cap on UDP probes per `stream.probe` RPC call.
pub const MAX_STREAM_PROBE_COUNT: usize = 16;
/// Minimum per-probe UDP timeout in milliseconds.
pub const MIN_STREAM_PROBE_TIMEOUT_MS: u64 = 20;
/// Default per-probe UDP timeout in milliseconds.
pub const DEFAULT_STREAM_PROBE_TIMEOUT_MS: u64 = 250;
/// Hard upper cap on per-probe UDP timeout in milliseconds.
pub const MAX_STREAM_PROBE_TIMEOUT_MS: u64 = 2_000;

/// Validated input for `stream.probe`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamProbeInput {
    pub stream_id: String,
    pub target: String,
    pub count: usize,
    pub timeout_ms: u64,
    pub acked_bytes: u64,
    pub window_ms: u32,
    pub probed_path: Option<StreamActivePath>,
    pub lan_available: Option<bool>,
    pub p2p_available: Option<bool>,
}

/// Result returned by `stream.probe` (Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StreamProbeReceipt {
    pub target: String,
    pub resolved_addr: String,
    pub probe: UdpProbeStats,
    pub measured_rtt_ms: u32,
    pub measured_jitter_ms: u32,
    pub measured_loss_rate_bps: u16,
    pub feedback: StreamFeedbackReceipt,
}

impl StreamPipeManager {
    pub(super) async fn lookup_probe_circle(
        &self,
        stream_id: &str,
        owner_filter: Option<&str>,
    ) -> Result<String, GuardrailError> {
        let now_ms = now_unix_ms();
        let mut st = self.inner.write().await;
        st.purge_expired_streams(now_ms);
        let Some(s) = st.active.get(stream_id) else {
            return Err(st.classify_inactive(stream_id, owner_filter, "stream.probe"));
        };
        if !s.visible_to(owner_filter) {
            return Err(GuardrailError::not_found(stream_id));
        }
        if st.revoked_peers.contains(&s.peer_id) || st.revoked_peers.contains(&s.local_peer_id) {
            return Err(GuardrailError::unauthorized(
                "stream.probe",
                "stream peer is revoked",
            ));
        }
        Ok(s.circle_id.clone())
    }
}

/// Execute a real async UDP RTT probe against `input.target` (with full SSRF / non-canonical IPv4
/// / NAT64 / `.local` / cross-circle validation) and feed measured RTT, jitter, and loss into the
/// stream's ABR and path-switching state machine without holding any locks across `.await`.
pub async fn run_stream_udp_probe(
    rt: &DaemonRuntime,
    owner_filter: Option<&str>,
    input: StreamProbeInput,
) -> Result<StreamProbeReceipt, GuardrailError> {
    let (host, port) = parse_target_host_port(&input.target)?;
    let circle_id = rt
        .stream_pipe
        .lookup_probe_circle(&input.stream_id, owner_filter)
        .await?;

    let allow_loopback = rt.stream_pipe.allow_loopback_probe();
    let validated = validate_tunnel_target(
        rt,
        &host,
        port,
        &TunnelVia::Circle(circle_id),
        allow_loopback,
    )
    .await?;

    let target_ip: IpAddr = match validated.dial_ip {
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
                    "no allowed public IP resolved for stream.probe target",
                )
            })?
        }
    };
    let sock_addr = SocketAddr::new(target_ip, validated.port);

    let bind_addr = match target_ip {
        IpAddr::V4(v4) if v4.is_loopback() => "127.0.0.1:0",
        IpAddr::V4(_) => "0.0.0.0:0",
        IpAddr::V6(v6) if v6.is_loopback() => "[::1]:0",
        IpAddr::V6(_) => "[::]:0",
    };
    let sock = UdpSocket::bind(bind_addr)
        .await
        .map_err(|e| GuardrailError::conflict(&format!("udp probe bind failed: {e}")))?;
    let mut prober = UdpPathProber::from_socket(sock);
    let stats = prober
        .probe_batch(
            sock_addr,
            input.count,
            Duration::from_millis(input.timeout_ms),
        )
        .await;

    let (measured_rtt_ms, measured_jitter_ms) = if stats.received == 0 {
        (input.timeout_ms.min(MAX_FEEDBACK_RTT_MS as u64) as u32, 0)
    } else {
        (
            stats.p50_rtt_ms.min(MAX_FEEDBACK_RTT_MS),
            ((stats.avg_jitter_us / 1_000) as u32).min(MAX_FEEDBACK_JITTER_MS),
        )
    };

    let fb_input = StreamFeedbackInput {
        stream_id: input.stream_id,
        rtt_ms: measured_rtt_ms,
        jitter_ms: measured_jitter_ms,
        loss_rate_bps: stats.loss_rate_bps,
        acked_bytes: input.acked_bytes,
        window_ms: input.window_ms,
        probed_path: input.probed_path,
        lan_available: input.lan_available,
        p2p_available: input.p2p_available,
    };
    let feedback = rt.stream_pipe.feedback(owner_filter, fb_input).await?;
    Ok(StreamProbeReceipt {
        target: format!("{}:{}", validated.host, validated.port),
        resolved_addr: sock_addr.to_string(),
        probe: stats,
        measured_rtt_ms,
        measured_jitter_ms,
        measured_loss_rate_bps: stats.loss_rate_bps,
        feedback,
    })
}
