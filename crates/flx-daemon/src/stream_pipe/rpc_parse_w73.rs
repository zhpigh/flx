//! Strict JSON-RPC parameter parsers (`deny_unknown` + `trim` + bounds/base64/MAC guards)
//! for Wave 73 `stream.fec_encode`, `stream.fec_recover`, and `stream.probe`.

use flx_core::{GuardrailError, JsonObj};
use flx_mesh::{
    REALTIME_FEC_MAX_DATA_SHARDS, REALTIME_FEC_MAX_PARITY_SHARDS, REALTIME_FEC_MAX_REDUNDANCY_BPS,
    REALTIME_FEC_MAX_SHARD_BYTES,
};
use serde_json::Value;

use crate::sync_pipe::{decode_strict_base64, validate_peer_id};
use crate::transfer_pipe::decode_mac_hex;
use crate::tunnel::guard::contains_control_or_invisible;

use super::abr::{
    DEFAULT_FEEDBACK_WINDOW_MS, MAX_FEEDBACK_ACKED_BYTES, MAX_FEEDBACK_WINDOW_MS, StreamActivePath,
};
use super::codec::{validate_max_age_ms, validate_stream_id};
use super::fec_bridge::{
    FecRecoverShardInput, MAX_FEC_FRAME_BYTES, MAX_FEC_SHARDS_PER_BLOCK, StreamFecEncodeInput,
    StreamFecRecoverInput,
};
use super::probe_bridge::{
    DEFAULT_STREAM_PROBE_COUNT, DEFAULT_STREAM_PROBE_TIMEOUT_MS, MAX_STREAM_PROBE_COUNT,
    MAX_STREAM_PROBE_TIMEOUT_MS, MIN_STREAM_PROBE_TIMEOUT_MS, StreamProbeInput,
};
use super::types::StreamDirection;

const RPC_META_KEYS: &[&str] = &[
    "actor_kind",
    "actor_id",
    "client_plane",
    "qos_class",
    "trust",
    "locale",
];

const FEC_ENCODE_KEYS: &[&str] = &[
    "stream_id",
    "frames_b64",
    "block_id",
    "parity_shards",
    "redundancy_bps",
    "sender_peer_id",
    "max_age_ms",
    "expires_at_ms",
];

const FEC_RECOVER_KEYS: &[&str] = &[
    "stream_id",
    "block_id",
    "data_shards",
    "parity_shards",
    "shards",
    "sender_peer_id",
    "direction",
    "expires_at_ms",
    "max_age_ms",
];

const FEC_SHARD_KEYS: &[&str] = &["shard_index", "payload_b64", "circle_mac"];

const PROBE_KEYS: &[&str] = &[
    "stream_id",
    "target",
    "count",
    "timeout_ms",
    "acked_bytes",
    "window_ms",
    "probed_path",
    "lan_available",
    "p2p_available",
];

fn decode_bounded_b64(
    raw: &str,
    field: &str,
    max_bytes: usize,
) -> Result<(String, Vec<u8>), GuardrailError> {
    if contains_control_or_invisible(raw) {
        return Err(GuardrailError::invalid_argument(
            field,
            "contains forbidden control or invisible characters",
        ));
    }
    let trimmed = raw.trim();
    let max_b64 = max_bytes.div_ceil(3) * 4;
    if trimmed.is_empty() || trimmed.len() > max_b64 {
        return Err(GuardrailError::invalid_argument(
            field,
            &format!("base64 must decode to 1..={max_bytes} bytes"),
        ));
    }
    let decoded = decode_strict_base64(trimmed)
        .map_err(|_| GuardrailError::invalid_argument(field, "invalid strict RFC 4648 base64"))?;
    if decoded.is_empty() || decoded.len() > max_bytes {
        return Err(GuardrailError::invalid_argument(
            field,
            &format!("decoded payload must be 1..={max_bytes} bytes"),
        ));
    }
    Ok((trimmed.to_string(), decoded))
}

