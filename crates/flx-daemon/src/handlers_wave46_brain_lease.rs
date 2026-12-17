//! Compact strict parameter parsers & error mapper for Wave 46 `brain.*` RPCs.

use std::collections::BTreeMap;

use flx_core::cjson as json;
use flx_core::{
    BrainError, BrainLeaseKind, BrainLeaseSpec, BrainLeaseVerifyRequest, BrainRouteMode,
    BrainRouteQuery, GuardrailError, JsonObj,
};
use flx_i18n::{EnvelopeInput, LocaleCatalog, MessageKey, ResponseCode, ResponseEnvelope, params};
use serde_json::Value;
use zeroize::Zeroizing;

use crate::handlers_wave46_brain::parse_brain_obj;

#[inline(never)]
pub(crate) fn brain_err_env(
    cat: &LocaleCatalog,
    loc: &str,
    step: &str,
    err: BrainError,
) -> ResponseEnvelope {
    let err_code = err.error_code();
    let (code, message_key) = match err {
        BrainError::InvalidArgument(_)
        | BrainError::BotTargetSsrfBlocked
        | BrainError::BotTargetNotAllowed
        | BrainError::ModelNotAllowed
        | BrainError::KeySlotPlaintextForbidden
        | BrainError::WearableKeyInjectionForbidden => (
            ResponseCode::InvalidArgument,
            MessageKey::ErrInvalidArgument,
        ),
        BrainError::DeviceNotFound | BrainError::LeaseNotFound => {
            (ResponseCode::NotFound, MessageKey::ErrNotFound)
        }
        BrainError::CapacityExceeded(_) | BrainError::RateLimitExceeded => {
            (ResponseCode::Conflict, MessageKey::ErrConflict)
        }
        _ => (ResponseCode::Unauthorized, MessageKey::ErrUnauthorized),
    };
    ResponseEnvelope::build(
        cat,
        loc,
        EnvelopeInput {
            ok: false,
            code,
            step_id: Some(step.to_string()),
            retryable: false,
            facts: json!({ "brain_error_code": err_code }),
            message_key,
            params: params(&[("field", err_code), ("action", step), ("target", err_code)]),
            next_action_key: Some(MessageKey::NextVerifyInputs),
            next_action_params: BTreeMap::new(),
            diagnostic: Some(err_code.to_string()),
        },
    )
}

#[inline(never)]
pub(crate) fn parse_route_query(p: &Value) -> Result<BrainRouteQuery, GuardrailError> {
    const ALLOWED: &[&str] = &[
        "model",
        "endpoint",
        "override_mode",
        "outbound_group_id",
        "scope",
        "privacy_sensitive",
    ];
    let obj = parse_brain_obj(p, false, ALLOWED)?;
    let override_mode = match obj.opt_str("override_mode")? {
        None => BrainRouteMode::Auto,
        Some(raw) => BrainRouteMode::parse(&raw)
            .ok_or_else(|| GuardrailError::invalid_argument("override_mode", "invalid mode"))?,
    };
    Ok(BrainRouteQuery {
        model: obj.opt_str("model")?,
        endpoint: obj.opt_str("endpoint")?,
        override_mode,
        outbound_group_id: obj.opt_str("outbound_group_id")?,
        scope: obj.opt_str("scope")?,
        privacy_sensitive: obj.opt_bool("privacy_sensitive")?.unwrap_or(false),
    })
}

fn opt_u32(obj: &JsonObj<'_>, key: &str) -> Result<Option<u32>, GuardrailError> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .map(Some)
            .ok_or_else(|| GuardrailError::invalid_argument(key, "expected u32")),
    }
}

#[inline(never)]
pub(crate) fn parse_lease_issue_params(p: &Value) -> Result<BrainLeaseSpec, GuardrailError> {
    const ALLOWED: &[&str] = &[
        "kind",
        "subject_id",
        "device_id",
        "parent_device_id",
        "allowed_models",
        "allowed_targets",
        "max_calls",
        "ttl_secs",
        "rate_limit_per_min",
        "pure_inference_no_tools",
        "api_slot_id",
        "circle_id",
    ];
    let obj = parse_brain_obj(p, false, ALLOWED)?;
    let kind_raw = obj.req_str("kind")?;
    let kind = BrainLeaseKind::parse(&kind_raw)
        .ok_or_else(|| GuardrailError::invalid_argument("kind", "invalid brain lease kind"))?;
    Ok(BrainLeaseSpec {
        kind,
        subject_id: obj.req_str("subject_id")?,
        device_id: obj.opt_str("device_id")?,
        parent_device_id: obj.opt_str("parent_device_id")?,
        allowed_models: obj.opt_str_vec("allowed_models")?.unwrap_or_default(),
        allowed_targets: obj.opt_str_vec("allowed_targets")?.unwrap_or_default(),
        max_calls: obj.req_u32("max_calls")?,
        ttl_secs: obj.req_u64("ttl_secs")?,
        rate_limit_per_min: opt_u32(&obj, "rate_limit_per_min")?,
        pure_inference_no_tools: obj.opt_bool("pure_inference_no_tools")?,
        api_slot_id: obj.opt_str("api_slot_id")?,
        circle_id: obj.opt_str("circle_id")?,
    })
}

#[inline(never)]
fn opt_bool_or(obj: &JsonObj<'_>, key: &str, default: bool) -> Result<bool, GuardrailError> {
    Ok(obj.opt_bool(key)?.unwrap_or(default))
}

#[inline(never)]
pub(crate) fn parse_lease_verify_params(
    p: &Value,
) -> Result<(Zeroizing<String>, BrainLeaseVerifyRequest), GuardrailError> {
    const ALLOWED: &[&str] = &[
        "token",
        "model",
        "target_url",
        "request_tools",
        "request_shell",
        "request_filesystem",
        "request_raw_key",
        "consume",
    ];
    let obj = parse_brain_obj(p, false, ALLOWED)?;
    let token = Zeroizing::new(obj.req_str("token")?);
    let req = BrainLeaseVerifyRequest {
        model: obj.opt_str("model")?,
        target_url: obj.opt_str("target_url")?,
        request_tools: opt_bool_or(&obj, "request_tools", false)?,
        request_shell: opt_bool_or(&obj, "request_shell", false)?,
        request_filesystem: opt_bool_or(&obj, "request_filesystem", false)?,
        request_raw_key: opt_bool_or(&obj, "request_raw_key", false)?,
        consume: opt_bool_or(&obj, "consume", true)?,
    };
    Ok((token, req))
}
