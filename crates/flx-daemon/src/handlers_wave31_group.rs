//! Wave 31A-Core Daemon RPC handlers for custom outbound exit groups (`group.*`)
//! and unified concurrent M:N active exit summary (`route.active_exits`).

use std::time::Instant;

use flx_core::cjson as json;
use flx_core::{BorrowedCircleSummary, GuardrailError, MultiExitQuery, OutboundGroupSpec};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use serde_json::Value;

use crate::handlers::err_env;
use crate::handlers_util::ok_connected;
use crate::handlers_wave18_pair::require_human_trusted;
use crate::handlers_wave31_circle_group::dto::{
    ActiveExitsDto, DeleteGroupDto, EmptyDto, SelectPoolDto, ToggleGroupDto, UpsertGroupDto,
    audit_and_ok, check_trusted_read, map_group_err, parse_strict_params,
    validate_active_exits_query,
};
use crate::runtime::DaemonRuntime;

pub(crate) async fn handle_group_list(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    if let Some(env) = check_trusted_read(rt, catalog, locale_pref, "group.list", p).await {
        return env;
    }
    if let Err(err) = parse_strict_params::<EmptyDto>(p, true) {
        return err_env(catalog, locale_pref, "group.list", err);
    }
    let sv = rt.state_version().await;
    let groups = rt.wave31.groups.read().await.list_groups();
    let bindings = rt.wave31.planner.read().await.list_bindings();
    ok_connected(
        catalog,
        locale_pref,
        "group.list",
        sv,
        json!({ "state_version": sv, "groups": groups, "bindings": bindings }),
    )
}

/// Unified single-state-machine human-only write handler for `group.upsert` (0),
/// `group.toggle` (1), `group.delete` (2), and `group.select_pool` (3).
pub(crate) async fn handle_group_write(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    op: u8,
    p: &Value,
) -> ResponseEnvelope {
    let (step, action) = match op {
        0 => ("group.upsert", "group_upsert"),
        1 => ("group.toggle", "group_toggle"),
        2 => ("group.delete", "group_delete"),
        _ => ("group.select_pool", "group_select_pool"),
    };
    let (actor, ctx) = match require_human_trusted(rt, step, p).await {
        Ok(v) => v,
        Err(err) => return err_env(catalog, locale_pref, step, err),
    };
    let res: Result<(String, Value), GuardrailError> = match op {
        0 => match parse_strict_params::<UpsertGroupDto>(p, false) {
            Ok(dto) => {
                let spec = OutboundGroupSpec {
                    group_id: dto.group_id,
                    name: dto.name,
                    enabled: dto.enabled,
                    node_ids: dto.node_ids,
                    strategy: dto.strategy,
                    outage_policy: dto.outage_policy,
                    bindings: dto.bindings,
                };
                rt.wave31
                    .groups
                    .write()
                    .await
                    .upsert_group(spec)
                    .map_err(|e| GuardrailError::invalid_argument("group", &e.to_string()))
                    .map(|g| {
                        let d = format!("group_id={},nodes={}", g.group_id, g.node_ids.len());
                        (d, json!({ "group": g }))
                    })
            }
            Err(e) => Err(e),
        },
        1 => match parse_strict_params::<ToggleGroupDto>(p, false) {
            Ok(dto) => rt
                .wave31
                .groups
                .write()
                .await
                .toggle_group(&dto.group_id, dto.enabled)
                .map_err(map_group_err)
                .map(|g| {
                    let d = format!("group_id={},enabled={}", g.group_id, g.enabled);
                    (d, json!({ "group": g }))
                }),
            Err(e) => Err(e),
        },
        2 => match parse_strict_params::<DeleteGroupDto>(p, false) {
            Ok(dto) => {
                // Global lock order: circles -> groups -> planner (deadlock-free).
                let mut circles = rt.wave31.circles.write().await;
                let mut groups = rt.wave31.groups.write().await;
                let mut planner = rt.wave31.planner.write().await;
                groups
                    .delete_group(&dto.group_id)
                    .map_err(map_group_err)
                    .map(|deleted| {
                        let cleared = circles.clear_vpn_share_for_group(&deleted.group_id);
                        let removed = planner.remove_bindings_for_group(&deleted.group_id);
                        let d = format!(
                            "group_id={},removed_bindings={removed},cleared_circles={}",
                            deleted.group_id,
                            cleared.len()
                        );
                        let f = json!({
                            "deleted_group": deleted,
                            "removed_bindings": removed,
                            "cleared_vpn_share_circles": cleared,
                        });
                        (d, f)
                    })
            }
            Err(e) => Err(e),
        },
        _ => match parse_strict_params::<SelectPoolDto>(p, false) {
            Ok(dto) => rt
                .wave31
                .groups
                .write()
                .await
                .select_ephemeral_pool(dto.node_ids, dto.strategy, dto.outage_policy, dto.enabled)
                .map_err(|e| GuardrailError::invalid_argument("node_ids", &e.to_string()))
                .map(|pool| {
                    let d = format!(
                        "pool_nodes={},enabled={}",
                        pool.node_ids.len(),
                        pool.enabled
                    );
                    (d, json!({ "group": pool }))
                }),
            Err(e) => Err(e),
        },
    };
    let (detail, facts) = match res {
        Ok(v) => v,
        Err(err) => return err_env(catalog, locale_pref, step, err),
    };
    audit_and_ok(
        rt,
        catalog,
        locale_pref,
        &actor,
        &ctx,
        action,
        step,
        detail,
        facts,
    )
    .await
}

