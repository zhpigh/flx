//! Shared strict parameter parsers & `sovereign-config-core` error mapper for Wave 54A `config.*`.

use std::collections::BTreeMap;
use std::str::FromStr;

use flx_core::cjson as json;
use flx_core::iceberg::{
    AuditFilter, AuditStatus, ConfigOp, IcebergActor, IcebergActorKind, IcebergConfigError,
    RiskLevel, resolve_flx_key,
};
use flx_core::{GuardrailError, JsonObj};
use flx_i18n::{EnvelopeInput, LocaleCatalog, MessageKey, ResponseCode, ResponseEnvelope, params};
use serde_json::Value;

const RPC_META_KEYS: &[&str] = &[
    "actor_kind",
    "actor_id",
    "client_plane",
    "qos_class",
    "trust",
    "locale",
];

#[inline(never)]
pub(crate) fn parse_cfg_obj<'a>(
    p: &'a Value,
    allow_null: bool,
    allowed: &[&str],
) -> Result<JsonObj<'a>, GuardrailError> {
    let obj = JsonObj::from_value(p, allow_null)?;
    obj.deny_unknown(allowed, RPC_META_KEYS)?;
    Ok(obj)
}

#[inline(never)]
pub(crate) fn req_trimmed(obj: &JsonObj<'_>, key: &str) -> Result<String, GuardrailError> {
    let raw = obj.req_str(key)?;
    let t = raw.trim();
    if t.is_empty() {
        return Err(GuardrailError::invalid_argument(key, "cannot be empty"));
    }
    Ok(t.to_string())
}

#[inline(never)]
pub(crate) fn parse_iceberg_actor(p: &Value) -> Result<IcebergActor, GuardrailError> {
    let kind = match p.get("actor_kind") {
        None | Some(Value::Null) => "human",
        Some(Value::String(s)) => s.trim(),
        Some(_) => {
            return Err(GuardrailError::invalid_argument(
                "actor_kind",
                "must be string",
            ));
        }
    };
    let id = match p.get("actor_id") {
        None | Some(Value::Null) => "default",
        Some(Value::String(s)) => {
            let t = s.trim();
            if t.is_empty() { "default" } else { t }
        }
        Some(_) => {
            return Err(GuardrailError::invalid_argument(
                "actor_id",
                "must be string",
            ));
        }
    };
    if kind.eq_ignore_ascii_case("human") {
        Ok(IcebergActor::human(id))
    } else if kind.eq_ignore_ascii_case("ai") {
        Ok(IcebergActor::ai(id))
    } else {
        Err(GuardrailError::invalid_argument(
            "actor_kind",
            "expected human or ai",
        ))
    }
}

#[inline(never)]
pub(crate) fn parse_ops_arg(obj: &JsonObj<'_>) -> Result<Vec<ConfigOp>, GuardrailError> {
    if let Some(arr) = obj.opt_array("ops")? {
        if arr.is_empty() {
            return Err(GuardrailError::invalid_argument(
                "ops",
                "ops cannot be empty",
            ));
        }
        let mut ops = Vec::with_capacity(arr.len());
        for item in arr {
            let sub = JsonObj::from_value(item, false)?;
            sub.deny_unknown(&["op", "key", "value"], &[])?;
            let op_kind = sub.opt_str("op")?.unwrap_or_else(|| "set".to_string());
            let key = resolve_flx_key(&req_trimmed(&sub, "key")?).to_string();
            match op_kind.trim() {
                "set" => {
                    let val = sub
                        .get("value")
                        .cloned()
                        .ok_or_else(|| GuardrailError::invalid_argument("value", "missing"))?;
                    ops.push(ConfigOp::set(key, val));
                }
                "reset" => ops.push(ConfigOp::reset(key)),
                _ => {
                    return Err(GuardrailError::invalid_argument(
                        "op",
                        "expected set or reset",
                    ));
                }
            }
        }
        return Ok(ops);
    }
    let key = resolve_flx_key(&req_trimmed(obj, "key")?).to_string();
    let val = obj
        .get("value")
        .cloned()
        .ok_or_else(|| GuardrailError::invalid_argument("value", "missing value"))?;
    Ok(vec![ConfigOp::set(key, val)])
}

#[inline(never)]
pub(crate) fn parse_confirm_flags(
    obj: &JsonObj<'_>,
) -> Result<(bool, Option<String>), GuardrailError> {
    let remote_confirm =
        obj.opt_bool("confirm")?.unwrap_or(false) || obj.opt_bool("force")?.unwrap_or(false);
    let tok = obj
        .opt_str("confirm_token")?
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    Ok((remote_confirm, tok))
}

