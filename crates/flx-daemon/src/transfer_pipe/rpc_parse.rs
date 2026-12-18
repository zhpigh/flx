//! Strict JSON-RPC parameter parsers (`deny_unknown` + `trim` + slug/hash/MAC guards)
//! for `transfer.offer` (Wave 63 pipe), `transfer.accept`, `transfer.chunk`,
//! `transfer.status`, `transfer.list`, and `transfer.cancel`.

use flx_core::{GuardrailError, JsonObj, QosClass, is_valid_identifier_slug};
use flx_mesh::PERSONAL_CIRCLE_ID;
use serde_json::Value;

use crate::sync_pipe::{validate_circle_id, validate_peer_id};
use crate::tunnel::guard::contains_control_or_invisible;

use super::codec::{
    decode_chunk_b64, decode_mac_hex, validate_safe_basename, validate_sha256_hex,
    validate_transfer_id_slug, validate_transfer_ttl,
};
use super::types::{
    DEFAULT_PIPE_CHUNK_BYTES, DEFAULT_TRANSFER_LIST_LIMIT, DEFAULT_TRANSFER_TTL_SECS,
    MAX_PIPE_CHUNK_BYTES, MAX_TRANSFER_LIST_LIMIT, MIN_PIPE_CHUNK_BYTES, PipeTransferState,
    TransferAcceptInput, TransferChunkInput, TransferListFilter, TransferOfferInput,
};

const RPC_META_KEYS: &[&str] = &[
    "actor_kind",
    "actor_id",
    "client_plane",
    "qos_class",
    "trust",
    "locale",
];

const OFFER_KEYS: &[&str] = &[
    "transfer_id",
    "circle_id",
    "peer_id",
    "sender_peer_id",
    "source_path",
    "file_name",
    "total_bytes",
    "chunk_size",
    "file_sha256",
    "ttl_secs",
    "expires_at_ms",
    "circle_mac",
];

const ACCEPT_KEYS: &[&str] = &["transfer_id", "dest_dir", "overwrite", "circle_mac"];

const CHUNK_KEYS: &[&str] = &[
    "transfer_id",
    "chunk_index",
    "offset",
    "data_b64",
    "chunk_sha256",
    "circle_mac",
    "sender_peer_id",
    "expires_at_ms",
];

const STATUS_KEYS: &[&str] = &["transfer_id"];
const LIST_KEYS: &[&str] = &["state", "circle_id", "limit"];
const CANCEL_KEYS: &[&str] = &["transfer_id", "reason"];

/// Returns `true` when a `transfer.offer` JSON payload targets the Wave 63 pipe rather than
/// the legacy Wave 15A manifest / sandbox `rel_path` offer path.
pub(crate) fn is_wave63_pipe_offer(p: &Value) -> bool {
    let Some(map) = p.as_object() else {
        return false;
    };
    if map.contains_key("manifest")
        || map.contains_key("rel_path")
        || map.contains_key("local_path")
        || map.contains_key("abs_path")
        || map.contains_key("host_path")
    {
        return false;
    }
    OFFER_KEYS.iter().any(|k| map.contains_key(*k))
}

