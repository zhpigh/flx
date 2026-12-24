//! Upstream route resolution and dialing for transparent TCP tunnels.
//!
//! Reuses existing `flx` outbound adapters, `OutboundGroupStore` (`StrictHold`), `KillSwitch`,
//! `CircleManager` hard isolation, and SSRF-guarded DNS resolution. Pure byte streams only.

use std::io::{Error, ErrorKind};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use flx_capture::KillSwitchDecision;
use flx_core::outbound::BoxedStream;
use flx_core::{
    GroupSelectionOutcome, GuardrailError, MAX_AUTO_FAILOVER_HOPS, Outbound, PolicyTarget,
    RouteQuery, TargetAddr, build_region_member_groups,
};
use flx_mesh::VpnSharePolicy;
use flx_proto::{BootstrapResolver, build_proto_outbound};

use crate::http_fetch::resolve_subscription_ips_with_resolver;
use crate::runtime::DaemonRuntime;
use crate::tunnel::TunnelVia;
use crate::tunnel::chain::connect_tcp_boxed_with_keepalive;
use crate::tunnel::guard::ValidatedTunnelTarget;

pub(crate) const DIAL_TIMEOUT: Duration = Duration::from_secs(15);

/// Validate that the requested routing policy is resolvable and not blocked by `StrictHold`.
pub(crate) async fn validate_tunnel_route(
    rt: &DaemonRuntime,
    via: &TunnelVia,
    target: &ValidatedTunnelTarget,
) -> Result<(), GuardrailError> {
    match via {
        TunnelVia::Direct | TunnelVia::Auto => Ok(()),
        TunnelVia::Group(gid) => validate_group_selectable(rt, gid).await,
        TunnelVia::Outbound(name) => {
            if rt.wave31.groups.read().await.get_group(name).is_some() {
                return validate_group_selectable(rt, name).await;
            }
            match PolicyTarget::parse(name) {
                Ok(PolicyTarget::Direct) => Ok(()),
                Ok(PolicyTarget::Reject) => Err(GuardrailError::invalid_argument(
                    "via",
                    "reject outbound refuses tunnel traffic",
                )),
                Ok(PolicyTarget::AutoFastest | PolicyTarget::AutoRegion(_)) => Ok(()),
                Ok(PolicyTarget::ExactNode(node_name)) => {
                    let snap = rt.cp.routing_snapshot().await;
                    if snap.nodes.iter().any(|n| n.name == node_name) {
                        Ok(())
                    } else {
                        Err(GuardrailError::not_found(&node_name))
                    }
                }
                Err(_) => Err(GuardrailError::invalid_argument("via", "invalid outbound")),
            }
        }
        TunnelVia::Circle(cid) => {
            let circle = rt
                .wave31
                .circles
                .read()
                .await
                .get_circle(cid)
                .ok_or_else(|| GuardrailError::not_found(cid))?;
            if !circle.enabled {
                return Err(GuardrailError::invalid_argument(
                    "via_circle",
                    &format!("circle '{cid}' is disabled"),
                ));
            }
            if target.circle_peer_id.is_none()
                && let Some(gid) = circle.vpn_share_policy.target_group_id()
            {
                validate_group_selectable(rt, gid).await?;
            }
            Ok(())
        }
    }
}

async fn validate_group_selectable(rt: &DaemonRuntime, gid: &str) -> Result<(), GuardrailError> {
    let snap = rt.cp.routing_snapshot().await;
    let latency = rt.latency_cache.read().await.clone();
    let groups = rt.wave31.groups.read().await;
    let outcome = groups
        .select_node_at(
            gid,
            &rt.adaptive_scorer,
            &snap.nodes,
            &latency,
            Some(&snap.selected_outbound),
            None,
            Instant::now(),
        )
        .map_err(|e| match e {
            flx_core::OutboundGroupError::GroupNotFound(id) => GuardrailError::not_found(&id),
            other => GuardrailError::invalid_argument("via", &other.to_string()),
        })?;
    match outcome {
        GroupSelectionOutcome::Selected { .. }
        | GroupSelectionOutcome::FallbackToDefault { .. } => Ok(()),
        GroupSelectionOutcome::GroupAllUnavailable {
            group_id,
            strict_hold,
            ..
        } => Err(GuardrailError::conflict(&format!(
            "outbound group '{group_id}' has no healthy nodes (strict_hold={strict_hold})"
        ))),
    }
}

