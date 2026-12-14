//! Route resolution and strict anti-drift failover dialing for `MixedInbound`.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use flx_core::outbound::{BoxedStream, DirectOutbound, RejectOutbound};
use flx_core::{Outbound, OutboundError, PolicyTarget, RouteQuery, TargetAddr};
use tokio::sync::RwLock;

use crate::killswitch::{KillSwitch, KillSwitchDecision};
use crate::mixed::MixedRoutingState;

pub(crate) struct ResolvedRoutePlan {
    pub query: RouteQuery,
    pub resolved_target: TargetAddr,
    pub policy_outbound: String,
    pub rule_match: String,
    pub candidates: Vec<(String, Arc<dyn Outbound>)>,
}

pub(crate) async fn resolve_route_plan(
    state: &RwLock<MixedRoutingState>,
    kill_switch: &KillSwitch,
    peer_addr: SocketAddr,
    target: &TargetAddr,
    sniffed_domain: Option<String>,
) -> Option<ResolvedRoutePlan> {
    // P2-1: Resolve local TCP peer process via spawn_blocking WITHOUT holding `state.read()`.
    let proc_resolver = state.read().await.process_resolver.clone();
    let proc_id = if let Some(resolver) = proc_resolver {
        tokio::task::spawn_blocking(move || resolver.resolve_local_tcp_peer(peer_addr))
            .await
            .ok()
            .flatten()
    } else {
        None
    };

    let guard = state.read().await;
    let mut domain = sniffed_domain;
    let mut ip = None;
    let mut resolved_target = target.clone();

    match target {
        TargetAddr::Socket(sa) => {
            ip = Some(sa.ip());
            if let IpAddr::V4(v4) = sa.ip()
                && let Some(fake_dom) = guard.fake_ip_pool.lookup_domain(v4)
            {
                domain = Some(fake_dom.to_string());
                resolved_target = TargetAddr::Domain(fake_dom.to_string(), sa.port());
            }
        }
        TargetAddr::Domain(host, port) => {
            if let Ok(parsed_ip) = host.parse::<IpAddr>() {
                ip = Some(parsed_ip);
                if let IpAddr::V4(v4) = parsed_ip
                    && let Some(fake_dom) = guard.fake_ip_pool.lookup_domain(v4)
                {
                    domain = Some(fake_dom.to_string());
                    resolved_target = TargetAddr::Domain(fake_dom.to_string(), *port);
                }
            } else if domain.is_none() {
                domain = Some(host.clone());
            }
        }
    }

    let mut query = RouteQuery::new(domain, ip);
    if let Some(proc_id) = proc_id {
        let mut ancestors = proc_id.ancestor_tokens();
        if let Some(ref bid) = proc_id.bundle_id {
            ancestors.push(bid.clone());
        }
        query = query.with_app(Some(proc_id.name), ancestors);
    }

    if let KillSwitchDecision::Block { .. } = kill_switch.check_query(&query) {
        return None;
    }

    let decision = guard
        .engine
        .resolve(guard.mode, &guard.primary_outbound, &query);

    let candidates = match PolicyTarget::parse(&decision.outbound) {
        Ok(PolicyTarget::Direct) => {
            let ob = guard
                .outbounds
                .get("direct")
                .cloned()
                .unwrap_or_else(|| Arc::new(DirectOutbound::new("direct")));
            vec![("direct".to_string(), ob)]
        }
        Ok(PolicyTarget::Reject) => {
            let ob = guard
                .outbounds
                .get("reject")
                .cloned()
                .unwrap_or_else(|| Arc::new(RejectOutbound::new("reject")));
            vec![("reject".to_string(), ob)]
        }
        Ok(PolicyTarget::AutoFastest) | Ok(PolicyTarget::AutoRegion(_)) => {
            let canonical = PolicyTarget::parse(&decision.outbound)
                .map(|p| p.canonical_string())
                .unwrap_or_else(|_| decision.outbound.clone());
            guard
                .outbound_groups
                .get(&canonical)
                .map(|names| {
                    names
                        .iter()
                        .filter_map(|n| guard.outbounds.get(n).cloned().map(|ob| (n.clone(), ob)))
                        .collect()
                })
                .unwrap_or_default()
        }
        Ok(PolicyTarget::ExactNode(name)) => {
            // Fail-closed: never silently fall back to direct when an explicit node is missing.
            guard
                .outbounds
                .get(&name)
                .cloned()
                .map(|ob| vec![(name, ob)])
                .unwrap_or_default()
        }
        Err(_) => Vec::new(),
    };

    Some(ResolvedRoutePlan {
        query,
        resolved_target,
        policy_outbound: decision.outbound,
        rule_match: decision.matched_rule,
        candidates,
    })
}

/// Dial candidates in order (in-region failover for `auto:*`, single attempt for explicit node).
/// Strictly fail-closed: NEVER falls back to `direct` or cross-region nodes on failure.
pub(crate) async fn dial_candidates(
    candidates: &[(String, Arc<dyn Outbound>)],
    target: &TargetAddr,
) -> Result<(String, BoxedStream), OutboundError> {
    let mut last_err = None;
    for (name, outbound) in candidates {
        match outbound.connect(target).await {
            Ok(stream) => return Ok((name.clone(), stream)),
            Err(err) => {
                last_err = Some(err);
            }
        }
    }
    Err(last_err.unwrap_or_else(|| {
        OutboundError::HandshakeFailed("no available outbound candidate (fail-closed)".to_string())
    }))
}
