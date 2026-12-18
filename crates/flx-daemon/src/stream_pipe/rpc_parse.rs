//! Strict JSON-RPC parameter parsers (`deny_unknown` + `trim` + slug/MAC/base64 guards)
//! for `stream.open`, `stream.send`, `stream.recv`, `stream.close`, and `stream.status`.

use flx_core::{GuardrailError, JsonObj};
use flx_mesh::PERSONAL_CIRCLE_ID;
use serde_json::Value;

use crate::sync_pipe::{validate_circle_id, validate_peer_id};
use crate::transfer_pipe::decode_mac_hex;
use crate::tunnel::guard::contains_control_or_invisible;

use super::abr::{
    DEFAULT_FEEDBACK_WINDOW_MS, MAX_FEEDBACK_ACKED_BYTES, MAX_FEEDBACK_JITTER_MS,
    MAX_FEEDBACK_RTT_MS, MAX_FEEDBACK_WINDOW_MS, MAX_LOSS_RATE_BPS, StreamActivePath,
    StreamFeedbackInput, StreamTransportMode,
};
use super::codec::{
    validate_close_reason, validate_max_age_ms, validate_owner_app, validate_stream_id,
    validate_stream_ttl,
};
use super::dto::{StreamOpenInput, StreamRecvQuery, StreamSendInput, StreamStatusQuery};
use super::types::{
    DEFAULT_STREAM_RECV_LIMIT, DEFAULT_STREAM_STATUS_LIMIT, DEFAULT_STREAM_TTL_SECS,
    MAX_STREAM_RECV_LIMIT, MAX_STREAM_STATUS_LIMIT, OpaqueStreamPayload, StreamDirection,
    StreamLane,
};

const RPC_META_KEYS: &[&str] = &[
    "actor_kind",
    "actor_id",
    "client_plane",
    "qos_class",
    "trust",
    "locale",
];

const OPEN_KEYS: &[&str] = &[
    "peer_id",
    "circle_id",
    "stream_id",
    "owner_app",
    "ttl_secs",
    "expires_at_ms",
    "require_online",
    "transport_mode",
    "fec_enabled",
];

const SEND_KEYS: &[&str] = &[
    "stream_id",
    "lane",
    "seq",
    "payload_b64",
    "circle_mac",
    "sender_peer_id",
    "max_age_ms",
    "expires_at_ms",
    "direction",
];

const RECV_KEYS: &[&str] = &["stream_id", "lane", "limit"];
const CLOSE_KEYS: &[&str] = &["stream_id", "reason"];
const STATUS_KEYS: &[&str] = &["stream_id", "circle_id", "limit"];
const FEEDBACK_KEYS: &[&str] = &[
    "stream_id",
    "rtt_ms",
    "jitter_ms",
    "loss_rate_bps",
    "acked_bytes",
    "window_ms",
    "probed_path",
    "lan_available",
    "p2p_available",
];

fn parse_transport_mode(raw: &str) -> Result<StreamTransportMode, GuardrailError> {
    if contains_control_or_invisible(raw) {
        return Err(GuardrailError::invalid_argument(
            "transport_mode",
            "transport_mode contains forbidden control or invisible characters",
        ));
    }
    StreamTransportMode::parse(raw).ok_or_else(|| {
        GuardrailError::invalid_argument(
            "transport_mode",
            "transport_mode must be datagram_hybrid or reliable_only",
        )
    })
}

fn parse_active_path(raw: &str) -> Result<StreamActivePath, GuardrailError> {
    if contains_control_or_invisible(raw) {
        return Err(GuardrailError::invalid_argument(
            "probed_path",
            "probed_path contains forbidden control or invisible characters",
        ));
    }
    StreamActivePath::parse(raw).ok_or_else(|| {
        GuardrailError::invalid_argument(
            "probed_path",
            "probed_path must be lan_direct|p2p_punch|relay_fallback",
        )
    })
}

fn parse_lane(raw: &str) -> Result<StreamLane, GuardrailError> {
    if contains_control_or_invisible(raw) {
        return Err(GuardrailError::invalid_argument(
            "lane",
            "lane contains forbidden control or invisible characters",
        ));
    }
    StreamLane::parse(raw).ok_or_else(|| {
        GuardrailError::invalid_argument(
            "lane",
            "lane must be signaling|control_tunnel|spatial_sensor|realtime_av",
        )
    })
}

