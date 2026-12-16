//! Wave 31A-Core Daemon RPC handlers for custom outbound exit groups (`group.*`)
//! and unified concurrent M:N active exit summary (`route.active_exits`).

use std::time::Instant;

use flx_core::{
    BorrowedCircleSummary, GuardrailError, MultiExitQuery, OutagePolicy, OutboundGroupSpec,
    OutboundGroupStrategy,
};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::handlers::err_env;
use crate::handlers_ops::parse_plane_context;
use crate::handlers_util::{invalid_arg_env, ok_connected};
use crate::handlers_wave18_pair::require_human_trusted;
use crate::handlers_wave31_circle_group::{EmptyDto, audit_and_ok, parse_strict_params};
use crate::runtime::DaemonRuntime;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct UpsertGroupDto {
    group_id: String,
    name: String,
    #[serde(default = "default_true")]
    enabled: bool,
    node_ids: Vec<String>,
    #[serde(default)]
    strategy: OutboundGroupStrategy,
    #[serde(default)]
    outage_policy: OutagePolicy,
    #[serde(default)]
    bindings: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ToggleGroupDto {
    group_id: String,
    enabled: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DeleteGroupDto {
    group_id: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SelectPoolDto {
    node_ids: Vec<String>,
    #[serde(default)]
    strategy: OutboundGroupStrategy,
    #[serde(default)]
    outage_policy: OutagePolicy,
    #[serde(default = "default_true")]
    enabled: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ActiveExitsDto {
    #[serde(default)]
    query: Option<MultiExitQuery>,
}

const fn default_true() -> bool {
    true
}

pub(crate) async fn handle_group_list(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    if let Err(err) = parse_plane_context(p) {
        return err_env(catalog, locale_pref, "group.list", err);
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
    let group = {
        let mut store = rt.wave31.groups.write().await;
        match store.upsert_group(OutboundGroupSpec {
            group_id: dto.group_id,
            name: dto.name,
            enabled: dto.enabled,
            node_ids: dto.node_ids,
            strategy: dto.strategy,
            outage_policy: dto.outage_policy,
            bindings: dto.bindings,
        }) {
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
    let group = {
        let mut store = rt.wave31.groups.write().await;
        match store.toggle_group(&dto.group_id, dto.enabled) {
            Ok(v) => v,
            Err(err) => {
                return err_env(
                    catalog,
                    locale_pref,
                    "group.toggle",
                    GuardrailError::not_found(&err.to_string()),
                );
            }
        }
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
    let deleted = {
        let mut store = rt.wave31.groups.write().await;
        match store.delete_group(&dto.group_id) {
            Ok(v) => v,
            Err(err) => {
                return err_env(
                    catalog,
                    locale_pref,
                    "group.delete",
                    GuardrailError::not_found(&err.to_string()),
                );
            }
        }
    };
    let removed_bindings = rt
        .wave31
        .planner
        .write()
        .await
        .remove_bindings_for_group(&deleted.group_id);
    let detail = format!(
        "group_id={},removed_bindings={removed_bindings}",
        deleted.group_id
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
        json!({ "deleted_group": deleted, "removed_bindings": removed_bindings }),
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
    let pool = {
        let mut store = rt.wave31.groups.write().await;
        match store.select_ephemeral_pool(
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
    if let Err(err) = parse_plane_context(p) {
        return err_env(catalog, locale_pref, "route.active_exits", err);
    }
    let dto: ActiveExitsDto = match parse_strict_params(p, true) {
        Ok(v) => v,
        Err(err) => return err_env(catalog, locale_pref, "route.active_exits", err),
    };
    let status = rt.cp.status().await;
    let nodes = rt.cp.list_nodes().await;
    let latency_cache = rt.latency_cache.read().await.clone();
    let borrowed: Vec<BorrowedCircleSummary> = rt
        .wave31
        .circles
        .read()
        .await
        .list_circles()
        .into_iter()
        .filter(|c| c.enabled)
        .filter_map(|c| {
            let gid = c.vpn_share_policy.target_group_id()?.to_string();
            Some(BorrowedCircleSummary {
                circle_id: c.circle_id,
                display_name: c.display_name,
                share_mode: c.vpn_share_policy.mode_str().to_string(),
                target_group_id: gid,
                exposes_subscription_secrets: c.vpn_share_policy.exposes_subscription_secrets(),
            })
        })
        .collect();
    let now = Instant::now();
    let groups = rt.wave31.groups.read().await;
    let planner = rt.wave31.planner.read().await;
    let summary =
        planner.build_active_exit_summary_at(&groups, &rt.adaptive_scorer, &nodes, borrowed, now);
    let decision = dto.query.as_ref().map(|q| {
        planner.evaluate_at(
            q,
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
