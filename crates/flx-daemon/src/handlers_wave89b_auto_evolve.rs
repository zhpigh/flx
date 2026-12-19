//! Wave 89B Self-Evolving Routing UDS JSON-RPC 2.0 handlers (`route.evolve_status`,
//! `route.evolve_observe`, `route.evolve_reset`) and `0600` persistence bootstrap.
//!
//! Dispatched through a single compact async state machine (`handle_route_evolve_rpc`)
//! with `#[inline(never)]` sync helpers to keep `flxctl` binary size minimal.

use std::net::IpAddr;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use flx_core::cjson as json;
use flx_core::{
    AutoEvolveCandidate, AutoEvolveObservation, GuardrailError, JsonObj, LadderFailureSignal,
    ProtocolTier, RouteQuery, RoutingSnapshot, classify_node_tier, filter_routable_proxy_nodes,
    load_auto_evolve_with_recovery, normalize_evolve_target, parse_protocol_tier,
    save_auto_evolve_atomic,
};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use serde_json::Value;

use crate::handlers::err_env;
use crate::handlers_util::{RPC_META_KEYS, ok_connected, parse_trusted_ctx};
use crate::runtime::DaemonRuntime;
use crate::server::DaemonError;

const STATUS_KEYS: &[&str] = &["limit", "target"];
const OBSERVE_KEYS: &[&str] = &[
    "target",
    "exit_name",
    "exit",
    "ladder_tier",
    "ttfb_ms",
    "loss_bps",
    "rst_count",
    "dpi_intercepted",
    "now_ms",
    "app",
    "reason",
];
const RESET_KEYS: &[&str] = &["target", "reason"];

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}

/// Initialize `0600` persisted self-evolving routing state (`auto-evolve-routing.json`).
#[inline(never)]
pub(crate) fn init_auto_evolve_persistence(
    rt: &DaemonRuntime,
    base_dir: Option<&Path>,
) -> Result<(), DaemonError> {
    let Some(dir) = base_dir.filter(|p| !p.as_os_str().is_empty()) else {
        return Ok(());
    };
    let path = dir.join("auto-evolve-routing.json");
    let _meta = load_auto_evolve_with_recovery(&path, &rt.auto_evolve)?;
    if let Ok(mut g) = rt.auto_evolve_path.lock() {
        *g = Some(path);
    }
    Ok(())
}

#[inline(never)]
fn persist_auto_evolve_if_configured(rt: &DaemonRuntime) -> Result<(), GuardrailError> {
    let path_opt = rt.auto_evolve_path.lock().ok().and_then(|g| g.clone());
    if let Some(ref path) = path_opt {
        save_auto_evolve_atomic(path, &rt.auto_evolve)
            .map_err(|e| GuardrailError::invalid_argument("auto_evolve_persist", &e.to_string()))?;
    }
    Ok(())
}

fn build_query_for_target(target: &str, app_override: Option<String>) -> RouteQuery {
    if let Some(app_name) = target.strip_prefix("app:") {
        return RouteQuery::new(None, None).with_app(Some(app_name.to_string()), Vec::new());
    }
    let (domain, ip) = match target.parse::<IpAddr>() {
        Ok(addr) => (None, Some(addr)),
        Err(_) => (Some(target.to_string()), None),
    };
    RouteQuery::new(domain, ip).with_app(app_override, Vec::new())
}

fn parse_bounded_u64(
    obj: &JsonObj<'_>,
    key: &'static str,
    max: u64,
) -> Result<u64, GuardrailError> {
    match obj.opt_u64(key)? {
        Some(v) if v <= max => Ok(v),
        Some(_) => Err(GuardrailError::invalid_argument(
            key,
            &format!("{key} exceeds limit {max}"),
        )),
        None => Ok(0),
    }
}

/// Unified single-state-machine handler for `route.evolve_status` (op 0),
/// `route.evolve_observe` (op 1), and `route.evolve_reset` (op 2).
pub(crate) async fn handle_route_evolve_rpc(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    op: u8,
    p: &Value,
) -> ResponseEnvelope {
    let step = match op {
        0 => "route.evolve_status",
        1 => "route.evolve_observe",
        _ => "route.evolve_reset",
    };
    if op == 0 {
        if let Some(env) = rt.guard_trusted_read(cat, loc, step, p).await {
            return env;
        }
        let snap = rt.routing_snapshot().await;
        return match eval_status(rt, &snap, p) {
            Ok(facts) => ok_connected(cat, loc, step, snap.state_version, facts),
            Err(err) => err_env(cat, loc, step, err),
        };
    }

    let (actor, ctx) = match parse_trusted_ctx(
        rt,
        cat,
        loc,
        p,
        (step, step),
        "untrusted_external cannot mutate auto-evolve routing state",
    )
    .await
    {
        Ok(v) => v,
        Err(env) => return env,
    };

    if op == 1 {
        let snap = rt.routing_snapshot().await;
        return match eval_observe(rt, &snap, p) {
            Ok(facts) => ok_connected(cat, loc, step, snap.state_version, facts),
            Err(err) => err_env(cat, loc, step, err),
        };
    }

    let (target, reason, cleared, remaining) = match eval_reset(rt, p) {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };
    let detail = format!(
        "target={},cleared={},remaining={}",
        target.as_deref().unwrap_or("*"),
        cleared,
        remaining
    );
    match rt
        .audit_mutation(&actor, "route_evolve_reset", &reason, detail, &ctx)
        .await
    {
        Ok(sv) => ok_connected(
            cat,
            loc,
            step,
            sv,
            json!({
                "state_version": sv,
                "target": target,
                "cleared_count": cleared,
                "remaining_count": remaining,
                "reset_all": target.is_none(),
            }),
        ),
        Err(err) => err_env(cat, loc, step, err),
    }
}

