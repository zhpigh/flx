//! Wave 54A `sovereign.dual-iceberg.v1` Daemon RPC handlers (`config.*`).
//!
//! Compact two-state-machine router (trusted-read + guarded-write) reusing 100% of
//! `sovereign-config-core` (`DualIcebergEngine`, `ConfirmGate`, `AuditLog`, `AppScope`).

#[path = "handlers_wave54_config_util.rs"]
mod util;

use std::future::Future;
use std::pin::Pin;
use std::str::FromStr;

use flx_core::cjson as json;
use flx_core::iceberg::{
    CapabilityKind, IcebergConfigError, IcebergTier, RiskLevel, resolve_flx_key,
};
use flx_core::{GuardrailError, jval};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use serde_json::Value;

use crate::handlers::{err_env, parse_actor};
use crate::handlers_ops::parse_plane_context;
use crate::handlers_util::{ok_connected, reject_untrusted_env};
use crate::handlers_wave18_pair::require_human_trusted;
use crate::handlers_wave31_circle_group::dto::check_trusted_read;
use crate::iceberg_state::sync_iceberg_to_runtime;
use crate::runtime::DaemonRuntime;

use self::util::{
    cfg_err_env, parse_audit_filter, parse_cfg_obj, parse_iceberg_actor, parse_ops_arg,
    parse_set_reset_params, parse_tx_revert_params, req_trimmed,
};

type BoxRpcFuture<'a> = Pin<Box<dyn Future<Output = ResponseEnvelope> + Send + 'a>>;

/// Dispatch all Wave 54A `config.*` RPC methods (`sovereign.dual-iceberg.v1`).
pub(crate) fn try_route_wave54_config_rpc<'a>(
    rt: &'a DaemonRuntime,
    cat: &'a LocaleCatalog,
    loc: &'a str,
    method: &str,
    p: &'a Value,
) -> Option<BoxRpcFuture<'a>> {
    let read_op = match method {
        "config.schema" => Some(("config.schema", 0u8)),
        "config.get" => Some(("config.get", 1u8)),
        "config.preview" => Some(("config.preview", 2u8)),
        "config.overrides" => Some(("config.overrides", 3u8)),
        "config.audit" => Some(("config.audit", 4u8)),
        _ => None,
    };
    if let Some((step, op)) = read_op {
        return Some(Box::pin(handle_config_read(rt, cat, loc, step, op, p)));
    }
    if method == "config.issue_token" {
        return Some(Box::pin(handle_issue_token(rt, cat, loc, p)));
    }
    let write_op = match method {
        "config.set" => Some(("config.set", 0u8)),
        "config.reset" => Some(("config.reset", 1u8)),
        "config.confirm" => Some(("config.confirm", 2u8)),
        "config.undo" => Some(("config.undo", 3u8)),
        "config.rollback" => Some(("config.rollback", 4u8)),
        _ => None,
    };
    write_op.map(|(step, op)| Box::pin(handle_config_write(rt, cat, loc, step, op, p)) as _)
}

async fn handle_issue_token(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    let step = "config.issue_token";
    if let Err(err) = require_human_trusted(rt, step, p).await {
        return err_env(cat, loc, step, err);
    }
    let parsed = (|| -> Result<(String, String, u64), GuardrailError> {
        let obj = parse_cfg_obj(p, false, &["ops_hash", "risk", "ttl_sec"])?;
        Ok((
            req_trimmed(&obj, "ops_hash")?,
            obj.opt_str("risk")?.unwrap_or_else(|| "R2".into()),
            obj.opt_u64("ttl_sec")?.unwrap_or(60),
        ))
    })();
    let (ops_hash, risk_raw, ttl_sec) = match parsed {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };
    let risk = match RiskLevel::from_str(risk_raw.trim()) {
        Ok(r) => r,
        Err(err) => return cfg_err_env(cat, loc, step, err, None),
    };
    match rt
        .iceberg
        .engine()
        .issue_local_confirm_token(ops_hash, risk, ttl_sec)
    {
        Ok(tok) => {
            let sv = rt.cp.status().await.state_version;
            ok_connected(
                cat,
                loc,
                step,
                sv,
                json!({ "state_version": sv, "confirm_token": jval(&tok) }),
            )
        }
        Err(err) => cfg_err_env(cat, loc, step, err, None),
    }
}

