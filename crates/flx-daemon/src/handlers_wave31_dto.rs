//! Shared strict DTOs, query validators, trust guards, and error mappers for Wave 31A-Core RPCs.

use flx_core::{
    Actor, ClientPlane, GuardrailError, OutagePolicy, OutboundGroupError, OutboundGroupStrategy,
    PlaneContext, is_valid_peer_id,
};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use flx_mesh::{CircleError, MAX_FQDN_LEN, validate_circle_slug};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

use crate::handlers::err_env;
use crate::handlers_ops::parse_plane_context;
use crate::handlers_util::{ok_connected, parse_actor, reject_untrusted_env};
use crate::runtime::DaemonRuntime;

const MAX_QUERY_STR_LEN: usize = 128;
const MAX_QUERY_PATH_LEN: usize = 512;

const RPC_META_KEYS: &[&str] = &[
    "actor_kind",
    "actor_id",
    "client_plane",
    "qos_class",
    "trust",
    "locale",
];

const fn default_true() -> bool {
    true
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct EmptyDto {}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CreateCircleDto {
    pub(crate) circle_id: String,
    pub(crate) display_name: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ToggleCircleDto {
    pub(crate) circle_id: String,
    pub(crate) enabled: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SetVpnShareDto {
    pub(crate) circle_id: String,
    pub(crate) mode: String,
    #[serde(default)]
    pub(crate) target_group_id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AddBridgeDto {
    pub(crate) src_circle: String,
    pub(crate) src_peer: String,
    pub(crate) dst_circle: String,
    pub(crate) dst_peer: String,
    pub(crate) dst_port: u16,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct UpsertGroupDto {
    pub(crate) group_id: String,
    pub(crate) name: String,
    #[serde(default = "default_true")]
    pub(crate) enabled: bool,
    pub(crate) node_ids: Vec<String>,
    #[serde(default)]
    pub(crate) strategy: OutboundGroupStrategy,
    #[serde(default)]
    pub(crate) outage_policy: OutagePolicy,
    #[serde(default)]
    pub(crate) bindings: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ToggleGroupDto {
    pub(crate) group_id: String,
    pub(crate) enabled: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DeleteGroupDto {
    pub(crate) group_id: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SelectPoolDto {
    pub(crate) node_ids: Vec<String>,
    #[serde(default)]
    pub(crate) strategy: OutboundGroupStrategy,
    #[serde(default)]
    pub(crate) outage_policy: OutagePolicy,
    #[serde(default = "default_true")]
    pub(crate) enabled: bool,
}

/// Strict RPC query DTO for `route.active_exits` — intentionally omits `isolation`
/// so callers can NEVER forge cross-circle or VPN-share authorization.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ActiveExitsQueryDto {
    #[serde(default)]
    pub(crate) app_process: Option<String>,
    #[serde(default)]
    pub(crate) domain: Option<String>,
    #[serde(default)]
    pub(crate) api_path: Option<String>,
    #[serde(default)]
    pub(crate) dst_port: Option<u16>,
    #[serde(default)]
    pub(crate) client_plane: ClientPlane,
    #[serde(default)]
    pub(crate) ai_actor: bool,
    #[serde(default)]
    pub(crate) src_circle: Option<String>,
    #[serde(default)]
    pub(crate) dst_circle: Option<String>,
    #[serde(default)]
    pub(crate) src_peer: Option<String>,
    #[serde(default)]
    pub(crate) dst_peer: Option<String>,
    #[serde(default)]
    pub(crate) flow_key: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ActiveExitsDto {
    #[serde(default)]
    pub(crate) query: Option<ActiveExitsQueryDto>,
}

/// Deserialize Wave 31 RPC params after stripping five-plane metadata keys.
///
/// Raw-byte duplicate-key validation runs upstream at transport/MCP/FFI entrypoints
/// (`server.rs`, `mcp.rs`, `flx-ffi`), so we deserialize `Value::Object(cleaned)` directly
/// without redundant `Value -> String -> Value` re-serialization.
pub(crate) fn parse_strict_params<T: DeserializeOwned>(
    p: &Value,
    allow_null: bool,
) -> Result<T, GuardrailError> {
    let mut cleaned = Map::new();
    match p {
        Value::Null if allow_null => {}
        Value::Object(map) => {
            for (k, v) in map {
                if !RPC_META_KEYS.contains(&k.as_str()) {
                    cleaned.insert(k.clone(), v.clone());
                }
            }
        }
        _ => {
            return Err(GuardrailError::invalid_argument(
                "params",
                "params must be a JSON object",
            ));
        }
    }
    serde_json::from_value::<T>(Value::Object(cleaned))
        .map_err(|e| GuardrailError::invalid_argument("params", &e.to_string()))
}

pub(crate) async fn check_trusted_read(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    step: &'static str,
    p: &Value,
) -> Option<ResponseEnvelope> {
    let actor = parse_actor(p);
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return Some(err_env(cat, loc, step, err)),
    };
    if ctx.trust.is_untrusted() {
        return Some(
            reject_untrusted_env(
                rt,
                cat,
                loc,
                &actor,
                (step, step),
                "untrusted_external cannot read circle, outbound group, or active exit state",
                &ctx,
            )
            .await,
        );
    }
    None
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn audit_and_ok(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    actor: &Actor,
    ctx: &PlaneContext,
    action: &str,
    step_id: &str,
    detail: String,
    mut facts: Value,
) -> ResponseEnvelope {
    match rt
        .cp
        .record_audited_mutation(actor, action, step_id, detail, ctx)
        .await
    {
        Ok(sv) => {
            if let Some(obj) = facts.as_object_mut() {
                obj.insert("state_version".to_string(), json!(sv));
            }
            ok_connected(cat, loc, step_id, sv, facts)
        }
        Err(err) => err_env(cat, loc, step_id, err),
    }
}

pub(crate) fn map_circle_err(err: CircleError) -> GuardrailError {
    match err {
        CircleError::CircleNotFound(id) => GuardrailError::not_found(&id),
        CircleError::PeerNotFound { peer_id, .. } => GuardrailError::not_found(&peer_id),
        CircleError::CircleAlreadyExists(id) => {
            GuardrailError::conflict(&format!("circle '{id}' already exists"))
        }
        CircleError::HumanActorRequired(op) => {
            GuardrailError::unauthorized(op, "human actor required")
        }
        other => GuardrailError::invalid_argument("circle", &other.to_string()),
    }
}

pub(crate) fn map_group_err(err: OutboundGroupError) -> GuardrailError {
    match err {
        OutboundGroupError::GroupNotFound(id) => GuardrailError::not_found(&id),
        other => GuardrailError::invalid_argument("group", &other.to_string()),
    }
}

fn check_opt_text(
    field: &str,
    val: Option<&str>,
    max_len: usize,
    ascii_no_ws: bool,
) -> Result<(), GuardrailError> {
    let Some(s) = val else {
        return Ok(());
    };
    if s.is_empty()
        || s.len() > max_len
        || s.chars().any(char::is_control)
        || (ascii_no_ws && s.chars().any(|c| !c.is_ascii() || c.is_ascii_whitespace()))
    {
        return Err(GuardrailError::invalid_argument(
            field,
            &format!("{field} must be 1..={max_len} safe characters"),
        ));
    }
    Ok(())
}

pub(crate) fn validate_active_exits_query(q: &ActiveExitsQueryDto) -> Result<(), GuardrailError> {
    check_opt_text(
        "query.app_process",
        q.app_process.as_deref(),
        MAX_QUERY_STR_LEN,
        false,
    )?;
    check_opt_text("query.domain", q.domain.as_deref(), MAX_FQDN_LEN, true)?;
    check_opt_text(
        "query.api_path",
        q.api_path.as_deref(),
        MAX_QUERY_PATH_LEN,
        false,
    )?;
    check_opt_text(
        "query.flow_key",
        q.flow_key.as_deref(),
        MAX_QUERY_STR_LEN,
        false,
    )?;
    if q.dst_port == Some(0) {
        return Err(GuardrailError::invalid_argument(
            "query.dst_port",
            "dst_port must be 1..=65535",
        ));
    }
    if let Some(ref c) = q.src_circle {
        validate_circle_slug(c)
            .map_err(|msg| GuardrailError::invalid_argument("query.src_circle", msg))?;
    }
    if let Some(ref c) = q.dst_circle {
        validate_circle_slug(c)
            .map_err(|msg| GuardrailError::invalid_argument("query.dst_circle", msg))?;
    }
    if let Some(ref p) = q.src_peer
        && !is_valid_peer_id(p)
    {
        return Err(GuardrailError::invalid_argument(
            "query.src_peer",
            "invalid peer_id",
        ));
    }
    if let Some(ref p) = q.dst_peer
        && !is_valid_peer_id(p)
    {
        return Err(GuardrailError::invalid_argument(
            "query.dst_peer",
            "invalid peer_id",
        ));
    }
    Ok(())
}
