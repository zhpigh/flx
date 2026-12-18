//! Strict JSON-RPC parameter parsers (`deny_unknown`, `trim`, keepalive/idle/reuse_key/via_hops)
//! for `tunnel.open`, `tunnel.close`, and `tunnel.list`.

use flx_core::{GuardrailError, JsonObj, QosClass, is_valid_identifier_slug};
use serde_json::Value;

use super::guard::{
    contains_control_or_invisible, parse_target_host_port, validate_separate_host_port,
};
use super::hops::{
    parse_via_hops_json, resolve_keepalive_secs, resolve_max_idle_secs_with_min, validate_reuse_key,
};
use super::{DEFAULT_TUNNEL_TTL_SECS, MAX_TUNNEL_TTL_SECS, TunnelOpenRequest, TunnelVia};

const RPC_META_KEYS: &[&str] = &[
    "actor_kind",
    "actor_id",
    "client_plane",
    "qos_class",
    "trust",
    "locale",
];
const OPEN_KEYS: &[&str] = &[
    "target",
    "target_host",
    "target_port",
    "via",
    "via_outbound",
    "via_circle",
    "ttl_secs",
    "owner_app",
    "reason",
    "keepalive_secs",
    "max_idle_secs",
    "reuse_key",
    "via_hops",
];
const CLOSE_KEYS: &[&str] = &["tunnel_id", "id", "reason"];
const LIST_KEYS: &[&str] = &["owner_app"];

fn bad_arg(field: &str, detail: &str) -> GuardrailError {
    GuardrailError::invalid_argument(field, detail)
}

pub(crate) fn validate_actor_kind(p: &Value) -> Result<(), GuardrailError> {
    match p.get("actor_kind") {
        None | Some(Value::Null) => Ok(()),
        Some(Value::String(raw)) => {
            let trimmed = raw.trim();
            if trimmed.eq_ignore_ascii_case("human") || trimmed.eq_ignore_ascii_case("ai") {
                Ok(())
            } else {
                Err(bad_arg("actor_kind", "actor_kind must be human or ai"))
            }
        }
        Some(_) => Err(bad_arg("actor_kind", "actor_kind must be a string")),
    }
}

fn opt_trimmed_str(obj: &JsonObj<'_>, key: &str) -> Result<Option<String>, GuardrailError> {
    let Some(raw) = obj.opt_str(key)? else {
        return Ok(None);
    };
    if contains_control_or_invisible(&raw) {
        return Err(bad_arg(
            key,
            "contains forbidden control or invisible characters",
        ));
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(bad_arg(key, "cannot be empty"));
    }
    Ok(Some(trimmed.to_string()))
}

fn parse_opt_owner_app(obj: &JsonObj<'_>) -> Result<Option<String>, GuardrailError> {
    match opt_trimmed_str(obj, "owner_app")? {
        Some(app) if app.len() <= 64 && is_valid_identifier_slug(&app) => Ok(Some(app)),
        Some(_) => Err(bad_arg(
            "owner_app",
            "owner_app must be a valid identifier slug (<= 64 chars)",
        )),
        None => Ok(None),
    }
}

fn parse_opt_reason(obj: &JsonObj<'_>, default: &str) -> Result<String, GuardrailError> {
    match opt_trimmed_str(obj, "reason")? {
        Some(r) if r.len() <= 256 => Ok(r),
        Some(_) => Err(bad_arg("reason", "reason must be <= 256 bytes")),
        None => Ok(default.to_string()),
    }
}

