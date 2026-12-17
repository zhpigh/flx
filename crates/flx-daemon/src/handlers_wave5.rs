//! Wave 5 Daemon RPC handlers:
//! - `heal.run`: One-click self-healing ladder + Captive Portal + PMTU + DNS heal
//! - `mesh.status` / `mesh.peers` / `mesh.expose`: Zero-config universal mesh + PortExposureAcl

use std::net::SocketAddr;
use std::time::Duration;

use flx_core::cjson as json;
use flx_core::{GuardrailError, OutboundProtocol, contains_forbidden_host_char};
use flx_heal::{HealRequest, HealState};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use serde_json::Value;

use crate::handlers_util::{err_env, ok_connected, parse_plane_context, parse_trusted_ctx};
use crate::handlers_wave6::{build_default_heal_candidates, parse_candidates_param};
use crate::runtime::DaemonRuntime;

const MAX_HEAL_TIMEOUT_MS: u64 = 15_000;
const MAX_HEAL_TOTAL_BUDGET_MS: u64 = 8_000;
const MAX_CUSTOM_HEAL_TOTAL_BUDGET_MS: u64 = 12_000;

pub(crate) async fn handle_heal_run(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let reason = crate::handlers_util::param_str(p, "reason").unwrap_or("heal run");
    let (actor, ctx) = match parse_trusted_ctx(
        rt,
        catalog,
        locale_pref,
        p,
        ("heal.run", reason),
        "untrusted_external cannot run self-heal or alter global kill switch state",
    )
    .await
    {
        Ok(v) => v,
        Err(env) => return env,
    };

    let Some(target) = crate::handlers_util::param_str_strict(p, "target") else {
        return crate::handlers_util::invalid_arg_env(
            catalog,
            locale_pref,
            "heal.run",
            "target",
            "missing target host:port or URL",
        );
    };
    if contains_forbidden_host_char(target) {
        return crate::handlers_util::invalid_arg_env(
            catalog,
            locale_pref,
            "heal.run",
            "target",
            "target contains forbidden control, whitespace, or invisible Unicode characters",
        );
    }

    let timeout_ms = p
        .get("timeout_ms")
        .and_then(Value::as_u64)
        .unwrap_or(1500)
        .clamp(50, MAX_HEAL_TIMEOUT_MS);
    let min_kbps = p
        .get("min_throughput_kbps")
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
        .unwrap_or(100);

    let custom_candidates = match parse_candidates_param(p) {
        Ok(c) => c,
        Err(err) => return err_env(catalog, locale_pref, "heal.run", err),
    };
    let used_custom_candidates = !custom_candidates.is_empty();
    let profile_node_names: Vec<String> = rt
        .cp
        .list_nodes()
        .await
        .into_iter()
        .filter(|n| {
            !matches!(
                n.protocol,
                OutboundProtocol::Direct | OutboundProtocol::Reject
            )
        })
        .map(|n| n.name)
        .collect();
    let candidates = if used_custom_candidates {
        custom_candidates
    } else {
        build_default_heal_candidates(rt, target).await
    };

    let mut req = HealRequest::simple(target, candidates);
    req.probe_timeout = Duration::from_millis(timeout_ms);
    req.min_throughput_kbps = min_kbps;
    let total_budget_ms = if used_custom_candidates {
        timeout_ms
            .saturating_mul(4)
            .clamp(1_500, MAX_CUSTOM_HEAL_TOTAL_BUDGET_MS)
    } else {
        timeout_ms
            .saturating_mul(4)
            .clamp(1_500, MAX_HEAL_TOTAL_BUDGET_MS)
    };
    req.total_budget = Some(Duration::from_millis(total_budget_ms));

    if let Some(addr_str) = crate::handlers_util::param_str(p, "captive_portal_probe_addr")
        && let Ok(sa) = addr_str.parse::<SocketAddr>()
    {
        let host = crate::handlers_util::param_str(p, "captive_portal_probe_host")
            .unwrap_or("connectivitycheck.gstatic.com")
            .to_string();
        req.captive_portal_probe = Some((sa, host));
    }
    if let Some(pmtu_str) = crate::handlers_util::param_str(p, "pmtu_probe_addr")
        && let Ok(sa) = pmtu_str.parse::<SocketAddr>()
    {
        let init_mtu = p
            .get("initial_mtu")
            .and_then(Value::as_u64)
            .and_then(|v| u16::try_from(v).ok())
            .unwrap_or(1420);
        req.pmtu_probe = Some((sa, init_mtu));
    }

    let report = {
        let mut engine = rt.heal.write().await;
        engine.run_heal(&req, Some(&rt.kill_switch)).await
    };

    // Feed real profile-node heal outcomes back into AdaptiveNodeScorer so future auto:fastest
    // and heal.run rankings self-evolve (never feed caller-injected custom candidates).
    if !used_custom_candidates {
        for attempt in &report.attempts {
            if profile_node_names.contains(&attempt.candidate) {
                if attempt.ok {
                    rt.adaptive_scorer
                        .record_success(&attempt.candidate, u64::from(attempt.rtt_ms.unwrap_or(1)));
                } else {
                    rt.adaptive_scorer.record_failure(&attempt.candidate);
                }
            }
        }
    }

    // P1-1 / L-008: Only update global Kill Switch health via authoritative ControlPlane audit
    // when healing verified a configured profile node (NEVER via caller-injected custom candidates).
    let winner_is_profile_node = !used_custom_candidates
        && report
            .winning_candidate
            .as_ref()
            .is_some_and(|w| profile_node_names.contains(w));
    if report.state == HealState::HealthyVerified
        && winner_is_profile_node
        && !rt.kill_switch.status().tunnel_healthy
    {
        match rt
            .cp
            .set_kill_switch_with_context(&actor, None, Some(true), reason, &ctx)
            .await
        {
            Ok((_ver, effective_armed)) => {
                rt.kill_switch.set_armed(effective_armed);
                rt.kill_switch.set_tunnel_healthy(true);
            }
            Err(err) => return err_env(catalog, locale_pref, "heal.run", err),
        }
    }

    let st = rt.cp.status().await;

    ok_connected(
        catalog,
        locale_pref,
        "heal.run",
        st.state_version,
        json!({
            "state_version": st.state_version,
            "report": report,
        }),
    )
}

