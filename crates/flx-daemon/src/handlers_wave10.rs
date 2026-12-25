//! Wave 10A real-usability RPC handlers:
//! - `nodes.remove` (safe node deletion with `"direct"` protection & fallback)
//! - `nodes.test_latency` (concurrent real TCP connect RTT probe via BootstrapResolver, Semaphore <= 16)
//! - `sysproxy.apply` (strict Human-only macOS/OS system proxy toggle with 0600 snapshot & dry-run)
//! - `traffic.stats` & `connections.list` (real-time throughput & bounded connection ring buffer)

use std::collections::HashSet;
use std::sync::atomic::Ordering;
use std::time::Instant;

use flx_core::cjson as json;
use flx_core::{
    MAX_PROBE_TIMEOUT_MS, MIN_PROBE_TIMEOUT_MS, OutboundProtocol, ProbeLatency,
    apply_probe_results_to_scorer, is_hard_info_placeholder_node, is_info_placeholder_node,
    is_reserved_outbound_name,
};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use serde_json::Value;

use crate::handlers::{err_env, parse_actor};
use crate::handlers_ops::parse_plane_context;
use crate::handlers_util::ok_connected;
use crate::latency::probe_nodes_latency_core_with_loopback;
use crate::runtime::DaemonRuntime;

pub(crate) async fn handle_nodes_remove(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let Some(name) = crate::handlers_util::param_str_strict(p, "name") else {
        return crate::handlers_util::invalid_arg_env(
            catalog,
            locale_pref,
            "nodes.remove",
            "name",
            "missing node name",
        );
    };
    let actor = parse_actor(p);
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return err_env(catalog, locale_pref, "nodes.remove", err),
    };
    let reason = crate::handlers_util::param_str(p, "reason").unwrap_or("nodes.remove");

    match rt
        .cp
        .remove_node_with_context(&actor, name, reason, &ctx)
        .await
    {
        Ok((state_version, fell_back_to_direct, selected_outbound)) => {
            rt.latency_cache.write().await.remove(name.trim());
            rt.probe_status_cache.write().await.remove(name.trim());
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
        .clamp(MIN_PROBE_TIMEOUT_MS, MAX_PROBE_TIMEOUT_MS);

    let filter: Option<HashSet<String>> = match p.get("names") {
        None | Some(Value::Null) => None,
        Some(Value::Array(arr)) => {
            let mut set = HashSet::with_capacity(arr.len());
            for item in arr {
                let Some(s) = item.as_str() else {
                    return crate::handlers_util::invalid_arg_env(
                        catalog,
                        locale_pref,
                        "nodes.test_latency",
                        "names",
                        "names[] entries must be strings",
                    );
                };
                set.insert(s.to_string());
            }
            Some(set)
        }
        Some(_) => {
            return crate::handlers_util::invalid_arg_env(
                catalog,
                locale_pref,
                "nodes.test_latency",
                "names",
                "names must be an array of strings",
            );
        }
    };

    let all_nodes = rt.list_nodes().await;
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
        ) && n.protocol.is_dialable()
            && !is_reserved_outbound_name(&n.name)
            && !is_info_placeholder_node(n)
    });
    let non_dialable_names: HashSet<String> = all_nodes
        .iter()
        .filter(|n| !n.protocol.is_dialable())
        .map(|n| n.name.clone())
        .collect();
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

    let (results, core_results) =
        probe_nodes_latency_core_with_loopback(targets, timeout_ms, rt.allow_loopback_sub_fetch())
            .await;
    apply_probe_results_to_scorer(&core_results, &rt.adaptive_scorer);

    {
        let mut cache = rt.latency_cache.write().await;
        let mut status_cache = rt.probe_status_cache.write().await;
        let mut failed = rt.failed_nodes.write().await;
        let mut ewma = rt.ewma.write().await;
        let now = Instant::now();
        for r in &results {
            if hard_info_names.contains(&r.name)
                || (filter.is_none() && has_real_proxy && info_node_names.contains(&r.name))
            {
                cache.remove(&r.name);
                status_cache.remove(&r.name);
                continue;
            }
            if is_reserved_outbound_name(&r.name) {
                cache.remove(&r.name);
                status_cache.remove(&r.name);
                continue;
            }
            let _ = ewma.record_probe_latency(&r.name, r.latency, now);
            match r.latency {
                ProbeLatency::ReachableMs(ms) => {
                    let rtt = u64::from(ms.get());
                    cache.insert(r.name.clone(), rtt);
                    status_cache.insert(r.name.clone(), ProbeLatency::ReachableMs(ms));
                    failed.remove(&r.name);
                }
                ProbeLatency::Timeout | ProbeLatency::Unreachable => {
                    cache.remove(&r.name);
                    status_cache.insert(r.name.clone(), r.latency);
                    failed.insert(r.name.clone());
                }
                ProbeLatency::Untested => {
                    cache.remove(&r.name);
                    status_cache.insert(r.name.clone(), ProbeLatency::Untested);
                }
            }
        }
    }
    let _ = rt.reconcile_mixed_routing().await;
    let probe_epoch = rt.probe_epoch.fetch_add(1, Ordering::Relaxed) + 1;

    let recommended_outbound = results
        .iter()
        .filter(|r| {
            r.reachable
                && r.rtt_ms.is_some_and(|ms| ms >= 1)
                && !is_reserved_outbound_name(&r.name)
                && !info_node_names.contains(&r.name)
                && !non_dialable_names.contains(&r.name)
        })
        .min_by_key(|r| r.rtt_ms.unwrap_or(u64::MAX))
        .map(|r| r.name.clone());

    let tested_count = results.len();
    let reachable_count = results.iter().filter(|r| r.reachable).count();
    let timeout_count = results
        .iter()
        .filter(|r| matches!(r.latency, ProbeLatency::Timeout))
        .count();
    let unreachable_count = results
        .iter()
        .filter(|r| matches!(r.latency, ProbeLatency::Unreachable))
        .count();
    let status_snap = rt.cp_status().await;
    let ver = status_snap.state_version;
    let selected_outbound_latency = rt
        .probe_status_cache
        .read()
        .await
        .get(&status_snap.selected_outbound)
        .copied()
        .unwrap_or(ProbeLatency::Untested);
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
            "timeout_count": timeout_count,
            "unreachable_count": unreachable_count,
            "skipped_info_count": skipped_info_count,
            "recommended_outbound": recommended_outbound,
            "selected_outbound_latency": selected_outbound_latency,
            "probe_epoch": probe_epoch,
        }),
    )
}