async fn handle_config_read(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    step: &'static str,
    op: u8,
    p: &Value,
) -> ResponseEnvelope {
    if let Some(env) = check_trusted_read(rt, cat, loc, step, p).await {
        return env;
    }
    let eng = rt.iceberg.engine();
    let sv = rt.cp.status().await.state_version;
    let facts = match op {
        0 => {
            let parsed = (|| -> Result<_, GuardrailError> {
                let obj = parse_cfg_obj(p, true, &["query", "kind", "limit"])?;
                Ok((
                    obj.opt_str("query")?,
                    obj.opt_str("kind")?,
                    obj.opt_u64("limit")?.map(|n| n as usize),
                ))
            })();
            let (query, kind_raw, limit) = match parsed {
                Ok(v) => v,
                Err(err) => return err_env(cat, loc, step, err),
            };
            let kind = match kind_raw {
                Some(k) => match CapabilityKind::from_str(k.trim()) {
                    Ok(v) => Some(v),
                    Err(err) => return cfg_err_env(cat, loc, step, err, None),
                },
                None => None,
            };
            let specs = eng.schema().specs();
            let l1 = specs.iter().filter(|s| s.tier == IcebergTier::L1).count();
            let l3 = specs.iter().filter(|s| s.tier == IcebergTier::L3).count();
            let hits = query
                .as_deref()
                .map(|q| jval(&eng.capability_search(q.trim(), kind, limit)))
                .unwrap_or(Value::Null);
            json!({
                "state_version": sv,
                "protocol": "sovereign.dual-iceberg.v1",
                "app_id": eng.scope().app_id().as_str(),
                "config_path": eng.scope().config_path().display().to_string(),
                "audit_path": eng.scope().audit_path().display().to_string(),
                "total_specs": specs.len(),
                "l1_count": l1,
                "l3_count": l3,
                "specs": jval(&specs),
                "search_hits": hits,
            })
        }
        1 => {
            let key_opt = match parse_cfg_obj(p, true, &["key"]).and_then(|o| o.opt_str("key")) {
                Ok(v) => v,
                Err(err) => return err_env(cat, loc, step, err),
            };
            let snap = eng.snapshot();
            let mixed_listen = rt.mixed_status().await.map(|s| s.listen_addr);
            if let Some(raw_key) = key_opt {
                let key = resolve_flx_key(&raw_key);
                let Some(spec) = eng.schema().get(key) else {
                    let err = IcebergConfigError::UnknownKey { key: key.into() };
                    return cfg_err_env(cat, loc, step, err, None);
                };
                let val = snap
                    .get(key)
                    .cloned()
                    .unwrap_or_else(|| spec.default.clone());
                json!({
                    "state_version": sv,
                    "version": snap.version,
                    "app_id": snap.app.as_str(),
                    "key": key,
                    "value": val,
                    "default": spec.default,
                    "is_modified": snap.is_modified(key),
                    "tier": jval(&spec.tier),
                    "apply_mode": jval(&spec.apply_mode),
                    "risk_level": jval(&spec.risk_level),
                    "confirm_window_sec": spec.confirm_window_sec,
                    "tun_state": jval(&rt.iceberg.tun_state()),
                    "mixed_listen": mixed_listen,
                })
            } else {
                json!({
                    "state_version": sv,
                    "version": snap.version,
                    "app_id": snap.app.as_str(),
                    "effective": jval(&snap.effective),
                    "overrides_count": snap.overrides.len(),
                    "pending_deadman": jval(&eng.bus().pending_deadman_switches()),
                    "tun_state": jval(&rt.iceberg.tun_state()),
                    "mixed_listen": mixed_listen,
                })
            }
        }
        2 => {
            let ops = match parse_cfg_obj(p, false, &["key", "value", "ops"])
                .and_then(|o| parse_ops_arg(&o))
            {
                Ok(v) => v,
                Err(err) => return err_env(cat, loc, step, err),
            };
            match eng.config_preview(&ops) {
                Ok(batch) => json!({ "state_version": sv, "preview": jval(&batch) }),
                Err(err) => return cfg_err_env(cat, loc, step, err, None),
            }
        }
        3 => {
            if let Err(err) = parse_cfg_obj(p, true, &[]) {
                return err_env(cat, loc, step, err);
            }
            let overrides = eng.config_list_modified();
            json!({
                "state_version": sv,
                "app_id": eng.scope().app_id().as_str(),
                "count": overrides.len(),
                "overrides": jval(&overrides),
            })
        }
        _ => {
            let filter = match parse_audit_filter(p) {
                Ok(f) => f,
                Err(err) => return err_env(cat, loc, step, err),
            };
            match eng.tx_history(filter.limit, Some(filter)) {
                Ok(entries) => json!({
                    "state_version": sv,
                    "app_id": eng.scope().app_id().as_str(),
                    "count": entries.len(),
                    "entries": jval(&entries),
                }),
                Err(err) => return cfg_err_env(cat, loc, step, err, None),
            }
        }
    };
    ok_connected(cat, loc, step, sv, facts)
}