pub(crate) fn parse_stream_fec_encode(p: &Value) -> Result<StreamFecEncodeInput, GuardrailError> {
    let obj = JsonObj::from_value(p, false)?;
    obj.deny_unknown(FEC_ENCODE_KEYS, RPC_META_KEYS)?;

    let stream_id = validate_stream_id(&obj.req_str("stream_id")?)?;
    let raw_frames = p
        .get("frames_b64")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            GuardrailError::invalid_argument("frames_b64", "frames_b64 must be an array of strings")
        })?;
    if raw_frames.is_empty() || raw_frames.len() > REALTIME_FEC_MAX_DATA_SHARDS {
        return Err(GuardrailError::invalid_argument(
            "frames_b64",
            &format!("frames_b64 length must be 1..={REALTIME_FEC_MAX_DATA_SHARDS}"),
        ));
    }
    let mut frames = Vec::with_capacity(raw_frames.len());
    for item in raw_frames {
        let s = item.as_str().ok_or_else(|| {
            GuardrailError::invalid_argument("frames_b64", "every frame must be a base64 string")
        })?;
        let (_, bytes) = decode_bounded_b64(s, "frames_b64", MAX_FEC_FRAME_BYTES)?;
        frames.push(bytes);
    }

    let block_id = obj.opt_u64("block_id")?;
    let parity_shards = match obj.opt_u64("parity_shards")? {
        Some(m) if m > REALTIME_FEC_MAX_PARITY_SHARDS as u64 => {
            return Err(GuardrailError::invalid_argument(
                "parity_shards",
                &format!("parity_shards must be 0..={REALTIME_FEC_MAX_PARITY_SHARDS}"),
            ));
        }
        Some(m) => Some(m as usize),
        None => None,
    };
    let redundancy_bps = match obj.opt_u64("redundancy_bps")? {
        Some(b) if b > REALTIME_FEC_MAX_REDUNDANCY_BPS as u64 => {
            return Err(GuardrailError::invalid_argument(
                "redundancy_bps",
                &format!("redundancy_bps must be 0..={REALTIME_FEC_MAX_REDUNDANCY_BPS}"),
            ));
        }
        Some(b) => Some(b as u16),
        None => None,
    };
    let sender_peer_id = match obj.opt_str("sender_peer_id")? {
        Some(raw) => Some(validate_peer_id(&raw, "sender_peer_id")?),
        None => None,
    };
    let max_age_ms = match obj.opt_u64("max_age_ms")? {
        Some(ms) => Some(validate_max_age_ms(ms)?),
        None => None,
    };
    let expires_at_ms = obj.opt_u64("expires_at_ms")?;

    Ok(StreamFecEncodeInput {
        stream_id,
        frames,
        block_id,
        parity_shards,
        redundancy_bps,
        sender_peer_id,
        max_age_ms,
        expires_at_ms,
    })
}

pub(crate) fn parse_stream_fec_recover(p: &Value) -> Result<StreamFecRecoverInput, GuardrailError> {
    let obj = JsonObj::from_value(p, false)?;
    obj.deny_unknown(FEC_RECOVER_KEYS, RPC_META_KEYS)?;

    let stream_id = validate_stream_id(&obj.req_str("stream_id")?)?;
    let block_id = obj.req_u64("block_id")?;
    let k = obj.req_u64("data_shards")?;
    let m = obj.req_u64("parity_shards")?;
    if k == 0
        || k > REALTIME_FEC_MAX_DATA_SHARDS as u64
        || m > REALTIME_FEC_MAX_PARITY_SHARDS as u64
    {
        return Err(GuardrailError::invalid_argument(
            "data_shards",
            &format!(
                "data_shards must be 1..={REALTIME_FEC_MAX_DATA_SHARDS} and parity_shards 0..={REALTIME_FEC_MAX_PARITY_SHARDS}"
            ),
        ));
    }

    let raw_shards = p.get("shards").and_then(Value::as_array).ok_or_else(|| {
        GuardrailError::invalid_argument("shards", "shards must be a non-empty array")
    })?;
    if raw_shards.is_empty() || raw_shards.len() > MAX_FEC_SHARDS_PER_BLOCK {
        return Err(GuardrailError::invalid_argument(
            "shards",
            &format!("shards length must be 1..={MAX_FEC_SHARDS_PER_BLOCK}"),
        ));
    }
    let mut shards = Vec::with_capacity(raw_shards.len());
    for item in raw_shards {
        let so = JsonObj::from_value(item, false)?;
        so.deny_unknown(FEC_SHARD_KEYS, &[])?;
        let idx = so.req_u64("shard_index")?;
        if idx >= k + m {
            return Err(GuardrailError::invalid_argument(
                "shard_index",
                "shard_index out of bounds for data_shards + parity_shards",
            ));
        }
        let (payload_b64, payload_bytes) = decode_bounded_b64(
            &so.req_str("payload_b64")?,
            "payload_b64",
            REALTIME_FEC_MAX_SHARD_BYTES,
        )?;
        let mac_raw = so.req_str("circle_mac")?;
        let circle_mac = decode_mac_hex(&mac_raw, "circle_mac")?;
        shards.push(FecRecoverShardInput {
            shard_index: idx as usize,
            payload_b64,
            payload_bytes,
            circle_mac,
        });
    }

    let sender_peer_id = match obj.opt_str("sender_peer_id")? {
        Some(raw) => Some(validate_peer_id(&raw, "sender_peer_id")?),
        None => None,
    };
    let direction = match obj.opt_str("direction")? {
        Some(raw) => {
            if contains_control_or_invisible(&raw) {
                return Err(GuardrailError::invalid_argument(
                    "direction",
                    "direction contains forbidden control or invisible characters",
                ));
            }
            Some(StreamDirection::parse(&raw).ok_or_else(|| {
                GuardrailError::invalid_argument(
                    "direction",
                    "direction must be outbound or inbound",
                )
            })?)
        }
        None => None,
    };
    let max_age_ms = match obj.opt_u64("max_age_ms")? {
        Some(ms) => Some(validate_max_age_ms(ms)?),
        None => None,
    };
    let expires_at_ms = obj.opt_u64("expires_at_ms")?;

    Ok(StreamFecRecoverInput {
        stream_id,
        block_id,
        data_shards: k as usize,
        parity_shards: m as usize,
        shards,
        sender_peer_id,
        direction,
        expires_at_ms,
        max_age_ms,
    })
}