pub(crate) async fn handle_route_active_exits(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    if let Some(env) = check_trusted_read(rt, catalog, locale_pref, "route.active_exits", p).await {
        return env;
    }
    let dto: ActiveExitsDto = match parse_strict_params(p, true) {
        Ok(v) => v,
        Err(err) => return err_env(catalog, locale_pref, "route.active_exits", err),
    };
    if let Some(ref q) = dto.query
        && let Err(err) = validate_active_exits_query(q)
    {
        return err_env(catalog, locale_pref, "route.active_exits", err);
    }
    let status = rt.cp_status().await;
    let nodes = rt.list_nodes().await;
    let latency_cache = rt.latency_cache.read().await.clone();
    let now = Instant::now();
    // Global lock order: circles -> groups -> planner.
    let circles = rt.wave31.circles.read().await;
    let groups = rt.wave31.groups.read().await;
    let planner = rt.wave31.planner.read().await;
    let borrowed: Vec<BorrowedCircleSummary> = circles
        .list_circles()
        .into_iter()
        .filter(|c| c.enabled)
        .filter_map(|c| {
            let gid = c.vpn_share_policy.target_group_id()?.to_string();
            groups.get_group(&gid).filter(|g| g.enabled)?;
            Some(BorrowedCircleSummary {
                circle_id: c.circle_id,
                display_name: c.display_name,
                share_mode: c.vpn_share_policy.mode_str().to_string(),
                target_group_id: gid,
                exposes_subscription_secrets: c.vpn_share_policy.exposes_subscription_secrets(),
            })
        })
        .collect();
    let summary =
        planner.build_active_exit_summary_at(&groups, &rt.adaptive_scorer, &nodes, borrowed, now);
    let decision = dto.query.as_ref().map(|q| {
        let mut iso = circles.build_isolation_context(
            q.src_circle.as_deref(),
            q.src_peer.as_deref(),
            q.dst_circle.as_deref(),
            q.dst_peer.as_deref(),
            q.dst_port,
        );
        if let Some(ref gid) = iso.vpn_share_target_group
            && !groups.get_group(gid).is_some_and(|g| g.enabled)
        {
            iso.vpn_share_target_group = None;
            iso.vpn_share_denied_reason = Some("vpn_share_target_group_unavailable".to_string());
        }
        let query = MultiExitQuery {
            app_process: q.app_process.clone(),
            domain: q.domain.clone(),
            api_path: q.api_path.clone(),
            dst_port: q.dst_port,
            client_plane: q.client_plane,
            ai_actor: q.ai_actor,
            src_circle: q.src_circle.clone(),
            dst_circle: q.dst_circle.clone(),
            flow_key: q.flow_key.clone(),
            isolation: Some(iso),
        };
        planner.evaluate_at(
            &query,
            &groups,
            &rt.adaptive_scorer,
            &nodes,
            &latency_cache,
            Some(status.selected_outbound.as_str()),
            now,
        )
    });
    ok_connected(
        catalog,
        locale_pref,
        "route.active_exits",
        status.state_version,
        json!({
            "state_version": status.state_version,
            "active_exit_summary": summary,
            "decision": decision,
        }),
    )
}
