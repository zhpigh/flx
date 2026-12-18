//! Circle peer membership/online verification and frame MAC sign/verify helpers.
//!
//! Always acquires `circles.read()` briefly without holding `stream_pipe` locks or performing I/O.

use flx_core::GuardrailError;
use flx_mesh::CircleManager;
use tokio::sync::RwLock;

use super::codec::{
    StreamFrameMacFields, clamp_frame_deadline_ms, sign_stream_frame_mac, verify_stream_frame_mac,
};
use super::dto::StreamSendInput;
use super::fec_types::StreamFecRecoverInput;
use super::types::{MAX_FRAME_MAX_AGE_MS, StreamDirection};

pub(super) struct SessionBinding {
    pub(super) circle_id: String,
    pub(super) peer_id: String,
    pub(super) local_peer_id: String,
    pub(super) require_online: bool,
    pub(super) expires_at_ms: u64,
}

pub(super) async fn check_circle_peer(
    circles: &RwLock<CircleManager>,
    circle_id: &str,
    peer_id: &str,
    require_online: bool,
    step: &str,
) -> Result<(), GuardrailError> {
    let c = circles.read().await;
    let circle = c
        .get_circle(circle_id)
        .ok_or_else(|| GuardrailError::not_found(circle_id))?;
    if !circle.enabled {
        return Err(GuardrailError::conflict(&format!(
            "circle '{circle_id}' is disabled"
        )));
    }
    let Some(peer) = circle.peers.iter().find(|p| p.peer_id == peer_id) else {
        return Err(GuardrailError::unauthorized(
            step,
            "target peer does not belong to circle",
        ));
    };
    if require_online && !peer.online {
        return Err(GuardrailError::conflict("target peer is offline"));
    }
    Ok(())
}

/// Strictly bind `input.sender_peer_id` to the session's authoritative sender per direction,
/// preventing `local_peer_id` spoofing from bypassing circle membership/online checks.
pub(super) fn resolve_bound_sender<'a>(
    binding: &'a SessionBinding,
    local_id: &str,
    input: &StreamSendInput,
) -> Result<&'a str, GuardrailError> {
    match input.direction {
        StreamDirection::Outbound => {
            if binding.local_peer_id != local_id {
                return Err(GuardrailError::unauthorized(
                    "stream.send",
                    "local_peer_id mismatch for stream session",
                ));
            }
            if let Some(ref supplied) = input.sender_peer_id
                && supplied != &binding.local_peer_id
            {
                return Err(GuardrailError::unauthorized(
                    "stream.send",
                    "outbound sender_peer_id must match local_peer_id",
                ));
            }
            Ok(binding.local_peer_id.as_str())
        }
        StreamDirection::Inbound => {
            if let Some(ref supplied) = input.sender_peer_id
                && supplied != &binding.peer_id
            {
                return Err(GuardrailError::unauthorized(
                    "stream.send",
                    "inbound sender_peer_id does not match stream peer",
                ));
            }
            Ok(binding.peer_id.as_str())
        }
    }
}