#[inline(never)]
pub(crate) fn parse_audit_filter(p: &Value) -> Result<AuditFilter, GuardrailError> {
    let obj = parse_cfg_obj(
        p,
        true,
        &["limit", "actor_kind", "risk_min", "status", "keyword"],
    )?;
    let actor_kind = match obj.opt_str("actor_kind")? {
        Some(s) => match s.trim().to_ascii_lowercase().as_str() {
            "human" => Some(IcebergActorKind::Human),
            "ai" => Some(IcebergActorKind::Ai),
            "system" => Some(IcebergActorKind::System),
            _ => return Err(GuardrailError::invalid_argument("actor_kind", "invalid")),
        },
        None => None,
    };
    let risk_min = match obj.opt_str("risk_min")? {
        Some(s) => Some(
            RiskLevel::from_str(s.trim())
                .map_err(|_| GuardrailError::invalid_argument("risk_min", "invalid"))?,
        ),
        None => None,
    };
    let status = match obj.opt_str("status")? {
        Some(s) => match s.trim().to_ascii_lowercase().as_str() {
            "ok" => Some(AuditStatus::Ok),
            "denied" => Some(AuditStatus::Denied),
            "failed" => Some(AuditStatus::Failed),
            "rolled_back" => Some(AuditStatus::RolledBack),
            _ => return Err(GuardrailError::invalid_argument("status", "invalid")),
        },
        None => None,
    };
    let limit = obj.opt_u64("limit")?.map(|n| n as usize);
    let keyword = obj.opt_str("keyword")?.map(|s| s.trim().to_string());
    Ok(AuditFilter {
        actor_kind,
        risk_min,
        status,
        kind: None,
        keyword,
        limit,
    })
}

#[inline(never)]
pub(crate) fn cfg_err_env(
    cat: &LocaleCatalog,
    loc: &str,
    step: &'static str,
    err: IcebergConfigError,
    extra: Option<Value>,
) -> ResponseEnvelope {
    let err_code = err.code();
    let msg = err.to_string();
    let (code, msg_key) = match &err {
        IcebergConfigError::ConfirmationRequired { .. } => (
            ResponseCode::ApprovalRequired,
            MessageKey::ErrApprovalRequired,
        ),
        IcebergConfigError::RemoteConfirmForbidden { .. }
        | IcebergConfigError::InvalidConfirmToken { .. }
        | IcebergConfigError::AuditTamperForbidden { .. }
        | IcebergConfigError::CrossAppWriteForbidden { .. }
        | IcebergConfigError::CrossAppReadForbidden { .. } => {
            (ResponseCode::Unauthorized, MessageKey::ErrUnauthorized)
        }
        IcebergConfigError::ApplyFailed { .. } => (ResponseCode::Conflict, MessageKey::ErrConflict),
        IcebergConfigError::DeadManNotFound { .. } | IcebergConfigError::TxNotFound { .. } => {
            (ResponseCode::NotFound, MessageKey::ErrNotFound)
        }
        _ => (
            ResponseCode::InvalidArgument,
            MessageKey::ErrInvalidArgument,
        ),
    };
    let mut facts = json!({
        "error_code": err_code,
        "reason": msg,
        "rolled_back": matches!(err, IcebergConfigError::ApplyFailed { .. }),
    });
    if let (Some(map), Some(Value::Object(ex))) = (facts.as_object_mut(), extra) {
        for (k, v) in ex {
            map.insert(k, v);
        }
    }
    if let IcebergConfigError::ConfirmationRequired { risk, ops_hash } = &err
        && let Some(map) = facts.as_object_mut()
    {
        map.insert("risk".to_string(), Value::String(risk.clone()));
        map.insert("ops_hash".to_string(), Value::String(ops_hash.clone()));
    }
    ResponseEnvelope::build(
        cat,
        loc,
        EnvelopeInput {
            ok: false,
            code,
            step_id: Some(step.to_string()),
            retryable: false,
            facts,
            message_key: msg_key,
            params: params(&[("field", step), ("target", step), ("reason", err_code)]),
            next_action_key: Some(MessageKey::NextVerifyInputs),
            next_action_params: BTreeMap::new(),
            diagnostic: Some(msg),
        },
    )
}

#[allow(clippy::type_complexity)]
#[inline(never)]
pub(crate) fn parse_set_reset_params(
    p: &Value,
    is_reset: bool,
    step: &'static str,
    eng: &flx_core::iceberg::DualIcebergEngine,
) -> Result<(Vec<ConfigOp>, String, bool, Option<String>, Option<u64>), GuardrailError> {
    let allowed: &[&str] = if !is_reset {
        &[
            "key",
            "value",
            "ops",
            "reason",
            "ttl_sec",
            "confirm",
            "force",
            "confirm_token",
        ]
    } else {
        &["key", "keys", "reason", "confirm", "force", "confirm_token"]
    };
    let obj = parse_cfg_obj(p, is_reset, allowed)?;
    let ops = if !is_reset {
        parse_ops_arg(&obj)?
    } else if let Some(k) = obj.opt_str("key")? {
        vec![ConfigOp::reset(resolve_flx_key(&k))]
    } else if let Some(keys) = obj.opt_str_vec("keys")? {
        keys.iter()
            .map(|k| ConfigOp::reset(resolve_flx_key(k)))
            .collect()
    } else {
        eng.config_list_modified()
            .into_keys()
            .map(ConfigOp::reset)
            .collect()
    };
    let reason = obj.opt_str("reason")?.unwrap_or_else(|| step.into());
    let (rc, tok) = parse_confirm_flags(&obj)?;
    let ttl = if !is_reset {
        obj.opt_u64("ttl_sec")?
    } else {
        None
    };
    Ok((ops, reason, rc, tok, ttl))
}

#[inline(never)]
pub(crate) fn parse_tx_revert_params(
    p: &Value,
) -> Result<(String, bool, Option<String>), GuardrailError> {
    let obj = parse_cfg_obj(p, false, &["tx_id", "confirm", "force", "confirm_token"])?;
    let tx_id = req_trimmed(&obj, "tx_id")?;
    let (rc, tok) = parse_confirm_flags(&obj)?;
    Ok((tx_id, rc, tok))
}
