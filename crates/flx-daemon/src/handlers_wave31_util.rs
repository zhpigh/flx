//! Shared Wave 31A-Core trust checks, audit wrapper, error mappers, and query validator.

use flx_core::{Actor, GuardrailError, OutboundGroupError, PlaneContext, is_valid_peer_id};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use flx_mesh::{CircleError, MAX_FQDN_LEN, validate_circle_slug};
use serde_json::Value;

use crate::handlers::err_env;
use crate::handlers_ops::parse_plane_context;
use crate::handlers_util::{ok_connected, parse_actor, reject_untrusted_env};
use crate::handlers_wave31_circle_group::dto::ActiveExitsQueryDto;
use crate::runtime::DaemonRuntime;

const MAX_QUERY_STR_LEN: usize = 128;
const MAX_QUERY_PATH_LEN: usize = 512;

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
                obj.insert("state_version".to_string(), Value::from(sv));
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
        || s.trim() != s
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