pub(crate) fn check_kill_switch(
    rt: &DaemonRuntime,
    target: &ValidatedTunnelTarget,
    allow_loopback: bool,
) -> std::io::Result<()> {
    if allow_loopback {
        return Ok(());
    }
    let query = RouteQuery::new(
        target
            .host
            .parse::<std::net::IpAddr>()
            .is_err()
            .then(|| target.host.clone()),
        target.dial_ip,
    )
    .with_endpoint(Some(target.port), None);
    if let KillSwitchDecision::Block { reason } = rt.kill_switch.check_query(&query) {
        return Err(Error::new(
            ErrorKind::PermissionDenied,
            format!("kill switch blocked tunnel dial: {reason}"),
        ));
    }
    Ok(())
}

pub(crate) async fn dial_single_endpoint(
    rt: &DaemonRuntime,
    via: &TunnelVia,
    target: &ValidatedTunnelTarget,
    allow_loopback: bool,
    enable_keepalive: bool,
) -> std::io::Result<BoxedStream> {
    let query = RouteQuery::new(
        target
            .host
            .parse::<std::net::IpAddr>()
            .is_err()
            .then(|| target.host.clone()),
        target.dial_ip,
    )
    .with_endpoint(Some(target.port), None);
    match via {
        TunnelVia::Direct => dial_direct_ssrf_safe(target, allow_loopback, enable_keepalive).await,
        TunnelVia::Group(gid) => dial_via_group(rt, gid, target).await,
        TunnelVia::Outbound(name) => {
            dial_via_policy_name(rt, name, target, allow_loopback, enable_keepalive).await
        }
        TunnelVia::Auto => {
            let snap = rt.cp.routing_snapshot().await;
            let decision = snap
                .engine
                .resolve(snap.mode, &snap.selected_outbound, &query);
            dial_via_policy_name(
                rt,
                &decision.outbound,
                target,
                allow_loopback,
                enable_keepalive,
            )
            .await
        }
        TunnelVia::Circle(cid) => {
            dial_via_circle(rt, cid, target, allow_loopback, enable_keepalive).await
        }
    }
}

async fn dial_direct_ssrf_safe(
    target: &ValidatedTunnelTarget,
    allow_loopback: bool,
    enable_keepalive: bool,
) -> std::io::Result<BoxedStream> {
    if let Some(ip) = target.dial_ip {
        let addr = SocketAddr::new(ip, target.port);
        return connect_tcp_boxed_with_keepalive(
            addr,
            enable_keepalive,
            DIAL_TIMEOUT,
            "direct tunnel dial timed out",
        )
        .await;
    }
    let resolver = BootstrapResolver::global();
    let ips = resolve_subscription_ips_with_resolver(
        &target.host,
        target.port,
        allow_loopback,
        &resolver,
    )
    .await
    .map_err(|e| {
        Error::new(
            ErrorKind::PermissionDenied,
            e.diagnostic.clone().unwrap_or_else(|| e.to_string()),
        )
    })?;
    let mut last_err = None;
    for ip in ips {
        let addr = SocketAddr::new(ip, target.port);
        match connect_tcp_boxed_with_keepalive(
            addr,
            enable_keepalive,
            DIAL_TIMEOUT,
            "direct dial timed out",
        )
        .await
        {
            Ok(stream) => return Ok(stream),
            Err(err) => last_err = Some(err),
        }
    }
    Err(last_err.unwrap_or_else(|| Error::new(ErrorKind::AddrNotAvailable, "no routable IP")))
}