fn parse_direction(raw: &str) -> Result<StreamDirection, GuardrailError> {
    if contains_control_or_invisible(raw) {
        return Err(GuardrailError::invalid_argument(
            "direction",
            "direction contains forbidden control or invisible characters",
        ));
    }
    StreamDirection::parse(raw).ok_or_else(|| {
        GuardrailError::invalid_argument("direction", "direction must be outbound or inbound")
    })
}

pub(crate) fn parse_stream_open(p: &Value) -> Result<StreamOpenInput, GuardrailError> {
    let obj = JsonObj::from_value(p, false)?;
    obj.deny_unknown(OPEN_KEYS, RPC_META_KEYS)?;

    let peer_id = validate_peer_id(&obj.req_str("peer_id")?, "peer_id")?;
    let circle_id = match obj.opt_str("circle_id")? {
        Some(raw) => validate_circle_id(&raw)?,
        None => PERSONAL_CIRCLE_ID.to_string(),
    };
    let stream_id = match obj.opt_str("stream_id")? {
        Some(raw) => Some(validate_stream_id(&raw)?),
        None => None,
    };
    let owner_app = match obj.opt_str("owner_app")? {
        Some(raw) => Some(validate_owner_app(&raw)?),
        None => None,
    };
    let ttl_secs =
        validate_stream_ttl(obj.opt_u64("ttl_secs")?.unwrap_or(DEFAULT_STREAM_TTL_SECS))?;
    let expires_at_ms = obj.opt_u64("expires_at_ms")?;
    let require_online = obj.opt_bool("require_online")?.unwrap_or(true);
    let transport_mode = match obj.opt_str("transport_mode")? {
        Some(raw) => parse_transport_mode(&raw)?,
        None => StreamTransportMode::DatagramHybrid,
    };
    let fec_enabled = obj.opt_bool("fec_enabled")?.unwrap_or(matches!(
        transport_mode,
        StreamTransportMode::DatagramHybrid
    ));

    Ok(StreamOpenInput {
        peer_id,
        circle_id,
        stream_id,
        owner_app,
        ttl_secs,
        expires_at_ms,
        require_online,
        transport_mode,
        fec_enabled,
    })
}

pub(crate) fn parse_stream_send(p: &Value) -> Result<StreamSendInput, GuardrailError> {
    let obj = JsonObj::from_value(p, false)?;
    obj.deny_unknown(SEND_KEYS, RPC_META_KEYS)?;

    let stream_id = validate_stream_id(&obj.req_str("stream_id")?)?;
    let lane = parse_lane(&obj.req_str("lane")?)?;
    let seq = obj.req_u64("seq")?;
    let payload = OpaqueStreamPayload::new_verified(&obj.req_str("payload_b64")?)?;
    let direction = match obj.opt_str("direction")? {
        Some(raw) => parse_direction(&raw)?,
        None => StreamDirection::Outbound,
    };
    let circle_mac = match obj.opt_str("circle_mac")? {
        Some(raw) => Some(decode_mac_hex(&raw, "circle_mac")?),
        None => None,
    };
    if direction == StreamDirection::Inbound && circle_mac.is_none() {
        return Err(GuardrailError::unauthorized(
            "stream.send",
            "inbound stream frame requires circle_mac",
        ));
    }
    let sender_peer_id = match obj.opt_str("sender_peer_id")? {
        Some(raw) => Some(validate_peer_id(&raw, "sender_peer_id")?),
        None => None,
    };
    let max_age_ms = match obj.opt_u64("max_age_ms")? {
        Some(ms) => Some(validate_max_age_ms(ms)?),
        None => None,
    };
    let expires_at_ms = obj.opt_u64("expires_at_ms")?;

    Ok(StreamSendInput {
        stream_id,
        lane,
        seq,
        payload,
        circle_mac,
        sender_peer_id,
        max_age_ms,
        expires_at_ms,
        direction,
    })
}

