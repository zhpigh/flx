//! Strict JSON-RPC parameter parsers (`deny_unknown` + `trim` + slug/base64 guards)
//! for `sync.send`, `sync.recv`, `sync.ack`, and `sync.status`.

use flx_core::{GuardrailError, JsonObj};
use flx_mesh::PERSONAL_CIRCLE_ID;
use serde_json::Value;

use super::codec::{
    DEFAULT_RECV_LIMIT, DEFAULT_SYNC_TTL_SECS, MAX_ACK_MSG_IDS, MAX_RECV_LIMIT, OpaqueCiphertext,
    TargetPeer, validate_circle_id, validate_msg_id, validate_peer_id, validate_target_peer,
    validate_topic_slug, validate_ttl_sec,
};
use super::types::{SyncAckInput, SyncRecvQuery, SyncSendInput};

const RPC_META_KEYS: &[&str] = &[
    "actor_kind",
    "actor_id",
    "client_plane",
    "qos_class",
    "trust",
    "locale",
];
const SEND_KEYS: &[&str] = &[
    "topic",
    "circle_id",
    "target_peer_id",
    "msg_id",
    "ciphertext_b64",
    "ttl_sec",
    "require_online",
];
const RECV_KEYS: &[&str] = &["topic", "circle_id", "cursor", "limit", "peer_id"];
const ACK_KEYS: &[&str] = &["topic", "circle_id", "up_to_seq", "msg_ids"];
const STATUS_KEYS: &[&str] = &["topic", "circle_id"];

pub(crate) fn validate_actor_kind(p: &Value) -> Result<(), GuardrailError> {
    match p.get("actor_kind") {
        None | Some(Value::Null) => Ok(()),
        Some(Value::String(raw)) => {
            let trimmed = raw.trim();
            if trimmed.eq_ignore_ascii_case("human") || trimmed.eq_ignore_ascii_case("ai") {
                Ok(())
            } else {
                Err(GuardrailError::invalid_argument(
                    "actor_kind",
                    "actor_kind must be human or ai",
                ))
            }
        }
        Some(_) => Err(GuardrailError::invalid_argument(
            "actor_kind",
            "actor_kind must be a string",
        )),
    }
}

pub(crate) fn parse_send_input(p: &Value) -> Result<SyncSendInput, GuardrailError> {
    let obj = JsonObj::from_value(p, false)?;
    obj.deny_unknown(SEND_KEYS, RPC_META_KEYS)?;

    let topic = validate_topic_slug(&obj.req_str("topic")?)?;
    let circle_id = match obj.opt_str("circle_id")? {
        Some(raw) => validate_circle_id(&raw)?,
        None => PERSONAL_CIRCLE_ID.to_string(),
    };
    let target_peer = match obj.opt_str("target_peer_id")? {
        Some(raw) => validate_target_peer(&raw)?,
        None => TargetPeer::BroadcastOnline,
    };
    let msg_id = validate_msg_id(&obj.req_str("msg_id")?)?;
    let ciphertext = OpaqueCiphertext::new_verified(&obj.req_str("ciphertext_b64")?)?;
    let ttl_sec = validate_ttl_sec(obj.opt_u64("ttl_sec")?.unwrap_or(DEFAULT_SYNC_TTL_SECS))?;
    let require_online = obj.opt_bool("require_online")?.unwrap_or(false);

    Ok(SyncSendInput {
        topic,
        circle_id,
        target_peer,
        msg_id,
        ciphertext,
        ttl_sec,
        require_online,
    })
}

pub(crate) fn parse_recv_query(p: &Value) -> Result<SyncRecvQuery, GuardrailError> {
    let obj = JsonObj::from_value(p, false)?;
    obj.deny_unknown(RECV_KEYS, RPC_META_KEYS)?;

    let topic = validate_topic_slug(&obj.req_str("topic")?)?;
    let circle_id = match obj.opt_str("circle_id")? {
        Some(raw) => validate_circle_id(&raw)?,
        None => PERSONAL_CIRCLE_ID.to_string(),
    };
    let cursor = obj.opt_u64("cursor")?.unwrap_or(0);
    let limit_u64 = obj.opt_u64("limit")?.unwrap_or(DEFAULT_RECV_LIMIT as u64);
    if limit_u64 == 0 || limit_u64 > MAX_RECV_LIMIT as u64 {
        return Err(GuardrailError::invalid_argument(
            "limit",
            &format!("limit must be 1..={MAX_RECV_LIMIT}"),
        ));
    }
    let peer_id = match obj.opt_str("peer_id")? {
        Some(raw) => Some(validate_peer_id(&raw, "peer_id")?),
        None => None,
    };

    Ok(SyncRecvQuery {
        topic,
        circle_id,
        cursor,
        limit: limit_u64 as usize,
        peer_id,
    })
}

pub(crate) fn parse_ack_input(p: &Value) -> Result<SyncAckInput, GuardrailError> {
    let obj = JsonObj::from_value(p, false)?;
    obj.deny_unknown(ACK_KEYS, RPC_META_KEYS)?;

    let topic = validate_topic_slug(&obj.req_str("topic")?)?;
    let circle_id = match obj.opt_str("circle_id")? {
        Some(raw) => validate_circle_id(&raw)?,
        None => PERSONAL_CIRCLE_ID.to_string(),
    };
    let up_to_seq = obj.opt_u64("up_to_seq")?;
    let raw_ids = obj.opt_str_vec("msg_ids")?.unwrap_or_default();
    if raw_ids.len() > MAX_ACK_MSG_IDS {
        return Err(GuardrailError::invalid_argument(
            "msg_ids",
            &format!("msg_ids count exceeds max {MAX_ACK_MSG_IDS}"),
        ));
    }
    let mut msg_ids = Vec::with_capacity(raw_ids.len());
    for raw in raw_ids {
        msg_ids.push(validate_msg_id(&raw)?);
    }
    if up_to_seq.is_none() && msg_ids.is_empty() {
        return Err(GuardrailError::invalid_argument(
            "up_to_seq",
            "specify up_to_seq and/or non-empty msg_ids",
        ));
    }

    Ok(SyncAckInput {
        topic,
        circle_id,
        up_to_seq,
        msg_ids,
    })
}

pub(crate) fn parse_status_filter(
    p: &Value,
) -> Result<(Option<String>, Option<String>), GuardrailError> {
    let obj = JsonObj::from_value(p, true)?;
    obj.deny_unknown(STATUS_KEYS, RPC_META_KEYS)?;
    let topic = match obj.opt_str("topic")? {
        Some(raw) => Some(validate_topic_slug(&raw)?),
        None => None,
    };
    let circle_id = match obj.opt_str("circle_id")? {
        Some(raw) => Some(validate_circle_id(&raw)?),
        None => None,
    };
    Ok((topic, circle_id))
}