async fn dial_via_policy_name(
    rt: &DaemonRuntime,
    name: &str,
    target: &ValidatedTunnelTarget,
    allow_loopback: bool,
    enable_keepalive: bool,
) -> std::io::Result<BoxedStream> {
    if rt.wave31.groups.read().await.get_group(name).is_some() {
        return dial_via_group(rt, name, target).await;
    }
    match PolicyTarget::parse(name) {
        Ok(PolicyTarget::Direct) => {
            dial_direct_ssrf_safe(target, allow_loopback, enable_keepalive).await
        }
        Ok(PolicyTarget::Reject) => Err(Error::new(
            ErrorKind::PermissionDenied,
            "connection rejected by outbound policy",
        )),
        Ok(PolicyTarget::ExactNode(node_name)) => {
            let snap = rt.cp.routing_snapshot().await;
            let node = snap
                .nodes
                .iter()
                .find(|n| n.name == node_name)
                .ok_or_else(|| Error::new(ErrorKind::NotFound, "outbound node not found"))?;
            dial_outbound(build_proto_outbound(node), target).await
        }
        Ok(PolicyTarget::AutoFastest | PolicyTarget::AutoRegion(_)) => {
            let canonical = PolicyTarget::parse(name)
                .map(|p| p.canonical_string())
                .unwrap_or_else(|_| name.to_string());
            let snap = rt.cp.routing_snapshot().await;
            let groups = build_region_member_groups(&snap.nodes);
            let latency = rt.latency_cache.read().await.clone();
            let names = groups.get(&canonical).cloned().unwrap_or_default();
            let ranked = rt
                .adaptive_scorer
                .rank_runnable_candidates(&names, &latency);
            let mut last_err = None;
            for cand in ranked.into_iter().take(MAX_AUTO_FAILOVER_HOPS) {
                let Some(node) = snap.nodes.iter().find(|n| n.name == cand) else {
                    continue;
                };
                match dial_outbound(build_proto_outbound(node), target).await {
                    Ok(stream) => return Ok(stream),
                    Err(err) => {
                        rt.adaptive_scorer.record_failure(&cand);
                        last_err = Some(err);
                    }
                }
            }
            Err(last_err.unwrap_or_else(|| {
                Error::new(
                    ErrorKind::NotConnected,
                    "no healthy auto outbound candidate",
                )
            }))
        }
        Err(_) => Err(Error::new(ErrorKind::InvalidInput, "invalid outbound")),
    }
}

async fn dial_via_group(
    rt: &DaemonRuntime,
    gid: &str,
    target: &ValidatedTunnelTarget,
) -> std::io::Result<BoxedStream> {
    let snap = rt.cp.routing_snapshot().await;
    let latency = rt.latency_cache.read().await.clone();
    let outcome = rt
        .wave31
        .groups
        .read()
        .await
        .select_node_at(
            gid,
            &rt.adaptive_scorer,
            &snap.nodes,
            &latency,
            Some(&snap.selected_outbound),
            Some(&target.host),
            Instant::now(),
        )
        .map_err(|e| Error::other(e.to_string()))?;
    let node_name = match outcome {
        GroupSelectionOutcome::Selected { selected_node, .. }
        | GroupSelectionOutcome::FallbackToDefault { selected_node, .. } => selected_node,
        GroupSelectionOutcome::GroupAllUnavailable {
            group_id,
            strict_hold,
            ..
        } => {
            return Err(Error::new(
                ErrorKind::ConnectionRefused,
                format!("group '{group_id}' unavailable (strict_hold={strict_hold})"),
            ));
        }
    };
    let node = snap
        .nodes
        .iter()
        .find(|n| n.name == node_name)
        .ok_or_else(|| Error::new(ErrorKind::NotFound, "selected group node not found"))?;
    dial_outbound(build_proto_outbound(node), target).await
}

async fn dial_via_circle(
    rt: &DaemonRuntime,
    cid: &str,
    target: &ValidatedTunnelTarget,
    allow_loopback: bool,
    enable_keepalive: bool,
) -> std::io::Result<BoxedStream> {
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
    if let Some(ref peer_id) = target.circle_peer_id {
        let Some(peer) = circle
            .peers
            .iter()
            .find(|p| p.peer_id == *peer_id && p.online)
        else {
            return Err(Error::new(
                ErrorKind::PermissionDenied,
                "circle peer offline, revoked, or not found",
            ));
        };
        let addr = SocketAddr::new(std::net::IpAddr::V4(peer.virtual_ip), target.port);
        return connect_tcp_boxed_with_keepalive(
            addr,
            enable_keepalive,
            DIAL_TIMEOUT,
            "circle peer dial timed out",
        )
        .await;
    }
    match circle.vpn_share_policy {
        VpnSharePolicy::Disabled => {
            dial_direct_ssrf_safe(target, allow_loopback, enable_keepalive).await
        }
        VpnSharePolicy::ExitOnly { target_group_id }
        | VpnSharePolicy::FullSubSync { target_group_id } => {
            dial_via_group(rt, &target_group_id, target).await
        }
    }
}

async fn dial_outbound(
    outbound: Arc<dyn Outbound>,
    target: &ValidatedTunnelTarget,
) -> std::io::Result<BoxedStream> {
    let dest = match target.dial_ip {
        Some(ip) => TargetAddr::Socket(SocketAddr::new(ip, target.port)),
        None => TargetAddr::Domain(target.host.clone(), target.port),
    };
    tokio::time::timeout(DIAL_TIMEOUT, outbound.connect(&dest))
        .await
        .map_err(|_| Error::new(ErrorKind::TimedOut, "outbound tunnel dial timed out"))?
        .map_err(|e| Error::other(e.to_string()))
}
