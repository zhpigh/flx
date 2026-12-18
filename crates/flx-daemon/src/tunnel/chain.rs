//! Pure-Tokio (`unsafe_code = "forbid"`) TCP keepalive socket helpers and chained multi-hop
//! proxy tunnel dialing (RFC 1928 SOCKS5 & HTTP CONNECT) for transparent TCP tunnels.
//!
//! Every hop (`hops[0]` and `hops[1..]`) and final target enforces kill-switch validation,
//! circle peer online checks, and DNS SSRF resolution + IP pinning prior to hop handshakes so
//! intermediate proxies never re-resolve domains to private/loopback/metadata addresses.
//! After hop tunnel setup completes, zero L7 protocol parsing is performed on `BoxedStream`.

use std::collections::BTreeSet;
use std::io::{Error, ErrorKind};
use std::net::SocketAddr;
use std::time::Duration;

use flx_core::outbound::BoxedStream;
use flx_proto::BootstrapResolver;
use tokio::net::{TcpListener, TcpSocket, TcpStream};

use crate::http_fetch::resolve_subscription_ips_with_resolver;
use crate::runtime::DaemonRuntime;
use crate::tunnel::TunnelVia;
use crate::tunnel::chain_wire::{handshake_hop_chain, is_hop_proto_mismatch};
use crate::tunnel::dial::{DIAL_TIMEOUT, check_kill_switch, dial_single_endpoint};
use crate::tunnel::guard::{ValidatedTunnelTarget, is_allowed_tunnel_ip};
use crate::tunnel::hops::{HopProtocol, ValidatedHop, canonical_ip};

/// Parameters for dialing an upstream transparent TCP tunnel stream.
pub(crate) struct DialTunnelSpec<'a> {
    pub(crate) via: &'a TunnelVia,
    pub(crate) target: &'a ValidatedTunnelTarget,
    pub(crate) hops: &'a [ValidatedHop],
    pub(crate) allow_loopback: bool,
    pub(crate) allow_loopback_hops: bool,
    pub(crate) enable_keepalive: bool,
}

/// Dial an upstream bidirectional byte stream (direct or chained through `via_hops`).
pub(crate) async fn dial_tunnel_upstream(
    rt: &DaemonRuntime,
    spec: &DialTunnelSpec<'_>,
) -> std::io::Result<BoxedStream> {
    let resolver = BootstrapResolver::global();
    dial_tunnel_upstream_with_resolver(rt, spec, &resolver).await
}

/// Dial an upstream stream with an explicit `BootstrapResolver` (enables zero-mock UDP DNS tests).
pub(crate) async fn dial_tunnel_upstream_with_resolver(
    rt: &DaemonRuntime,
    spec: &DialTunnelSpec<'_>,
    resolver: &BootstrapResolver,
) -> std::io::Result<BoxedStream> {
    check_kill_switch(rt, spec.target, spec.allow_loopback)?;
    if spec.hops.is_empty() {
        return dial_single_endpoint(
            rt,
            spec.via,
            spec.target,
            spec.allow_loopback,
            spec.enable_keepalive,
        )
        .await;
    }

    for hop in spec.hops {
        check_kill_switch(rt, &hop.target, spec.allow_loopback_hops)?;
    }
    verify_circle_hops_online(rt, spec.via, spec.hops, spec.target).await?;

    let mut pinned_hops = Vec::with_capacity(spec.hops.len());
    pinned_hops.push(spec.hops[0].clone());
    for hop in &spec.hops[1..] {
        let pinned_target =
            pin_chain_endpoint(rt, &hop.target, spec.allow_loopback_hops, resolver).await?;
        pinned_hops.push(ValidatedHop {
            target: pinned_target,
            protocol: hop.protocol,
        });
    }
    let pinned_target = pin_chain_endpoint(rt, spec.target, spec.allow_loopback, resolver).await?;
    verify_no_pinned_loop(&pinned_hops, &pinned_target)?;

    let mut stream = dial_single_endpoint(
        rt,
        spec.via,
        &pinned_hops[0].target,
        spec.allow_loopback_hops,
        spec.enable_keepalive,
    )
    .await?;
    // For `HopProtocol::Auto`, attempt HTTP CONNECT first: HTTP proxies accept immediately while
    // SOCKS5 servers reject byte 0 (`'C' != 0x05`) and close without hanging for `\r\n\r\n`,
    // enabling instant fallback to RFC 1928 SOCKS5.
    match handshake_hop_chain(
        &mut stream,
        &pinned_hops,
        &pinned_target,
        false,
        DIAL_TIMEOUT,
    )
    .await
    {
        Ok(()) => Ok(stream),
        Err(err)
            if is_hop_proto_mismatch(&err)
                && pinned_hops.iter().any(|h| h.protocol == HopProtocol::Auto) =>
        {
            drop(stream);
            let mut retry_stream = dial_single_endpoint(
                rt,
                spec.via,
                &pinned_hops[0].target,
                spec.allow_loopback_hops,
                spec.enable_keepalive,
            )
            .await?;
            handshake_hop_chain(
                &mut retry_stream,
                &pinned_hops,
                &pinned_target,
                true,
                DIAL_TIMEOUT,
            )
            .await?;
            Ok(retry_stream)
        }
        Err(err) => Err(err),
    }
}