pub(crate) async fn handle_sysproxy_apply(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let reason = crate::handlers_util::param_str(p, "reason").unwrap_or("sysproxy apply");
    let (actor, ctx) = match crate::handlers_util::parse_strict_human_ctx(
        rt,
        catalog,
        locale_pref,
        p,
        ("sysproxy.apply", reason),
        "untrusted_external cannot toggle OS system proxy",
        "system proxy takeover is strictly human-only; AI actors are forbidden",
    )
    .await
    {
        Ok(v) => v,
        Err(env) => return env,
    };

    let Some(enable) = p.get("enable").and_then(Value::as_bool) else {
        return crate::handlers_util::invalid_arg_env(
            catalog,
            locale_pref,
            "sysproxy.apply",
            "enable",
            "missing boolean 'enable'",
        );
    };
    let service_name = crate::handlers_util::param_str(p, "service_name").map(String::from);

    let mixed_addr = rt.mixed.read().await.as_ref().map(|h| h.listen_addr);
    let outcome = match rt.apply_sysproxy(enable, mixed_addr, service_name) {
        Ok(o) => o,
        Err(err) => {
            return crate::handlers_util::invalid_arg_env(
                catalog,
                locale_pref,
                "sysproxy.apply",
                "sysproxy",
                &err.to_string(),
            );
        }
    };

    let detail = format!(
        "enable={},snapshot_exists={},dry_run={}",
        outcome.enabled, outcome.snapshot_exists, outcome.dry_run
    );
    match rt
        .audit_mutation(&actor, "sysproxy_apply", reason, detail, &ctx)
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

pub(crate) async fn handle_wave10_read(
    op: u8,
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
) -> ResponseEnvelope {
    let ver = rt.state_version().await;
    let (step, facts) = if op == 0 {
        let stats = rt.traffic_stats().await;
        (
            "traffic.stats",
            json!({
                "state_version": ver,
                "up_bps": stats.up_bps,
                "down_bps": stats.down_bps,
                "total_up_bytes": stats.total_up_bytes,
                "total_down_bytes": stats.total_down_bytes,
                "active_connections": stats.active_connections,
            }),
        )
    } else {
        let connections = rt.list_connections().await;
        let active_connections = connections.iter().filter(|c| c.active).count();
        (
            "connections.list",
            json!({
                "state_version": ver,
                "active_connections": active_connections,
                "connections": connections,
            }),
        )
    };
    ok_connected(catalog, locale_pref, step, ver, facts)
}
