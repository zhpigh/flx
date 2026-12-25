//! Mesh IPv4 ICMP TUN synchronization and protected UDP L3 forwarding helpers
//! bridging `flx-ffi::TunFdPump` into `flx-capture`'s `tun_icmp` pipeline.

use std::net::{Ipv4Addr, SocketAddr};
#[cfg(unix)]
use std::time::Duration;

use flx_capture::TunPacketPipeline;
#[cfg(unix)]
use flx_capture::{build_udp_reply_packet, parse_ipv4_icmp_echo, wrap_utun_pi_header};
#[cfg(unix)]
use flx_daemon::ZeroVpsMeshManager;
use flx_daemon::{DaemonRuntime, sync_mesh_subnets_to_pipeline};
#[cfg(unix)]
use tokio::net::UdpSocket;
use tokio::runtime::Handle as TokioHandle;

use crate::engine::FLX_ERR_INVALID_ARG;
#[cfg(unix)]
use crate::engine::{FLX_OK, ProtectFn};

/// Parse optional `"mesh_icmp_udp_target"` (or `"mesh_icmp_target"`) from `config_json`.
pub(crate) fn parse_mesh_icmp_udp_target(config_json: &str) -> Result<Option<SocketAddr>, i32> {
    let trimmed = config_json.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let val: serde_json::Value =
        flx_core::parse_strict_json_str(trimmed).map_err(|_| FLX_ERR_INVALID_ARG)?;
    let Some(obj) = val.as_object() else {
        return Err(FLX_ERR_INVALID_ARG);
    };
    let raw = obj
        .get("mesh_icmp_udp_target")
        .or_else(|| obj.get("mesh_icmp_target"))
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    match raw {
        Some(addr) => addr
            .parse::<SocketAddr>()
            .map(Some)
            .map_err(|_| FLX_ERR_INVALID_ARG),
        None => Ok(None),
    }
}

/// Synchronize `DaemonRuntime`'s local Mesh IPv4 and approved remote peer subnets into
/// `pipeline`, while preserving any explicit `local_mesh_ipv4` / `mesh_subnets` from `config_json`.
pub(crate) fn sync_runtime_mesh_to_pipeline(
    runtime: &DaemonRuntime,
    tokio_handle: Option<&TokioHandle>,
    explicit_local_ip: Option<Ipv4Addr>,
    explicit_subnets: &[String],
    pipeline: &mut TunPacketPipeline,
) {
    if let Some(handle) = tokio_handle {
        handle.block_on(sync_mesh_subnets_to_pipeline(runtime, pipeline));
    }
    if let Some(ip) = explicit_local_ip {
        pipeline.set_local_mesh_ipv4(Some(ip));
    }
    if !explicit_subnets.is_empty() {
        let mut merged = pipeline.config.mesh_subnets.clone();
        for cidr in explicit_subnets {
            if !merged.contains(cidr) {
                merged.push(cidr.clone());
            }
        }
        pipeline.set_mesh_subnets(&merged);
    }
}

/// Forward an outbound IPv4 ICMP Echo Request over the active Zero-VPS Mesh Transport session
/// (Direct UDP / IPv6 / STUN P2P / Serverless E2E Relay) and return a TUN-ready Echo Reply frame.
#[cfg(unix)]
pub(crate) async fn forward_mesh_icmp_over_zero_vps(
    zero_vps: &ZeroVpsMeshManager,
    raw_packet: &[u8],
    utun_pi: Option<[u8; 4]>,
    timeout: Duration,
) -> Option<Vec<u8>> {
    let req = parse_ipv4_icmp_echo(raw_packet).ok()?;
    if !req.is_echo_request() || !req.checksums_valid() {
        return None;
    }
    let reply_bytes = zero_vps
        .forward_tun_icmp(raw_packet.to_vec(), timeout)
        .await?;
    let reply = parse_ipv4_icmp_echo(&reply_bytes).ok()?;
    if !reply.is_echo_reply()
        || !reply.checksums_valid()
        || reply.identifier != req.identifier
        || reply.sequence != req.sequence
        || reply.src_ip != req.dst_ip
        || reply.dst_ip != req.src_ip
    {
        return None;
    }
    Some(wrap_utun_pi_header(utun_pi, reply_bytes))
}

