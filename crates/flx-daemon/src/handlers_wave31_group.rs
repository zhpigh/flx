//! Wave 31A-Core Daemon RPC handlers for custom outbound exit groups (`group.*`)
//! and unified concurrent M:N active exit summary (`route.active_exits`).

use std::time::Instant;

use flx_core::cjson as json;
use flx_core::{BorrowedCircleSummary, MultiExitQuery, OutboundGroupSpec};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use serde_json::Value;

use crate::handlers::err_env;
use crate::handlers_util::{invalid_arg_env, ok_connected};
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
    let sv = rt.cp.status().await.state_version;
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

pub(crate) async fn handle_group_upsert(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let (actor, ctx) = match require_human_trusted(rt, "group.upsert", p).await {
        Ok(v) => v,
        Err(err) => return err_env(catalog, locale_pref, "group.upsert", err),
    };
    let dto: UpsertGroupDto = match parse_strict_params(p, false) {
        Ok(v) => v,
        Err(err) => return err_env(catalog, locale_pref, "group.upsert", err),
    };
    let spec = OutboundGroupSpec {
        group_id: dto.group_id,
        name: dto.name,
        enabled: dto.enabled,
        node_ids: dto.node_ids,
        strategy: dto.strategy,
        outage_policy: dto.outage_policy,
        bindings: dto.bindings,
    };
    let group = match rt.wave31.groups.write().await.upsert_group(spec) {
        Ok(v) => v,
        Err(err) => {
            return invalid_arg_env(
                catalog,
                locale_pref,
                "group.upsert",
                "group",
                &err.to_string(),
            );
        }
    };
    let detail = format!("group_id={},nodes={}", group.group_id, group.node_ids.len());
    audit_and_ok(
        rt,
        catalog,
        locale_pref,
        &actor,
        &ctx,
        "group_upsert",
        "group.upsert",
        detail,
        json!({ "group": group }),
    )
    .await
}

pub(crate) async fn handle_group_toggle(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let (actor, ctx) = match require_human_trusted(rt, "group.toggle", p).await {
        Ok(v) => v,
        Err(err) => return err_env(catalog, locale_pref, "group.toggle", err),
    };
    let dto: ToggleGroupDto = match parse_strict_params(p, false) {
        Ok(v) => v,
        Err(err) => return err_env(catalog, locale_pref, "group.toggle", err),
    };
    let group = match rt
        .wave31
        .groups
        .write()
        .await
        .toggle_group(&dto.group_id, dto.enabled)
    {
        Ok(v) => v,
        Err(err) => return err_env(catalog, locale_pref, "group.toggle", map_group_err(err)),
    };
    let detail = format!("group_id={},enabled={}", group.group_id, group.enabled);
    audit_and_ok(
        rt,
        catalog,
        locale_pref,
        &actor,
        &ctx,
        "group_toggle",
        "group.toggle",
        detail,
        json!({ "group": group }),
    )
    .await
}

pub(crate) async fn handle_group_delete(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let (actor, ctx) = match require_human_trusted(rt, "group.delete", p).await {
        Ok(v) => v,
        Err(err) => return err_env(catalog, locale_pref, "group.delete", err),
    };
    let dto: DeleteGroupDto = match parse_strict_params(p, false) {
        Ok(v) => v,
        Err(err) => return err_env(catalog, locale_pref, "group.delete", err),
    };
    // Global lock order: circles -> groups -> planner (deadlock-free).
    let (deleted, cleared_circles, removed_bindings) = {
        let mut circles = rt.wave31.circles.write().await;
        let mut groups = rt.wave31.groups.write().await;
        let mut planner = rt.wave31.planner.write().await;
        let deleted = match groups.delete_group(&dto.group_id) {
            Ok(v) => v,
            Err(err) => return err_env(catalog, locale_pref, "group.delete", map_group_err(err)),
        };
        let cleared = circles.clear_vpn_share_for_group(&deleted.group_id);
        let removed = planner.remove_bindings_for_group(&deleted.group_id);
        (deleted, cleared, removed)
    };
    let detail = format!(
        "group_id={},removed_bindings={removed_bindings},cleared_circles={}",
        deleted.group_id,
        cleared_circles.len()
    );
    audit_and_ok(
        rt,
        catalog,
        locale_pref,
        &actor,
        &ctx,
        "group_delete",
        "group.delete",
        detail,
        json!({
            "deleted_group": deleted,
            "removed_bindings": removed_bindings,
            "cleared_vpn_share_circles": cleared_circles
        }),
    )
    .await
}

pub(crate) async fn handle_group_select_pool(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let (actor, ctx) = match require_human_trusted(rt, "group.select_pool", p).await {
        Ok(v) => v,
        Err(err) => return err_env(catalog, locale_pref, "group.select_pool", err),
    };
    let dto: SelectPoolDto = match parse_strict_params(p, false) {
        Ok(v) => v,
        Err(err) => return err_env(catalog, locale_pref, "group.select_pool", err),
    };
    let pool = match rt.wave31.groups.write().await.select_ephemeral_pool(
        dto.node_ids,
        dto.strategy,
        dto.outage_policy,
        dto.enabled,
    ) {
        Ok(v) => v,
        Err(err) => {
            return invalid_arg_env(
                catalog,
                locale_pref,
                "group.select_pool",
                "node_ids",
                &err.to_string(),
            );
        }
    };
    let detail = format!(
        "pool_nodes={},enabled={}",
        pool.node_ids.len(),
        pool.enabled
    );
    audit_and_ok(
        rt,
        catalog,
        locale_pref,
        &actor,
        &ctx,
        "group_select_pool",
        "group.select_pool",
        detail,
        json!({ "group": pool }),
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
    let status = rt.cp.status().await;
    let nodes = rt.cp.list_nodes().await;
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