pub(crate) fn parse_pipe_offer(p: &Value) -> Result<TransferOfferInput, GuardrailError> {
    let obj = JsonObj::from_value(p, false)?;
    obj.deny_unknown(OFFER_KEYS, RPC_META_KEYS)?;

    let transfer_id = match obj.opt_str("transfer_id")? {
        Some(raw) => Some(validate_transfer_id_slug(&raw)?),
        None => None,
    };
    let circle_id = match obj.opt_str("circle_id")? {
        Some(raw) => validate_circle_id(&raw)?,
        None => PERSONAL_CIRCLE_ID.to_string(),
    };
    let peer_id = validate_peer_id(&obj.req_str("peer_id")?, "peer_id")?;
    let sender_peer_id = match obj.opt_str("sender_peer_id")? {
        Some(raw) => Some(validate_peer_id(&raw, "sender_peer_id")?),
        None => None,
    };
    let source_path = obj.opt_str("source_path")?;
    let file_name = match obj.opt_str("file_name")? {
        Some(raw) => Some(validate_safe_basename(&raw)?),
        None => None,
    };
    let total_bytes = obj.opt_u64("total_bytes")?;
    let file_sha256 = match obj.opt_str("file_sha256")? {
        Some(raw) => Some(validate_sha256_hex(&raw, "file_sha256")?),
        None => None,
    };
    if source_path.is_none() {
        if file_name.is_none() {
            return Err(GuardrailError::invalid_argument(
                "file_name",
                "provide file_name or source_path",
            ));
        }
        if total_bytes.is_none() {
            return Err(GuardrailError::invalid_argument(
                "total_bytes",
                "total_bytes is required when source_path is omitted",
            ));
        }
        if file_sha256.is_none() {
            return Err(GuardrailError::invalid_argument(
                "file_sha256",
                "file_sha256 is required when source_path is omitted",
            ));
        }
    }

    let chunk_size = match obj.opt_u64("chunk_size")? {
        Some(raw) => {
            let cs = u32::try_from(raw).map_err(|_| {
                GuardrailError::invalid_argument("chunk_size", "chunk_size exceeds u32 range")
            })?;
            if !(MIN_PIPE_CHUNK_BYTES..=MAX_PIPE_CHUNK_BYTES).contains(&cs) {
                return Err(GuardrailError::invalid_argument(
                    "chunk_size",
                    &format!("chunk_size must be {MIN_PIPE_CHUNK_BYTES}..={MAX_PIPE_CHUNK_BYTES}"),
                ));
            }
            cs
        }
        None => DEFAULT_PIPE_CHUNK_BYTES,
    };
    let ttl_secs = validate_transfer_ttl(
        obj.opt_u64("ttl_secs")?
            .unwrap_or(DEFAULT_TRANSFER_TTL_SECS),
    )?;
    let expires_at_ms = obj.opt_u64("expires_at_ms")?;
    let circle_mac = match obj.opt_str("circle_mac")? {
        Some(raw) => Some(decode_mac_hex(&raw, "circle_mac")?),
        None => None,
    };
    let qos_class = match obj.opt_str("qos_class")? {
        Some(raw) => {
            if contains_control_or_invisible(&raw) {
                return Err(GuardrailError::invalid_argument(
                    "qos_class",
                    "qos_class contains forbidden control or invisible characters",
                ));
            }
            QosClass::parse(&raw)
                .ok_or_else(|| GuardrailError::invalid_argument("qos_class", &raw))?
        }
        None => QosClass::Bulk,
    };

    Ok(TransferOfferInput {
        transfer_id,
        circle_id,
        peer_id,
        sender_peer_id,
        source_path,
        file_name,
        total_bytes,
        chunk_size,
        file_sha256,
        ttl_secs,
        expires_at_ms,
        circle_mac,
        qos_class,
    })
}

pub(crate) fn parse_pipe_accept(p: &Value) -> Result<TransferAcceptInput, GuardrailError> {
    let obj = JsonObj::from_value(p, false)?;
    obj.deny_unknown(ACCEPT_KEYS, RPC_META_KEYS)?;

    let transfer_id = validate_transfer_id_slug(&obj.req_str("transfer_id")?)?;
    let dest_dir = obj.req_str("dest_dir")?;
    let overwrite = obj.opt_bool("overwrite")?.unwrap_or(false);
    let circle_mac = match obj.opt_str("circle_mac")? {
        Some(raw) => Some(decode_mac_hex(&raw, "circle_mac")?),
        None => None,
    };

    Ok(TransferAcceptInput {
        transfer_id,
        dest_dir,
        overwrite,
        circle_mac,
    })
}