/// Authenticate or verify a stream frame under a short `circles.read()` guard and clamp its
/// deadline to both `now_ms + MAX_FRAME_MAX_AGE_MS` and `binding.expires_at_ms`.
pub(super) async fn authenticate_or_verify_frame(
    circles: &RwLock<CircleManager>,
    binding: &SessionBinding,
    expected_sender: &str,
    input: &StreamSendInput,
    now_ms: u64,
) -> Result<([u8; 32], u64), GuardrailError> {
    let c = circles.read().await;
    let circle = c
        .get_circle(&binding.circle_id)
        .ok_or_else(|| GuardrailError::not_found(&binding.circle_id))?;
    if !circle.enabled {
        return Err(GuardrailError::conflict(&format!(
            "circle '{}' is disabled",
            binding.circle_id
        )));
    }
    let Some(peer) = circle.peers.iter().find(|p| p.peer_id == binding.peer_id) else {
        return Err(GuardrailError::unauthorized(
            "stream.send",
            "stream peer does not belong to circle",
        ));
    };
    if binding.require_online && !peer.online {
        return Err(GuardrailError::conflict("stream peer is offline"));
    }

    match input.direction {
        StreamDirection::Outbound => {
            let default_age = input.lane.default_max_age_ms();
            let raw_exp = input
                .expires_at_ms
                .unwrap_or_else(|| now_ms.saturating_add(input.max_age_ms.unwrap_or(default_age)));
            let age_cap = input.max_age_ms.unwrap_or(MAX_FRAME_MAX_AGE_MS);
            let clamped = clamp_frame_deadline_ms(raw_exp, now_ms, binding.expires_at_ms, age_cap);
            if clamped <= now_ms {
                return Err(GuardrailError::conflict("stream frame already expired"));
            }
            if let Some(provided) = input.circle_mac {
                let check_fields = StreamFrameMacFields {
                    circle_id: &binding.circle_id,
                    stream_id: &input.stream_id,
                    sender_peer_id: expected_sender,
                    lane: input.lane,
                    seq: input.seq,
                    expires_at_ms: raw_exp,
                    payload_b64: input.payload.as_b64_str(),
                };
                if !verify_stream_frame_mac(&c, &check_fields, &provided) {
                    return Err(GuardrailError::unauthorized(
                        "stream.send",
                        "outbound circle_mac verification failed",
                    ));
                }
            }
            let mac = sign_stream_frame_mac(
                &c,
                &StreamFrameMacFields {
                    circle_id: &binding.circle_id,
                    stream_id: &input.stream_id,
                    sender_peer_id: expected_sender,
                    lane: input.lane,
                    seq: input.seq,
                    expires_at_ms: clamped,
                    payload_b64: input.payload.as_b64_str(),
                },
            )?;
            Ok((mac, clamped))
        }
        StreamDirection::Inbound => {
            let provided = input.circle_mac.ok_or_else(|| {
                GuardrailError::unauthorized(
                    "stream.send",
                    "inbound stream frame requires circle_mac",
                )
            })?;
            let raw_exp = input.expires_at_ms.unwrap_or(binding.expires_at_ms);
            let fields = StreamFrameMacFields {
                circle_id: &binding.circle_id,
                stream_id: &input.stream_id,
                sender_peer_id: expected_sender,
                lane: input.lane,
                seq: input.seq,
                expires_at_ms: raw_exp,
                payload_b64: input.payload.as_b64_str(),
            };
            if !verify_stream_frame_mac(&c, &fields, &provided) {
                return Err(GuardrailError::unauthorized(
                    "stream.send",
                    "inbound circle_mac verification failed",
                ));
            }
            let age_cap = input.max_age_ms.unwrap_or(MAX_FRAME_MAX_AGE_MS);
            let clamped = clamp_frame_deadline_ms(raw_exp, now_ms, binding.expires_at_ms, age_cap);
            if clamped <= now_ms {
                return Err(GuardrailError::conflict("stream frame already expired"));
            }
            Ok((provided, clamped))
        }
    }
}

pub(super) fn check_circle_active_peer(
    c: &CircleManager,
    binding: &SessionBinding,
    step: &str,
) -> Result<(), GuardrailError> {
    let circle = c
        .get_circle(&binding.circle_id)
        .ok_or_else(|| GuardrailError::not_found(&binding.circle_id))?;
    if !circle.enabled {
        return Err(GuardrailError::conflict(&format!(
            "circle '{}' is disabled",
            binding.circle_id
        )));
    }
    let Some(peer) = circle.peers.iter().find(|p| p.peer_id == binding.peer_id) else {
        return Err(GuardrailError::unauthorized(
            step,
            "stream peer does not belong to circle",
        ));
    };
    if binding.require_online && !peer.online {
        return Err(GuardrailError::conflict("stream peer is offline"));
    }
    Ok(())
}

pub(super) fn resolve_fec_sender<'a>(
    binding: &'a SessionBinding,
    local_id: &str,
    input: &StreamFecRecoverInput,
) -> Result<&'a str, GuardrailError> {
    match input.direction {
        Some(StreamDirection::Outbound) => {
            if binding.local_peer_id != local_id
                || input
                    .sender_peer_id
                    .as_deref()
                    .is_some_and(|s| s != binding.local_peer_id)
            {
                return Err(GuardrailError::unauthorized(
                    "stream.fec_recover",
                    "outbound sender_peer_id must match local_peer_id",
                ));
            }
            Ok(binding.local_peer_id.as_str())
        }
        Some(StreamDirection::Inbound) => {
            if input
                .sender_peer_id
                .as_deref()
                .is_some_and(|s| s != binding.peer_id)
            {
                return Err(GuardrailError::unauthorized(
                    "stream.fec_recover",
                    "inbound sender_peer_id does not match stream peer",
                ));
            }
            Ok(binding.peer_id.as_str())
        }
        None => match input.sender_peer_id.as_deref() {
            Some(s) if s == binding.local_peer_id && binding.local_peer_id == local_id => {
                Ok(binding.local_peer_id.as_str())
            }
            Some(s) if s == binding.peer_id => Ok(binding.peer_id.as_str()),
            Some(_) => Err(GuardrailError::unauthorized(
                "stream.fec_recover",
                "sender_peer_id does not match stream binding",
            )),
            None => Ok(binding.peer_id.as_str()),
        },
    }
}
