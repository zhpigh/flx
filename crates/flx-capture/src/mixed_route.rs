//! Route resolution and strict anti-drift failover dialing for `MixedInbound`.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Instant;

use flx_core::outbound::{BoxedStream, DirectOutbound, RejectOutbound};
use flx_core::{
    AdaptiveNodeScorer, MAX_AUTO_FAILOVER_HOPS, Outbound, OutboundError, OutboundProtocol,
    PolicyTarget, RouteQuery, TargetAddr,
};
use tokio::sync::RwLock;

use crate::killswitch::{KillSwitch, KillSwitchDecision};
use crate::mixed::MixedRoutingState;

pub(crate) struct ResolvedRoutePlan {
    pub query: RouteQuery,
    pub resolved_target: TargetAddr,
    pub policy_outbound: String,
    pub rule_match: String,
    pub is_auto_group: bool,
    pub adaptive_scorer: Option<Arc<AdaptiveNodeScorer>>,
    pub candidates: Vec<(String, Arc<dyn Outbound>)>,
}

pub(crate) async fn resolve_route_plan(
    state: &RwLock<MixedRoutingState>,
    kill_switch: &KillSwitch,
    peer_addr: SocketAddr,
    target: &TargetAddr,
    sniffed_domain: Option<String>,
    http_path: Option<String>,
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
            if let IpAddr::V4(v4) = sa.ip()
                && let Some(fake_dom) = guard
                    .dns_engine
                    .reverse_lookup_fake_ip(v4)
                    .or_else(|| guard.fake_ip_pool.lookup_domain(v4).map(str::to_string))
            {
                domain = Some(fake_dom.clone());
                resolved_target = TargetAddr::Domain(fake_dom, sa.port());
            } else {
                ip = Some(sa.ip());
            }
        }
        TargetAddr::Domain(host, port) => {
            if let Ok(parsed_ip) = host.parse::<IpAddr>() {
                if let IpAddr::V4(v4) = parsed_ip
                    && let Some(fake_dom) = guard
                        .dns_engine
                        .reverse_lookup_fake_ip(v4)
                        .or_else(|| guard.fake_ip_pool.lookup_domain(v4).map(str::to_string))
                {
                    domain = Some(fake_dom.clone());
                    resolved_target = TargetAddr::Domain(fake_dom, *port);
                } else {
                    ip = Some(parsed_ip);
                }
            } else {
                if domain.is_none() {
                    domain = Some(host.clone());
                }
                if let Some((private_ip, _)) = guard.dns_engine.lookup_private_record(host) {
                    ip = Some(private_ip);
                    resolved_target = TargetAddr::Socket(SocketAddr::new(private_ip, *port));
                }
            }
        }
    }

    let target_port = match target {
        TargetAddr::Socket(sa) => Some(sa.port()),
        TargetAddr::Domain(_, port) => Some(*port),
    };
    let mut query = RouteQuery::new(domain, ip).with_endpoint(target_port, http_path);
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

    let parsed_policy = PolicyTarget::parse(&decision.outbound);
    let is_auto_group = matches!(
        parsed_policy,
        Ok(PolicyTarget::AutoFastest | PolicyTarget::AutoRegion(_))
    );
    let adaptive_scorer = guard.adaptive_scorer.clone();

    let candidates = match parsed_policy {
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
                    let ordered = match &adaptive_scorer {
                        Some(scorer) => {
                            scorer.rank_runnable_candidates(names, &guard.latency_cache)
                        }
                        None => names.clone(),
                    };
                    ordered
                        .into_iter()
                        .filter_map(|n| guard.outbounds.get(&n).cloned().map(|ob| (n, ob)))
                        .take(MAX_AUTO_FAILOVER_HOPS)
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
        is_auto_group,
        adaptive_scorer,
        candidates,
    })
}

/// Dial candidates in order (up to 3-hop in-region adaptive failover for `auto:*`, single attempt
/// for explicit node). Strictly fail-closed: NEVER falls back to `direct` or cross-region nodes.
pub(crate) async fn dial_candidates(
    plan: &ResolvedRoutePlan,
) -> Result<(String, String, BoxedStream), OutboundError> {
    let mut last_err = None;
    for (name, outbound) in &plan.candidates {
        let is_proxy = !matches!(
            outbound.protocol(),
            OutboundProtocol::Direct | OutboundProtocol::Reject
        );
        if plan.is_auto_group
            && is_proxy
            && let Some(ref scorer) = plan.adaptive_scorer
            && !scorer.try_begin_attempt(name)
        {
            continue;
        }
        let started = Instant::now();
        match outbound.connect(&plan.resolved_target).await {
            Ok(stream) => {
                if is_proxy && let Some(ref scorer) = plan.adaptive_scorer {
                    scorer.record_success(name, started.elapsed().as_millis() as u64);
                }
                return Ok((
                    name.clone(),
                    outbound.protocol().as_str().to_string(),
                    stream,
                ));
            }
            Err(err) => {
                if is_proxy && let Some(ref scorer) = plan.adaptive_scorer {
                    scorer.record_failure(name);
                }
                last_err = Some(err);
                if !plan.is_auto_group {
                    break;
                }
            }
        }
    }
    Err(last_err.unwrap_or_else(|| {
        OutboundError::HandshakeFailed("no available outbound candidate (fail-closed)".to_string())
    }))
}
