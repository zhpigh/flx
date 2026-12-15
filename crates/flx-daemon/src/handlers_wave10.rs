//! Wave 10A real-usability RPC handlers:
//! - `nodes.remove` (safe node deletion with `"direct"` protection & fallback)
//! - `nodes.test_latency` (concurrent real TCP connect RTT probe via BootstrapResolver, Semaphore <= 16)
//! - `sysproxy.apply` (strict Human-only macOS/OS system proxy toggle with 0600 snapshot & dry-run)
//! - `traffic.stats` & `connections.list` (real-time throughput & bounded connection ring buffer)

use std::collections::HashSet;

use flx_core::{
    GuardrailError, OutboundProtocol, is_hard_info_placeholder_node, is_info_placeholder_node,
    is_reserved_outbound_name,
};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use flx_proto::BootstrapResolver;
use serde_json::{Value, json};

use crate::handlers::{err_env, parse_actor};
use crate::handlers_ops::parse_plane_context;
use crate::handlers_util::ok_connected;
use crate::latency::probe_nodes_latency_with_resolver;
use crate::runtime::DaemonRuntime;

pub(crate) async fn handle_nodes_remove(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let Some(name) = p.get("name").and_then(Value::as_str) else {
        return err_env(
            catalog,
            locale_pref,
            "nodes.remove",
            GuardrailError::invalid_argument("name", "missing node name"),
        );
    };
    let actor = parse_actor(p);
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return err_env(catalog, locale_pref, "nodes.remove", err),
    };
    let reason = p
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or("nodes.remove");

    match rt
        .cp
        .remove_node_with_context(&actor, name, reason, &ctx)
        .await
    {
        Ok((state_version, fell_back_to_direct, selected_outbound)) => {
            rt.latency_cache.write().await.remove(name.trim());
            rt.failed_nodes.write().await.remove(name.trim());
            rt.adaptive_scorer.remove_node(name.trim());
            ok_connected(
                catalog,
                locale_pref,
                "nodes.remove",
                state_version,
                json!({
                    "state_version": state_version,
                    "removed": true,
                    "name": name.trim(),
                    "selected_outbound": selected_outbound,
                    "fell_back_to_direct": fell_back_to_direct,
                }),
            )
        }
        Err(err) => err_env(catalog, locale_pref, "nodes.remove", err),
    }
}

pub(crate) async fn handle_nodes_test_latency(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let timeout_ms = p
        .get("timeout_ms")
        .and_then(Value::as_u64)
        .unwrap_or(2500)
        .clamp(200, 5000);

    let filter: Option<HashSet<String>> = match p.get("names") {
        None | Some(Value::Null) => None,
        Some(Value::Array(arr)) => {
            let mut set = HashSet::with_capacity(arr.len());
            for item in arr {
                let Some(s) = item.as_str() else {
                    return err_env(
                        catalog,
                        locale_pref,
                        "nodes.test_latency",
                        GuardrailError::invalid_argument(
                            "names",
                            "names[] entries must be strings",
                        ),
                    );
                };
                set.insert(s.to_string());
            }
            Some(set)
        }
        Some(_) => {
            return err_env(
                catalog,
                locale_pref,
                "nodes.test_latency",
                GuardrailError::invalid_argument("names", "names must be an array of strings"),
            );
        }
    };

    let all_nodes = rt.cp.list_nodes().await;
    let info_node_names: HashSet<String> = all_nodes
        .iter()
        .filter(|n| is_info_placeholder_node(n))
        .map(|n| n.name.clone())
        .collect();
    let hard_info_names: HashSet<String> = all_nodes
        .iter()
        .filter(|n| is_hard_info_placeholder_node(n))
        .map(|n| n.name.clone())
        .collect();
    let has_real_proxy = all_nodes.iter().any(|n| {
        !matches!(
            n.protocol,
            OutboundProtocol::Direct | OutboundProtocol::Reject
        ) && !is_reserved_outbound_name(&n.name)
            && !is_info_placeholder_node(n)
    });
    let mut skipped_info_count = 0usize;
    let targets: Vec<_> = match filter {
        Some(ref set) => all_nodes
            .into_iter()
            .filter(|n| set.contains(&n.name))
            .collect(),
        None => all_nodes
            .into_iter()
            .filter(|n| {
                let skip = hard_info_names.contains(&n.name)
                    || (has_real_proxy && info_node_names.contains(&n.name));
                if skip {
                    skipped_info_count += 1;
                    false
                } else {
                    true
                }
            })
            .collect(),
    };

    let results =
        probe_nodes_latency_with_resolver(targets, timeout_ms, BootstrapResolver::global()).await;

    {
        let mut cache = rt.latency_cache.write().await;
        let mut failed = rt.failed_nodes.write().await;
        for r in &results {
            if hard_info_names.contains(&r.name)
                || (has_real_proxy && info_node_names.contains(&r.name))
            {
                cache.remove(&r.name);
                continue;
            }
            if let Some(rtt) = r.rtt_ms {
                cache.insert(r.name.clone(), rtt);
                failed.remove(&r.name);
                rt.adaptive_scorer.record_success(&r.name, rtt);
            } else {
                cache.remove(&r.name);
                failed.insert(r.name.clone());
                rt.adaptive_scorer.record_failure(&r.name);
            }
        }
    }
    let _ = rt.reconcile_mixed_routing().await;

    let recommended_outbound = results
        .iter()
        .filter(|r| {
            r.reachable
                && r.rtt_ms.is_some()
                && !is_reserved_outbound_name(&r.name)
                && !info_node_names.contains(&r.name)
        })
        .min_by_key(|r| r.rtt_ms.unwrap_or(u64::MAX))
        .map(|r| r.name.clone());

    let tested_count = results.len();
    let reachable_count = results.iter().filter(|r| r.reachable).count();
    let ver = rt.cp.status().await.state_version;
    ok_connected(
        catalog,
        locale_pref,
        "nodes.test_latency",
        ver,
        json!({
            "state_version": ver,
            "results": results,
            "tested_count": tested_count,
            "reachable_count": reachable_count,
            "skipped_info_count": skipped_info_count,
            "recommended_outbound": recommended_outbound,
        }),
    )
}