/// Forward an outbound IPv4 ICMP Echo Request over a platform-protected UDP socket to a
/// Mesh ICMP peer/relay endpoint and verify the returned RFC 792 ICMP Echo Reply before
/// re-injecting it into the TUN fd.
#[cfg(unix)]
#[allow(clippy::too_many_arguments)]
pub(crate) async fn forward_mesh_icmp_over_udp(
    raw_packet: &[u8],
    target: SocketAddr,
    utun_pi: Option<[u8; 4]>,
    timeout: Duration,
    protect_cb: Option<ProtectFn>,
    protect_user_data: usize,
) -> Option<Vec<u8>> {
    use std::os::fd::AsRawFd;

    let req = parse_ipv4_icmp_echo(raw_packet).ok()?;
    if !req.is_echo_request() || !req.checksums_valid() {
        return None;
    }

    let bind_addr: SocketAddr = if target.is_ipv6() {
        "[::]:0".parse().ok()?
    } else {
        "0.0.0.0:0".parse().ok()?
    };
    let sock = UdpSocket::bind(bind_addr).await.ok()?;
    if let Some(cb) = protect_cb {
        // SAFETY: `cb` and `protect_user_data` remain valid until `flx_tunnel_stop` returns.
        let rc = unsafe { cb(sock.as_raw_fd(), protect_user_data as *mut std::ffi::c_void) };
        if rc != FLX_OK {
            return None;
        }
    }
    sock.send_to(raw_packet, target).await.ok()?;

    let mut rx = [0u8; 2048];
    let (n, _) = tokio::time::timeout(timeout, sock.recv_from(&mut rx))
        .await
        .ok()?
        .ok()?;
    let reply_bytes = &rx[..n];
    let reply = parse_ipv4_icmp_echo(reply_bytes).ok()?;
    if !reply.is_echo_reply()
        || !reply.checksums_valid()
        || reply.identifier != req.identifier
        || reply.sequence != req.sequence
        || reply.src_ip != req.dst_ip
        || reply.dst_ip != req.src_ip
    {
        return None;
    }
    Some(wrap_utun_pi_header(utun_pi, reply_bytes.to_vec()))
}

/// Forward a raw UDP payload extracted from a TUN IPv4/IPv6 packet over a protected UDP socket
/// and wrap the reply back into a checksum-valid L3 packet for TUN injection.
#[cfg(unix)]
#[allow(clippy::too_many_arguments)]
pub(crate) async fn forward_udp_datagram(
    src: SocketAddr,
    dst: SocketAddr,
    target: SocketAddr,
    payload: &[u8],
    utun_pi: Option<[u8; 4]>,
    timeout: Duration,
    protect_cb: Option<ProtectFn>,
    protect_user_data: usize,
) -> Option<Vec<u8>> {
    use std::os::fd::AsRawFd;

    let bind_addr: SocketAddr = if target.is_ipv6() {
        "[::]:0".parse().ok()?
    } else {
        "0.0.0.0:0".parse().ok()?
    };
    let sock = UdpSocket::bind(bind_addr).await.ok()?;
    if let Some(cb) = protect_cb {
        // SAFETY: `cb` and `protect_user_data` remain valid until `flx_tunnel_stop` returns.
        let rc = unsafe { cb(sock.as_raw_fd(), protect_user_data as *mut std::ffi::c_void) };
        if rc != FLX_OK {
            return None;
        }
    }
    sock.send_to(payload, target).await.ok()?;
    let mut rx = [0u8; 2048];
    let (n, _) = tokio::time::timeout(timeout, sock.recv_from(&mut rx))
        .await
        .ok()?
        .ok()?;
    let l3_reply = build_udp_reply_packet(src, dst, &rx[..n])?;
    Some(wrap_utun_pi_header(utun_pi, l3_reply))
}