async fn handle_config_write(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    step: &'static str,
    op: u8,
    p: &Value,
) -> ResponseEnvelope {
    let cp_actor = parse_actor(p);
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return err_env(cat, loc, step, err),
    };
    if ctx.trust.is_untrusted() {
        return reject_untrusted_env(
            rt,
            cat,
            loc,
            &cp_actor,
            (step, step),
            "untrusted_external is forbidden from mutating flx config",
            &ctx,
        )
        .await;
    }
    let actor = match parse_iceberg_actor(p) {
        Ok(a) => a,
        Err(err) => return err_env(cat, loc, step, err),
    };
    let eng = rt.iceberg.engine();
    match op {
        0 | 1 => {
            let (ops, reason, rc, tok, ttl_sec) =
                match parse_set_reset_params(p, op == 1, step, &eng) {
                    Ok(v) => v,
                    Err(err) => return err_env(cat, loc, step, err),
                };
            if ops.is_empty() {
                let sv = rt.cp.status().await.state_version;
                return ok_connected(
                    cat,
                    loc,
                    step,
                    sv,
                    json!({ "state_version": sv, "reset_count": 0u64 }),
                );
            }
            let res = if let Some(ttl) = ttl_sec {
                eng.config_apply_temp(&ops, ttl, reason.trim(), &actor, rc, tok.as_deref())
            } else {
                eng.config_apply(&ops, reason.trim(), &actor, rc, tok.as_deref())
            };
            match res {
                Ok(receipt) => {
                    if let Some(ref dm) = receipt.deadman {
                        rt.iceberg.spawn_deadman_watchdog(rt.clone(), dm.clone());
                    }
                    if let Some(expires_at_ms) = receipt.ttl_expires_at_ms {
                        rt.iceberg.spawn_ttl_reaper(rt.clone(), expires_at_ms);
                    }
                    let sv = sync_iceberg_to_runtime(rt).await;
                    let mixed_listen = rt.mixed_status().await.map(|s| s.listen_addr);
                    ok_connected(
                        cat,
                        loc,
                        step,
                        sv,
                        json!({
                            "state_version": sv,
                            "receipt": jval(&receipt),
                            "tun_state": jval(&rt.iceberg.tun_state()),
                            "mixed_listen": mixed_listen,
                        }),
                    )
                }
                Err(err) => {
                    let preview = eng
                        .config_preview(&ops)
                        .ok()
                        .map(|b| json!({ "preview": jval(&b) }));
                    cfg_err_env(cat, loc, step, err, preview)
                }
            }
        }
        2 => {
            if let Err(err) = require_human_trusted(rt, step, p).await {
                return err_env(cat, loc, step, err);
            }
            let tx_id =
                match parse_cfg_obj(p, false, &["tx_id"]).and_then(|o| req_trimmed(&o, "tx_id")) {
                    Ok(v) => v,
                    Err(err) => return err_env(cat, loc, step, err),
                };
            match eng.confirm_deadman(&tx_id) {
                Ok(confirmed) => {
                    rt.iceberg.cancel_deadman_watchdog(&tx_id);
                    let sv = rt.cp.status().await.state_version;
                    ok_connected(
                        cat,
                        loc,
                        step,
                        sv,
                        json!({ "state_version": sv, "confirmed": jval(&confirmed) }),
                    )
                }
                Err(err) => cfg_err_env(cat, loc, step, err, None),
            }
        }
        _ => {
            let (tx_id, rc, tok) = match parse_tx_revert_params(p) {
                Ok(v) => v,
                Err(err) => return err_env(cat, loc, step, err),
            };
            let is_dm = eng
                .bus()
                .pending_deadman_switches()
                .iter()
                .any(|d| d.tx_id == tx_id);
            let res = if op == 3 || is_dm {
                eng.tx_undo_with_confirm(&tx_id, &actor, rc, tok.as_deref())
            } else {
                eng.tx_restore_to_with_confirm(&tx_id, &actor, rc, tok.as_deref())
            };
            match res {
                Ok(receipt) => {
                    rt.iceberg.cancel_deadman_watchdog(&tx_id);
                    let sv = sync_iceberg_to_runtime(rt).await;
                    ok_connected(
                        cat,
                        loc,
                        step,
                        sv,
                        json!({ "state_version": sv, "receipt": jval(&receipt) }),
                    )
                }
                Err(err) => cfg_err_env(cat, loc, step, err, None),
            }
        }
    }
}