pub(crate) fn parse_stream_probe(p: &Value) -> Result<StreamProbeInput, GuardrailError> {
    let obj = JsonObj::from_value(p, false)?;
    obj.deny_unknown(PROBE_KEYS, RPC_META_KEYS)?;

    let stream_id = validate_stream_id(&obj.req_str("stream_id")?)?;
    let target = obj.req_str("target")?;
    let count_u64 = obj
        .opt_u64("count")?
        .unwrap_or(DEFAULT_STREAM_PROBE_COUNT as u64);
    if count_u64 == 0 || count_u64 > MAX_STREAM_PROBE_COUNT as u64 {
        return Err(GuardrailError::invalid_argument(
            "count",
            &format!("count must be 1..={MAX_STREAM_PROBE_COUNT}"),
        ));
    }
    let timeout_ms = obj
        .opt_u64("timeout_ms")?
        .unwrap_or(DEFAULT_STREAM_PROBE_TIMEOUT_MS);
    if !(MIN_STREAM_PROBE_TIMEOUT_MS..=MAX_STREAM_PROBE_TIMEOUT_MS).contains(&timeout_ms) {
        return Err(GuardrailError::invalid_argument(
            "timeout_ms",
            &format!(
                "timeout_ms must be {MIN_STREAM_PROBE_TIMEOUT_MS}..={MAX_STREAM_PROBE_TIMEOUT_MS}"
            ),
        ));
    }
    let acked_bytes = obj.opt_u64("acked_bytes")?.unwrap_or(0);
    if acked_bytes > MAX_FEEDBACK_ACKED_BYTES {
        return Err(GuardrailError::invalid_argument(
            "acked_bytes",
            &format!("acked_bytes must be 0..={MAX_FEEDBACK_ACKED_BYTES}"),
        ));
    }
    let window_u64 = obj
        .opt_u64("window_ms")?
        .unwrap_or(DEFAULT_FEEDBACK_WINDOW_MS as u64);
    if window_u64 == 0 || window_u64 > MAX_FEEDBACK_WINDOW_MS as u64 {
        return Err(GuardrailError::invalid_argument(
            "window_ms",
            &format!("window_ms must be 1..={MAX_FEEDBACK_WINDOW_MS}"),
        ));
    }
    let probed_path = match obj.opt_str("probed_path")? {
        Some(raw) => {
            if contains_control_or_invisible(&raw) {
                return Err(GuardrailError::invalid_argument(
                    "probed_path",
                    "probed_path contains forbidden control or invisible characters",
                ));
            }
            Some(StreamActivePath::parse(&raw).ok_or_else(|| {
                GuardrailError::invalid_argument(
                    "probed_path",
                    "probed_path must be lan_direct|p2p_punch|relay_fallback",
                )
            })?)
        }
        None => None,
    };
    Ok(StreamProbeInput {
        stream_id,
        target,
        count: count_u64 as usize,
        timeout_ms,
        acked_bytes,
        window_ms: window_u64 as u32,
        probed_path,
        lan_available: obj.opt_bool("lan_available")?,
        p2p_available: obj.opt_bool("p2p_available")?,
    })
}