/// Resolve + SSRF-validate + IP-pin any domain hop (`hops[1..]`) or final target before forwarding
/// it to an intermediate proxy, and enforce kill-switch on the pinned IP as well.
async fn pin_chain_endpoint(
    rt: &DaemonRuntime,
    target: &ValidatedTunnelTarget,
    allow_loopback: bool,
    resolver: &BootstrapResolver,
) -> std::io::Result<ValidatedTunnelTarget> {
    if let Some(ip) = target.dial_ip {
        if target.circle_peer_id.is_none() && !is_allowed_tunnel_ip(ip, allow_loopback) {
            return Err(Error::new(
                ErrorKind::PermissionDenied,
                "SSRF guard blocked non-global tunnel hop/target IP",
            ));
        }
        check_kill_switch(rt, target, allow_loopback)?;
        return Ok(target.clone());
    }
    let ips =
        resolve_subscription_ips_with_resolver(&target.host, target.port, allow_loopback, resolver)
            .await
            .map_err(|e| {
                Error::new(
                    ErrorKind::PermissionDenied,
                    e.diagnostic.clone().unwrap_or_else(|| e.to_string()),
                )
            })?;
    let Some(&pinned_ip) = ips.first() else {
        return Err(Error::new(
            ErrorKind::PermissionDenied,
            "SSRF DNS pinning returned no routable IP",
        ));
    };
    let mut pinned = target.clone();
    pinned.dial_ip = Some(pinned_ip);
    check_kill_switch(rt, &pinned, allow_loopback)?;
    Ok(pinned)
}

fn verify_no_pinned_loop(
    hops: &[ValidatedHop],
    target: &ValidatedTunnelTarget,
) -> std::io::Result<()> {
    let target_ip = target.dial_ip.map(canonical_ip);
    let mut seen_ips = BTreeSet::new();
    for hop in hops {
        if let Some(ip) = hop.target.dial_ip.map(canonical_ip) {
            if !seen_ips.insert(ip) {
                return Err(Error::new(
                    ErrorKind::InvalidInput,
                    "resolved hop IP repeats an earlier hop in chain",
                ));
            }
            if target_ip == Some(ip) && hop.target.port == target.port {
                return Err(Error::new(
                    ErrorKind::InvalidInput,
                    "resolved hop IP loops back to final target endpoint",
                ));
            }
        }
    }
    Ok(())
}

/// Re-verify that every circle peer hop and target is still inside an enabled circle and online.
pub(crate) async fn verify_circle_hops_online(
    rt: &DaemonRuntime,
    via: &TunnelVia,
    hops: &[ValidatedHop],
    target: &ValidatedTunnelTarget,
) -> std::io::Result<()> {
    let TunnelVia::Circle(cid) = via else {
        if target.circle_peer_id.is_some() || hops.iter().any(|h| h.target.circle_peer_id.is_some())
        {
            return Err(Error::new(
                ErrorKind::PermissionDenied,
                "circle peer hop or target requires circle via route",
            ));
        }
        return Ok(());
    };
    let circle = rt
        .wave31
        .circles
        .read()
        .await
        .get_circle(cid)
        .ok_or_else(|| Error::new(ErrorKind::NotFound, "circle not found"))?;
    if !circle.enabled {
        return Err(Error::new(
            ErrorKind::PermissionDenied,
            "circle is disabled",
        ));
    }
    for ep in hops
        .iter()
        .map(|h| &h.target)
        .chain(std::iter::once(target))
    {
        if let Some(ref peer_id) = ep.circle_peer_id
            && !circle
                .peers
                .iter()
                .any(|p| p.peer_id == *peer_id && p.online)
        {
            return Err(Error::new(
                ErrorKind::PermissionDenied,
                "intermediate circle hop or target peer offline, revoked, or not found",
            ));
        }
    }
    Ok(())
}

/// Bind a strict loopback `127.0.0.1:0` listener, enabling kernel `SO_KEEPALIVE` when requested
/// (inherited by accepted TCP connections on POSIX platforms).
pub(crate) fn bind_loopback_listener(enable_keepalive: bool) -> std::io::Result<TcpListener> {
    let socket = TcpSocket::new_v4()?;
    if enable_keepalive {
        socket.set_keepalive(true)?;
    }
    socket.bind(SocketAddr::from(([127, 0, 0, 1], 0)))?;
    socket.listen(1024)
}

/// Dial a TCP endpoint using `TcpSocket`, setting `TCP_NODELAY` and optional kernel `SO_KEEPALIVE`.
pub(crate) async fn connect_tcp_with_keepalive(
    addr: SocketAddr,
    enable_keepalive: bool,
) -> std::io::Result<TcpStream> {
    let socket = match addr {
        SocketAddr::V4(_) => TcpSocket::new_v4()?,
        SocketAddr::V6(_) => TcpSocket::new_v6()?,
    };
    let _ = socket.set_nodelay(true);
    if enable_keepalive {
        socket.set_keepalive(true)?;
    }
    socket.connect(addr).await
}

/// Dial a TCP endpoint with timeout and optional `SO_KEEPALIVE`, returning a boxed byte stream.
pub(crate) async fn connect_tcp_boxed_with_keepalive(
    addr: SocketAddr,
    enable_keepalive: bool,
    timeout: Duration,
    timeout_msg: &'static str,
) -> std::io::Result<BoxedStream> {
    let stream = tokio::time::timeout(timeout, connect_tcp_with_keepalive(addr, enable_keepalive))
        .await
        .map_err(|_| Error::new(ErrorKind::TimedOut, timeout_msg))??;
    Ok(Box::new(stream))
}

#[cfg(test)]
#[path = "chain_tests.rs"]
mod chain_tests;