pub(crate) fn parse_open_request(
    p: &Value,
    default_owner_app: &str,
    ctx_qos: Option<QosClass>,
    min_max_idle_secs: u64,
) -> Result<(TunnelOpenRequest, String), GuardrailError> {
    let obj = JsonObj::from_value(p, false)?;
    obj.deny_unknown(OPEN_KEYS, RPC_META_KEYS)?;

    let (target_host, target_port) = match (
        obj.opt_str("target")?,
        obj.opt_str("target_host")?,
        obj.opt_u16("target_port")?,
    ) {
        (Some(t), None, None) => parse_target_host_port(&t)?,
        (None, Some(h), Some(port)) => validate_separate_host_port(&h, port)?,
        (Some(_), _, _) => {
            return Err(bad_arg(
                "target",
                "specify target or target_host+target_port",
            ));
        }
        (None, None, _) => {
            return Err(bad_arg(
                "target_host",
                "target or target_host+target_port required",
            ));
        }
        (None, Some(_), None) => {
            return Err(bad_arg("target_port", "target_port (1..=65535) required"));
        }
    };

    let via_s = opt_trimmed_str(&obj, "via")?;
    let via_ob = opt_trimmed_str(&obj, "via_outbound")?;
    let via_circle = opt_trimmed_str(&obj, "via_circle")?;
    if usize::from(via_s.is_some())
        + usize::from(via_ob.is_some())
        + usize::from(via_circle.is_some())
        > 1
    {
        return Err(bad_arg(
            "via",
            "specify at most one of via, via_outbound, or via_circle",
        ));
    }
    let via = if let Some(cid) = via_circle {
        TunnelVia::Circle(cid)
    } else if let Some(ob) = via_ob {
        TunnelVia::parse_selector(&ob)?
    } else if let Some(v) = via_s {
        TunnelVia::parse_selector(&v)?
    } else {
        TunnelVia::Direct
    };

    let ttl_secs = obj.opt_u64("ttl_secs")?.unwrap_or(DEFAULT_TUNNEL_TTL_SECS);
    if ttl_secs == 0 || ttl_secs > MAX_TUNNEL_TTL_SECS {
        return Err(bad_arg(
            "ttl_secs",
            &format!("ttl_secs must be 1..={MAX_TUNNEL_TTL_SECS}"),
        ));
    }

    let qos_class = ctx_qos.unwrap_or(QosClass::ControlTunnel);
    let keepalive_secs = resolve_keepalive_secs(obj.opt_u64("keepalive_secs")?, qos_class)?;
    let max_idle_secs = resolve_max_idle_secs_with_min(
        obj.opt_u64("max_idle_secs")?,
        qos_class,
        min_max_idle_secs,
    )?;
    let reuse_key = match obj.opt_str("reuse_key")? {
        Some(raw) => Some(validate_reuse_key(&raw)?),
        None => None,
    };
    let via_hops = parse_via_hops_json(p)?;
    let owner_app = parse_opt_owner_app(&obj)?.unwrap_or_else(|| default_owner_app.to_string());
    let reason = parse_opt_reason(&obj, "tunnel.open")?;

    Ok((
        TunnelOpenRequest {
            target_host,
            target_port,
            via,
            ttl_secs,
            owner_app,
            qos_class,
            keepalive_secs,
            max_idle_secs,
            reuse_key,
            via_hops,
        },
        reason,
    ))
}

pub(crate) fn parse_close_request(p: &Value) -> Result<(String, String), GuardrailError> {
    let obj = JsonObj::from_value(p, false)?;
    obj.deny_unknown(CLOSE_KEYS, RPC_META_KEYS)?;
    let tid = match (
        opt_trimmed_str(&obj, "tunnel_id")?,
        opt_trimmed_str(&obj, "id")?,
    ) {
        (Some(x), None) | (None, Some(x)) => x,
        (Some(_), Some(_)) => {
            return Err(bad_arg("tunnel_id", "specify tunnel_id or id, not both"));
        }
        (None, None) => return Err(bad_arg("tunnel_id", "tunnel_id is required")),
    };
    if !is_valid_identifier_slug(&tid) {
        return Err(bad_arg("tunnel_id", "invalid tunnel_id slug"));
    }
    Ok((tid, parse_opt_reason(&obj, "tunnel.close")?))
}

pub(crate) fn parse_list_owner_app(p: &Value) -> Result<Option<String>, GuardrailError> {
    let obj = JsonObj::from_value(p, true)?;
    obj.deny_unknown(LIST_KEYS, RPC_META_KEYS)?;
    parse_opt_owner_app(&obj)
}