pub(crate) async fn handle_sysproxy_apply(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return err_env(catalog, locale_pref, "sysproxy.apply", err),
    };
    let actor = parse_actor(p);
    let reason = p
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or("sysproxy apply");

    if ctx.trust.is_untrusted() {
        let err = rt
            .cp
            .reject_untrusted_action(
                &actor,
                "sysproxy.apply",
                reason,
                "untrusted_external cannot toggle OS system proxy",
                &ctx,
            )
            .await;
        return err_env(catalog, locale_pref, "sysproxy.apply", err);
    }

    // Strict Human-only check: AI actors or non-"human" actor_kind MUST be rejected with UNAUTHORIZED.
    let explicit_non_human = p
        .get("actor_kind")
        .is_some_and(|v| v.as_str().is_none_or(|s| !s.eq_ignore_ascii_case("human")));
    if !actor.is_human() || explicit_non_human {
        return err_env(
            catalog,
            locale_pref,
            "sysproxy.apply",
            GuardrailError::unauthorized(
                "sysproxy.apply",
                "system proxy takeover is strictly human-only; AI actors are forbidden",
            ),
        );
    }

    let Some(enable) = p.get("enable").and_then(Value::as_bool) else {
        return err_env(
            catalog,
            locale_pref,
            "sysproxy.apply",
            GuardrailError::invalid_argument("enable", "missing boolean 'enable'"),
        );
    };
    let service_name = p
        .get("service_name")
        .and_then(Value::as_str)
        .map(String::from);

    let mixed_addr = rt.mixed.read().await.as_ref().map(|h| h.listen_addr);
    let outcome = match rt.apply_sysproxy(enable, mixed_addr, service_name) {
        Ok(o) => o,
        Err(err) => {
            return err_env(
                catalog,
                locale_pref,
                "sysproxy.apply",
                GuardrailError::invalid_argument("sysproxy", &err.to_string()),
            );
        }
    };

    let detail = format!(
        "enable={},snapshot_exists={},dry_run={}",
        outcome.enabled, outcome.snapshot_exists, outcome.dry_run
    );
    match rt
        .cp
        .record_audited_mutation(&actor, "sysproxy_apply", reason, detail, &ctx)
        .await
    {
        Ok(state_version) => ok_connected(
            catalog,
            locale_pref,
            "sysproxy.apply",
            state_version,
            json!({
                "state_version": state_version,
                "sysproxy_enabled": outcome.enabled,
                "mixed_listen": outcome.mixed_listen,
                "active_services": outcome.active_services,
                "snapshot_exists": outcome.snapshot_exists,
                "dry_run": outcome.dry_run,
            }),
        ),
        Err(err) => err_env(catalog, locale_pref, "sysproxy.apply", err),
    }
}

pub(crate) async fn handle_traffic_stats(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
) -> ResponseEnvelope {
    let ver = rt.cp.status().await.state_version;
    let stats = rt.traffic_stats().await;
    ok_connected(
        catalog,
        locale_pref,
        "traffic.stats",
        ver,
        json!({
            "state_version": ver,
            "up_bps": stats.up_bps,
            "down_bps": stats.down_bps,
            "total_up_bytes": stats.total_up_bytes,
            "total_down_bytes": stats.total_down_bytes,
            "active_connections": stats.active_connections,
        }),
    )
}

pub(crate) async fn handle_connections_list(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
) -> ResponseEnvelope {
    let ver = rt.cp.status().await.state_version;
    let connections = rt.list_connections().await;
    let active_connections = connections.iter().filter(|c| c.active).count();
    ok_connected(
        catalog,
        locale_pref,
        "connections.list",
        ver,
        json!({ "state_version": ver, "active_connections": active_connections, "connections": connections }),
    )
}