pub(crate) fn parse_stream_recv(p: &Value) -> Result<StreamRecvQuery, GuardrailError> {
    let obj = JsonObj::from_value(p, false)?;
    obj.deny_unknown(RECV_KEYS, RPC_META_KEYS)?;

    let stream_id = validate_stream_id(&obj.req_str("stream_id")?)?;
    let lane = match obj.opt_str("lane")? {
        Some(raw) => Some(parse_lane(&raw)?),
        None => None,
    };
    let limit_u64 = obj
        .opt_u64("limit")?
        .unwrap_or(DEFAULT_STREAM_RECV_LIMIT as u64);
    if limit_u64 == 0 || limit_u64 > MAX_STREAM_RECV_LIMIT as u64 {
        return Err(GuardrailError::invalid_argument(
            "limit",
            &format!("limit must be 1..={MAX_STREAM_RECV_LIMIT}"),
        ));
    }
    Ok(StreamRecvQuery {
        stream_id,
        lane,
        limit: limit_u64 as usize,
    })
}

pub(crate) fn parse_stream_close(p: &Value) -> Result<(String, Option<String>), GuardrailError> {
    let obj = JsonObj::from_value(p, false)?;
    obj.deny_unknown(CLOSE_KEYS, RPC_META_KEYS)?;
    let stream_id = validate_stream_id(&obj.req_str("stream_id")?)?;
    let reason = match obj.opt_str("reason")? {
        Some(raw) => Some(validate_close_reason(&raw)?),
        None => None,
    };
    Ok((stream_id, reason))
}

pub(crate) fn parse_stream_status(p: &Value) -> Result<StreamStatusQuery, GuardrailError> {
    let obj = JsonObj::from_value(p, true)?;
    obj.deny_unknown(STATUS_KEYS, RPC_META_KEYS)?;
    let stream_id = match obj.opt_str("stream_id")? {
        Some(raw) => Some(validate_stream_id(&raw)?),
        None => None,
    };
    let circle_id = match obj.opt_str("circle_id")? {
        Some(raw) => Some(validate_circle_id(&raw)?),
        None => None,
    };
    let limit_u64 = obj
        .opt_u64("limit")?
        .unwrap_or(DEFAULT_STREAM_STATUS_LIMIT as u64);
    if limit_u64 == 0 || limit_u64 > MAX_STREAM_STATUS_LIMIT as u64 {
        return Err(GuardrailError::invalid_argument(
            "limit",
            &format!("limit must be 1..={MAX_STREAM_STATUS_LIMIT}"),
        ));
    }
    Ok(StreamStatusQuery {
        stream_id,
        circle_id,
        limit: limit_u64 as usize,
    })
}

pub(crate) fn parse_stream_feedback(p: &Value) -> Result<StreamFeedbackInput, GuardrailError> {
    let obj = JsonObj::from_value(p, false)?;
    obj.deny_unknown(FEEDBACK_KEYS, RPC_META_KEYS)?;

    let stream_id = validate_stream_id(&obj.req_str("stream_id")?)?;
    let rtt_u64 = obj.req_u64("rtt_ms")?;
    if rtt_u64 > MAX_FEEDBACK_RTT_MS as u64 {
        return Err(GuardrailError::invalid_argument(
            "rtt_ms",
            &format!("rtt_ms must be 0..={MAX_FEEDBACK_RTT_MS}"),
        ));
    }
    let jitter_u64 = obj.opt_u64("jitter_ms")?.unwrap_or(0);
    if jitter_u64 > MAX_FEEDBACK_JITTER_MS as u64 {
        return Err(GuardrailError::invalid_argument(
            "jitter_ms",
            &format!("jitter_ms must be 0..={MAX_FEEDBACK_JITTER_MS}"),
        ));
    }
    let loss_u64 = obj.req_u64("loss_rate_bps")?;
    if loss_u64 > MAX_LOSS_RATE_BPS as u64 {
        return Err(GuardrailError::invalid_argument(
            "loss_rate_bps",
            &format!("loss_rate_bps must be 0..={MAX_LOSS_RATE_BPS}"),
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
        Some(raw) => Some(parse_active_path(&raw)?),
        None => None,
    };
    let lan_available = obj.opt_bool("lan_available")?;
    let p2p_available = obj.opt_bool("p2p_available")?;

    Ok(StreamFeedbackInput {
        stream_id,
        rtt_ms: rtt_u64 as u32,
        jitter_ms: jitter_u64 as u32,
        loss_rate_bps: loss_u64 as u16,
        acked_bytes,
        window_ms: window_u64 as u32,
        probed_path,
        lan_available,
        p2p_available,
    })
}