pub(crate) async fn parse_pipe_chunk(p: &Value) -> Result<TransferChunkInput, GuardrailError> {
    let obj = JsonObj::from_value(p, false)?;
    obj.deny_unknown(CHUNK_KEYS, RPC_META_KEYS)?;

    let transfer_id = validate_transfer_id_slug(&obj.req_str("transfer_id")?)?;
    let chunk_index = obj.req_u32("chunk_index")?;
    let offset = obj.req_u64("offset")?;
    let raw_b64 = obj.req_str("data_b64")?;
    let chunk_sha256 = validate_sha256_hex(&obj.req_str("chunk_sha256")?, "chunk_sha256")?;
    let raw_mac = match obj.opt_str("circle_mac")? {
        Some(raw) => raw,
        None => {
            return Err(GuardrailError::unauthorized(
                "transfer.chunk",
                "missing required circle_mac",
            ));
        }
    };
    let circle_mac = decode_mac_hex(&raw_mac, "circle_mac")?;
    let sender_peer_id = match obj.opt_str("sender_peer_id")? {
        Some(raw) => Some(validate_peer_id(&raw, "sender_peer_id")?),
        None => None,
    };
    let expires_at_ms = obj.opt_u64("expires_at_ms")?;
    let data = if raw_b64.len() >= 16 * 1024 {
        flx_core::spawn_blocking_boxed(move || decode_chunk_b64(&raw_b64))
            .await
            .map_err(|e| {
                GuardrailError::conflict(&format!("chunk b64 decode task failed: {e}"))
            })??
    } else {
        decode_chunk_b64(&raw_b64)?
    };

    Ok(TransferChunkInput {
        transfer_id,
        chunk_index,
        offset,
        data,
        chunk_sha256,
        circle_mac,
        sender_peer_id,
        expires_at_ms,
    })
}

pub(crate) fn parse_status_transfer_id(p: &Value) -> Result<Option<String>, GuardrailError> {
    let obj = JsonObj::from_value(p, true)?;
    obj.deny_unknown(STATUS_KEYS, RPC_META_KEYS)?;
    match obj.opt_str("transfer_id")? {
        None => Ok(None),
        Some(raw) => {
            if contains_control_or_invisible(&raw) {
                return Err(GuardrailError::invalid_argument(
                    "transfer_id",
                    "transfer_id contains forbidden control or invisible characters",
                ));
            }
            let trimmed = raw.trim();
            if !is_valid_identifier_slug(trimmed) {
                return Err(GuardrailError::invalid_argument(
                    "transfer_id",
                    "invalid transfer_id slug",
                ));
            }
            Ok(Some(trimmed.to_string()))
        }
    }
}

pub(crate) fn parse_pipe_list(p: &Value) -> Result<TransferListFilter, GuardrailError> {
    let obj = JsonObj::from_value(p, true)?;
    obj.deny_unknown(LIST_KEYS, RPC_META_KEYS)?;

    let raw_state = obj.opt_str("state")?.unwrap_or_else(|| "all".to_string());
    if contains_control_or_invisible(&raw_state) {
        return Err(GuardrailError::invalid_argument(
            "state",
            "state contains forbidden control or invisible characters",
        ));
    }
    let state = PipeTransferState::parse_filter(&raw_state).ok_or_else(|| {
        GuardrailError::invalid_argument(
            "state",
            "state must be all|offered|active|completed|canceled|failed|expired",
        )
    })?;
    let state_label = match state {
        None => "all".to_string(),
        Some(s) => s.as_str().to_string(),
    };
    let circle_id = match obj.opt_str("circle_id")? {
        Some(raw) => Some(validate_circle_id(&raw)?),
        None => None,
    };
    let limit_u64 = obj
        .opt_u64("limit")?
        .unwrap_or(DEFAULT_TRANSFER_LIST_LIMIT as u64);
    if limit_u64 == 0 || limit_u64 > MAX_TRANSFER_LIST_LIMIT as u64 {
        return Err(GuardrailError::invalid_argument(
            "limit",
            &format!("limit must be 1..={MAX_TRANSFER_LIST_LIMIT}"),
        ));
    }

    Ok(TransferListFilter {
        state_label,
        state,
        circle_id,
        limit: limit_u64 as usize,
    })
}

pub(crate) fn parse_pipe_cancel(p: &Value) -> Result<(String, Option<String>), GuardrailError> {
    let obj = JsonObj::from_value(p, false)?;
    obj.deny_unknown(CANCEL_KEYS, RPC_META_KEYS)?;

    let transfer_id = validate_transfer_id_slug(&obj.req_str("transfer_id")?)?;
    let reason = match obj.opt_str("reason")? {
        Some(raw) => {
            if contains_control_or_invisible(&raw) {
                return Err(GuardrailError::invalid_argument(
                    "reason",
                    "reason contains forbidden control or invisible characters",
                ));
            }
            let trimmed = raw.trim();
            if trimmed.is_empty() || trimmed.len() > 128 {
                return Err(GuardrailError::invalid_argument(
                    "reason",
                    "reason must be 1..=128 bytes",
                ));
            }
            Some(trimmed.to_string())
        }
        None => None,
    };
    Ok((transfer_id, reason))
}