pub(crate) async fn handle_heal_status(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    if let Err(err) = parse_plane_context(p) {
        return err_env(catalog, locale_pref, "heal.status", err);
    }
    let st = rt.cp.status().await;
    let nodes = rt.cp.list_nodes().await;
    let subscription_health = rt
        .adaptive_scorer
        .summarize_subscription_health_with_registry(&nodes, &rt.cp.dialer_registry());
    let dns_health = rt.dns.watchdog_snapshot();
    let conflict_report = crate::handlers_wave22_diag::compute_conflict_report(rt).await;
    ok_connected(
        catalog,
        locale_pref,
        "heal.status",
        st.state_version,
        json!({
            "state_version": st.state_version,
            "dns_health": dns_health,
            "quarantined_count": subscription_health.quarantined_count,
            "circuit_open_count": subscription_health.circuit_open_count,
            "healthy_count": subscription_health.healthy_count,
            "subscription_health": subscription_health,
            "conflict_summary": conflict_report.summary,
            "kill_switch": rt.kill_switch.status(),
        }),
    )
}

pub(crate) async fn handle_mesh_status(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
) -> ResponseEnvelope {
    let st = rt.cp.status().await;
    let mesh = rt.mesh.read().await.status_snapshot();
    ok_connected(
        catalog,
        locale_pref,
        "mesh.status",
        st.state_version,
        json!({
            "state_version": st.state_version,
            "mesh": mesh,
        }),
    )
}

pub(crate) async fn handle_mesh_peers(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
) -> ResponseEnvelope {
    let st = rt.cp.status().await;
    let (peers, trusted_peers, pending_pair_count) = {
        let mesh = rt.mesh.read().await;
        (
            mesh.list_peers(),
            mesh.sovereign.list_trusted(),
            mesh.sovereign.list_pending().len(),
        )
    };
    ok_connected(
        catalog,
        locale_pref,
        "mesh.peers",
        st.state_version,
        json!({
            "state_version": st.state_version,
            "peers": peers,
            "trusted_peers": trusted_peers,
            "pending_pair_count": pending_pair_count,
        }),
    )
}

pub(crate) async fn handle_mesh_expose(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let reason = crate::handlers_util::param_str(p, "reason").unwrap_or("mesh port expose");
    let (actor, ctx) = match parse_trusted_ctx(
        rt,
        catalog,
        locale_pref,
        p,
        ("mesh.expose", reason),
        "untrusted_external cannot expose local ports on mesh",
    )
    .await
    {
        Ok(v) => v,
        Err(env) => return env,
    };

    let Some(port) = p
        .get("port")
        .and_then(Value::as_u64)
        .and_then(|v| u16::try_from(v).ok())
        .filter(|&v| v > 0)
    else {
        return crate::handlers_util::invalid_arg_env(
            catalog,
            locale_pref,
            "mesh.expose",
            "port",
            "port must be 1..=65535",
        );
    };

    let allow_high_risk = p
        .get("allow_high_risk")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if allow_high_risk && actor.is_ai() {
        return crate::handlers_util::reject_untrusted_env(
            rt,
            catalog,
            locale_pref,
            &actor,
            ("mesh.expose", reason),
            "AI actor cannot override PortExposureAcl high-risk port denial",
            &ctx,
        )
        .await;
    }

    let allowed_peers: Vec<String> = match p.get("allowed_peers") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(arr)) => {
            let mut peers = Vec::with_capacity(arr.len());
            for item in arr {
                let Some(peer_id) = item
                    .as_str()
                    .filter(|s| !s.is_empty() && s.trim() == *s && flx_core::is_valid_peer_id(s))
                else {
                    return crate::handlers_util::invalid_arg_env(
                        catalog,
                        locale_pref,
                        "mesh.expose",
                        "allowed_peers",
                        "allowed_peers entries must be valid non-blank peer_id slugs",
                    );
                };
                peers.push(peer_id.to_string());
            }
            peers
        }
        Some(_) => {
            return crate::handlers_util::invalid_arg_env(
                catalog,
                locale_pref,
                "mesh.expose",
                "allowed_peers",
                "allowed_peers must be an array of peer_id strings",
            );
        }
    };
    let label = crate::handlers_util::param_str(p, "label")
        .unwrap_or("mesh-service")
        .to_string();

    let rule = {
        let mut mesh = rt.mesh.write().await;
        match mesh.expose_port(port, allowed_peers, label, allow_high_risk) {
            Ok(r) => r,
            Err(e) => {
                return err_env(
                    catalog,
                    locale_pref,
                    "mesh.expose",
                    GuardrailError::tainted("mesh.expose", &e.to_string()),
                );
            }
        }
    };

    match rt
        .cp
        .record_audited_mutation(
            &actor,
            "mesh_expose",
            reason,
            format!("port={port},peers={}", rule.allowed_peers.len()),
            &ctx,
        )
        .await
    {
        Ok(state_version) => ok_connected(
            catalog,
            locale_pref,
            "mesh.expose",
            state_version,
            json!({
                "state_version": state_version,
                "exposed": rule,
            }),
        ),
        Err(err) => err_env(catalog, locale_pref, "mesh.expose", err),
    }
}
