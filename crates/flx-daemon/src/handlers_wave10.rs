//! Wave 10A real-usability RPC handlers:
//! - `sub.fetch` (real subscription URL fetch + multi-format import + SSRF/taint guard + redacted audit)
//! - `nodes.remove` (safe node deletion with `"direct"` protection & fallback)
//! - `nodes.test_latency` (concurrent real TCP connect RTT probe bounded by Semaphore <= 8)
//! - `sysproxy.apply` (strict Human-only macOS/OS system proxy toggle with 0600 snapshot & dry-run)
//! - `traffic.stats` & `connections.list` (real-time throughput & bounded connection ring buffer)

use std::collections::HashSet;

use flx_core::GuardrailError;
use flx_i18n::{LocaleCatalog, MessageKey, ResponseEnvelope, params};
use serde_json::{Value, json};

use crate::handlers::{err_env, ok_env, parse_actor};
use crate::handlers_ops::parse_plane_context;
use crate::latency::probe_nodes_latency;
use crate::runtime::DaemonRuntime;
use crate::sub_fetch::{fetch_subscription_body, validate_sub_url};
use crate::sub_parse::parse_subscription_body;

pub(crate) async fn handle_sub_fetch(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let Some(url) = p.get("url").and_then(Value::as_str) else {
        return err_env(
            catalog,
            locale_pref,
            "sub.fetch",
            GuardrailError::invalid_argument("url", "missing subscription url"),
        );
    };
    let actor = parse_actor(p);
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return err_env(catalog, locale_pref, "sub.fetch", err),
    };
    if ctx.trust.is_untrusted() {
        let err = rt
            .cp
            .reject_untrusted_action(&actor, "sub.fetch", "sub.fetch", "untrusted_external", &ctx)
            .await;
        return err_env(catalog, locale_pref, "sub.fetch", err);
    }

    let validated = match validate_sub_url(url, rt.allow_loopback_sub_fetch()) {
        Ok(v) => v,
        Err(err) => return err_env(catalog, locale_pref, "sub.fetch", err),
    };
    let group = p
        .get("group")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or_else(|| validated.host.clone());
    let timeout_secs = p
        .get("timeout_secs")
        .and_then(Value::as_u64)
        .unwrap_or(15)
        .clamp(1, 60);

    let (_host, body) =
        match fetch_subscription_body(url, timeout_secs, rt.allow_loopback_sub_fetch()).await {
            Ok(b) => b,
            Err(err) => return err_env(catalog, locale_pref, "sub.fetch", err),
        };
    let parsed = match parse_subscription_body(&body, &group) {
        Ok(res) => res,
        Err(err) => return err_env(catalog, locale_pref, "sub.fetch", err),
    };

    // Sanitized audit reason: NEVER persist full subscription URL, path, or query tokens.
    let audit_reason = format!("sub.fetch host={}", validated.host);
    let (imported_count, total_nodes) = match rt
        .cp
        .upsert_group_nodes_with_context(&actor, parsed.nodes, &audit_reason, &ctx)
        .await
    {
        Ok(counts) => counts,
        Err(err) => return err_env(catalog, locale_pref, "sub.fetch", err),
    };

    let audit_detail = format!(
        "host={},group={},imported={},skipped={},total={}",
        validated.host, group, imported_count, parsed.skipped_count, total_nodes
    );
    match rt
        .cp
        .record_audited_mutation(&actor, "sub_fetch", &audit_reason, audit_detail, &ctx)
        .await
    {
        Ok(state_version) => ok_env(
            catalog,
            locale_pref,
            "sub.fetch",
            json!({
                "group": group,
                "imported_count": imported_count,
                "skipped_count": parsed.skipped_count,
                "total_nodes": total_nodes,
                "warnings": parsed.warnings,
                "state_version": state_version,
            }),
            MessageKey::AuditNodeImported,
            params(&[("count", &imported_count.to_string())]),
        ),
        Err(err) => err_env(catalog, locale_pref, "sub.fetch", err),
    }
}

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
            ok_env(
                catalog,
                locale_pref,
                "nodes.remove",
                json!({
                    "state_version": state_version,
                    "removed": true,
                    "name": name.trim(),
                    "selected_outbound": selected_outbound,
                    "fell_back_to_direct": fell_back_to_direct,
                }),
                MessageKey::StatusConnected,
                params(&[("version", &state_version.to_string())]),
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
    let targets: Vec<_> = match filter {
        Some(ref set) => all_nodes
            .into_iter()
            .filter(|n| set.contains(&n.name))
            .collect(),
        None => all_nodes,
    };

    let results = probe_nodes_latency(targets, timeout_ms).await;

    {
        let mut cache = rt.latency_cache.write().await;
        let mut failed = rt.failed_nodes.write().await;
        for r in &results {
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

    let tested_count = results.len();
    let reachable_count = results.iter().filter(|r| r.reachable).count();
    let ver = rt.cp.status().await.state_version;
    ok_env(
        catalog,
        locale_pref,
        "nodes.test_latency",
        json!({
            "state_version": ver,
            "results": results,
            "tested_count": tested_count,
            "reachable_count": reachable_count,
        }),
        MessageKey::StatusConnected,
        params(&[("version", &ver.to_string())]),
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
        Ok(state_version) => ok_env(
            catalog,
            locale_pref,
            "sysproxy.apply",
            json!({
                "state_version": state_version,
                "sysproxy_enabled": outcome.enabled,
                "mixed_listen": outcome.mixed_listen,
                "active_services": outcome.active_services,
                "snapshot_exists": outcome.snapshot_exists,
                "dry_run": outcome.dry_run,
            }),
            MessageKey::StatusConnected,
            params(&[("version", &state_version.to_string())]),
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
    ok_env(
        catalog,
        locale_pref,
        "traffic.stats",
        json!({
            "state_version": ver,
            "up_bps": stats.up_bps,
            "down_bps": stats.down_bps,
            "total_up_bytes": stats.total_up_bytes,
            "total_down_bytes": stats.total_down_bytes,
            "active_connections": stats.active_connections,
        }),
        MessageKey::StatusConnected,
        params(&[("version", &ver.to_string())]),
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
    ok_env(
        catalog,
        locale_pref,
        "connections.list",
        json!({ "state_version": ver, "active_connections": active_connections, "connections": connections }),
        MessageKey::StatusConnected,
        params(&[("version", &ver.to_string())]),
    )
}