#[inline(never)]
fn eval_status(
    rt: &DaemonRuntime,
    snap: &RoutingSnapshot,
    p: &Value,
) -> Result<Value, GuardrailError> {
    let obj = JsonObj::from_value(p, true)?;
    obj.deny_unknown(STATUS_KEYS, RPC_META_KEYS)?;
    let limit = obj.opt_u64("limit")?.unwrap_or(50).clamp(1, 256) as usize;
    let target_opt = match obj.opt_str("target")? {
        Some(raw) => Some(normalize_evolve_target(&raw)?),
        None => None,
    };
    let view = rt.auto_evolve.status_snapshot(limit);
    let resolved = target_opt.as_deref().map(|t| {
        let q = build_query_for_target(t, None);
        let avail: Vec<String> = filter_routable_proxy_nodes(&snap.nodes)
            .into_iter()
            .map(|n| n.name.clone())
            .collect();
        rt.auto_evolve.resolve_with_human_priority(
            &snap.engine,
            snap.mode,
            &snap.selected_outbound,
            &q,
            &avail,
        )
    });
    let mut facts = flx_core::jval(&view);
    if let Some(m) = facts.as_object_mut() {
        m.insert("state_version".into(), json!(snap.state_version));
        m.insert("resolved".into(), json!(resolved));
    }
    Ok(facts)
}

#[inline(never)]
fn eval_observe(
    rt: &DaemonRuntime,
    snap: &RoutingSnapshot,
    p: &Value,
) -> Result<Value, GuardrailError> {
    let obj = JsonObj::from_value(p, false)?;
    obj.deny_unknown(OBSERVE_KEYS, RPC_META_KEYS)?;
    let target = obj.req_str("target")?;
    let exit_name = match obj.opt_str("exit_name")? {
        Some(e) => e,
        None => obj.req_str("exit")?,
    };
    let ttfb_ms = u32::try_from(obj.req_u64("ttfb_ms")?)
        .map_err(|_| GuardrailError::invalid_argument("ttfb_ms", "ttfb_ms out of range"))?;
    let loss_bps = parse_bounded_u64(&obj, "loss_bps", 10_000)? as u16;
    let rst_count = parse_bounded_u64(&obj, "rst_count", 10_000)? as u32;
    let dpi = obj.opt_bool("dpi_intercepted")?.unwrap_or(false);
    let now_ms = obj.opt_u64("now_ms")?.unwrap_or_else(now_unix_ms);
    let app_opt = obj.opt_str("app")?;
    let ladder_tier = match obj.opt_str("ladder_tier")? {
        Some(raw) => parse_protocol_tier(&raw)
            .ok_or_else(|| GuardrailError::invalid_argument("ladder_tier", &raw))?,
        None => snap
            .nodes
            .iter()
            .find(|n| n.name == exit_name)
            .map(classify_node_tier)
            .unwrap_or(ProtocolTier::StealthTcpUtls),
    };

    let routable = filter_routable_proxy_nodes(&snap.nodes);
    let candidates: Vec<AutoEvolveCandidate> = routable
        .iter()
        .map(|n| AutoEvolveCandidate {
            exit_name: n.name.clone(),
            ladder_tier: classify_node_tier(n),
        })
        .collect();
    let avail_names: Vec<String> = routable.iter().map(|n| n.name.clone()).collect();

    let obs = AutoEvolveObservation {
        target,
        exit_name: exit_name.clone(),
        ladder_tier,
        ttfb_ms,
        loss_bps,
        rst_count,
        dpi_intercepted: dpi,
        now_ms,
    };
    let outcome = rt.auto_evolve.observe(&obs, &candidates)?;
    if dpi {
        rt.protocol_ladder.record_signal(
            &outcome.target,
            ladder_tier,
            LadderFailureSignal::DpiReset,
        );
    } else if rst_count > 0 {
        rt.protocol_ladder.record_signal(
            &outcome.target,
            ladder_tier,
            LadderFailureSignal::TlsSniReset,
        );
    } else if loss_bps < 2_500 {
        rt.protocol_ladder
            .record_success(&outcome.target, ladder_tier);
        rt.adaptive_scorer
            .record_success(&exit_name, u64::from(ttfb_ms));
    }
    persist_auto_evolve_if_configured(rt)?;

    let query = build_query_for_target(&outcome.target, app_opt);
    let effective_route = rt.auto_evolve.resolve_with_human_priority(
        &snap.engine,
        snap.mode,
        &snap.selected_outbound,
        &query,
        &avail_names,
    );
    Ok(json!({
        "state_version": snap.state_version,
        "observation": outcome,
        "effective_route": effective_route,
    }))
}

#[inline(never)]
fn eval_reset(
    rt: &DaemonRuntime,
    p: &Value,
) -> Result<(Option<String>, String, usize, usize), GuardrailError> {
    let obj = JsonObj::from_value(p, true)?;
    obj.deny_unknown(RESET_KEYS, RPC_META_KEYS)?;
    let reason = obj
        .opt_str("reason")?
        .unwrap_or_else(|| "auto evolve reset".to_string());
    let target = match obj.opt_str("target")? {
        Some(raw) => Some(normalize_evolve_target(&raw)?),
        None => None,
    };
    let (cleared, remaining) = rt.auto_evolve.reset(target.as_deref())?;
    persist_auto_evolve_if_configured(rt)?;
    Ok((target, reason, cleared, remaining))
}
