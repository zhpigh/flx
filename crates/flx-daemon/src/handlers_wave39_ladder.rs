//! Wave 39 read-only RPC handler for `route.ladder_status`.
//!
//! Strictly enforces:
//! - Trusted read guard (`untrusted_external` rejected with `Unauthorized`).
//! - `JsonObj::deny_unknown` rejecting any unexpected parameter key.
//! - Strict `trim` & slug validation on optional `group_id` and `scope` fields.

use std::time::Instant;

use flx_core::cjson as json;
use flx_core::{DEFAULT_LADDER_SCOPE, GuardrailError, JsonObj, is_valid_identifier_slug};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use serde_json::Value;

use crate::handlers::err_env;
use crate::handlers_util::ok_connected;
use crate::handlers_wave31_circle_group::dto::check_trusted_read;
use crate::runtime::DaemonRuntime;

const RPC_META_KEYS: &[&str] = &[
    "actor_kind",
    "actor_id",
    "client_plane",
    "qos_class",
    "trust",
    "locale",
];

fn validate_strict_slug(
    field: &'static str,
    raw: Option<String>,
) -> Result<Option<String>, GuardrailError> {
    let Some(s) = raw else {
        return Ok(None);
    };
    if s.is_empty()
        || s.trim() != s
        || s.chars().any(char::is_control)
        || !is_valid_identifier_slug(&s)
    {
        return Err(GuardrailError::invalid_argument(
            field,
            &format!(
                "{field} must be a trimmed valid identifier slug without whitespace or control chars"
            ),
        ));
    }
    Ok(Some(s))
}

/// Handle read-only `route.ladder_status` RPC for human & AI inspection of anti-censorship ladder state.
pub(crate) async fn handle_route_ladder_status(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    if let Some(env) = check_trusted_read(rt, catalog, locale_pref, "route.ladder_status", p).await
    {
        return env;
    }
    let obj = match JsonObj::from_value(p, true) {
        Ok(o) => o,
        Err(err) => return err_env(catalog, locale_pref, "route.ladder_status", err),
    };
    if let Err(err) = obj.deny_unknown(&["group_id", "scope"], RPC_META_KEYS) {
        return err_env(catalog, locale_pref, "route.ladder_status", err);
    }
    let group_id = match obj
        .opt_str("group_id")
        .and_then(|v| validate_strict_slug("group_id", v))
    {
        Ok(v) => v,
        Err(err) => return err_env(catalog, locale_pref, "route.ladder_status", err),
    };
    let scope_opt = match obj
        .opt_str("scope")
        .and_then(|v| validate_strict_slug("scope", v))
    {
        Ok(v) => v,
        Err(err) => return err_env(catalog, locale_pref, "route.ladder_status", err),
    };

    let group_opt = if let Some(ref gid) = group_id {
        let groups = rt.wave31.groups.read().await;
        match groups.get_group(gid) {
            Some(g) => Some(g.clone()),
            None => {
                return err_env(
                    catalog,
                    locale_pref,
                    "route.ladder_status",
                    GuardrailError::not_found(gid),
                );
            }
        }
    } else {
        None
    };

    let eff_scope = scope_opt
        .or_else(|| group_id.clone())
        .unwrap_or_else(|| DEFAULT_LADDER_SCOPE.to_string());
    let status = rt.cp.status().await;
    let nodes = rt.cp.list_nodes().await;
    let pool_ids = group_opt.as_ref().map(|g| g.node_ids.as_slice());
    let outage_policy = group_opt.as_ref().map(|g| g.outage_policy);
    let ladder_view = rt.protocol_ladder.status_snapshot_at(
        &eff_scope,
        pool_ids,
        outage_policy,
        &nodes,
        &rt.adaptive_scorer,
        Some(status.selected_outbound.as_str()),
        Instant::now(),
    );

    ok_connected(
        catalog,
        locale_pref,
        "route.ladder_status",
        status.state_version,
        json!({
            "state_version": status.state_version,
            "ladder": ladder_view,
        }),
    )
}
