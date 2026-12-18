//! Execution layer for `flxctl stream open|send|recv|close|status`.
//!
//! Reuses `cmd_sync`'s `O_NOFOLLOW | O_NONBLOCK` bounded file/stdin readers so opaque frame
//! payloads never need to pass through command-line argv.

use std::io;
use std::path::Path;

use flx_daemon::{
    DaemonClient, MAX_STREAM_B64_LEN, MAX_STREAM_PAYLOAD_BYTES, encode_standard_base64,
};
use flx_i18n::ResponseEnvelope;
use serde_json::Value;

use crate::args_parse_stream::{StreamCommands, StreamPayloadSource};
use crate::cmd_sync::{local_invalid_arg, read_bounded, read_regular_file_bounded};

const MAX_STREAM_B64_FILE_BYTES: usize = MAX_STREAM_B64_LEN + 64;

pub(crate) async fn execute_stream_cmd(
    client: &DaemonClient,
    cmd: StreamCommands,
    locale: Option<&str>,
) -> ResponseEnvelope {
    match cmd {
        StreamCommands::Open {
            peer_id,
            circle_id,
            stream_id,
            owner_app,
            ttl_secs,
            expires_at_ms,
            require_online,
            transport_mode,
            fec_enabled,
            actor,
            actor_id,
        } => {
            let mut pairs: Vec<(&str, Value)> = vec![
                ("peer_id", Value::String(peer_id)),
                ("actor_kind", Value::String(actor)),
                ("actor_id", Value::String(actor_id)),
            ];
            push_opt_str(&mut pairs, "circle_id", circle_id);
            push_opt_str(&mut pairs, "stream_id", stream_id);
            push_opt_str(&mut pairs, "owner_app", owner_app);
            push_opt_str(&mut pairs, "transport_mode", transport_mode);
            if let Some(ttl) = ttl_secs {
                pairs.push(("ttl_secs", Value::from(ttl)));
            }
            if let Some(exp) = expires_at_ms {
                pairs.push(("expires_at_ms", Value::from(exp)));
            }
            if let Some(req_on) = require_online {
                pairs.push(("require_online", Value::Bool(req_on)));
            }
            if let Some(fec) = fec_enabled {
                pairs.push(("fec_enabled", Value::Bool(fec)));
            }
            client
                .call("stream.open", flx_core::json_obj(&mut pairs))
                .await
        }
        StreamCommands::Send {
            stream_id,
            lane,
            seq,
            payload_source,
            raw_bytes,
            circle_mac,
            sender_peer_id,
            max_age_ms,
            expires_at_ms,
            direction,
            actor,
            actor_id,
        } => {
            let payload_b64 = match load_payload_b64(&payload_source, raw_bytes) {
                Ok(v) => v,
                Err(msg) => return local_invalid_arg("stream.send", "payload_b64", &msg, locale),
            };
            let mut pairs: Vec<(&str, Value)> = vec![
                ("stream_id", Value::String(stream_id)),
                ("lane", Value::String(lane)),
                ("seq", Value::from(seq)),
                ("payload_b64", Value::String(payload_b64)),
                ("actor_kind", Value::String(actor)),
                ("actor_id", Value::String(actor_id)),
            ];
            push_opt_str(&mut pairs, "circle_mac", circle_mac);
            push_opt_str(&mut pairs, "sender_peer_id", sender_peer_id);
            if let Some(age) = max_age_ms {
                pairs.push(("max_age_ms", Value::from(age)));
            }
            if let Some(exp) = expires_at_ms {
                pairs.push(("expires_at_ms", Value::from(exp)));
            }
            push_opt_str(&mut pairs, "direction", direction);
            client
                .call("stream.send", flx_core::json_obj(&mut pairs))
                .await
        }
        StreamCommands::Recv {
            stream_id,
            lane,
            limit,
        } => {
            let mut pairs: Vec<(&str, Value)> = vec![("stream_id", Value::String(stream_id))];
            push_opt_str(&mut pairs, "lane", lane);
            if let Some(lim) = limit {
                pairs.push(("limit", Value::from(lim)));
            }
            client
                .call("stream.recv", flx_core::json_obj(&mut pairs))
                .await
        }
        StreamCommands::Close {
            stream_id,
            reason,
            actor,
            actor_id,
        } => {
            let mut pairs: Vec<(&str, Value)> = vec![
                ("stream_id", Value::String(stream_id)),
                ("actor_kind", Value::String(actor)),
                ("actor_id", Value::String(actor_id)),
            ];
            push_opt_str(&mut pairs, "reason", reason);
            client
                .call("stream.close", flx_core::json_obj(&mut pairs))
                .await
        }
        StreamCommands::Status {
            stream_id,
            circle_id,
            limit,
        } => {
            let mut pairs: Vec<(&str, Value)> = Vec::new();
            push_opt_str(&mut pairs, "stream_id", stream_id);
            push_opt_str(&mut pairs, "circle_id", circle_id);
            if let Some(lim) = limit {
                pairs.push(("limit", Value::from(lim)));
            }
            let params = if pairs.is_empty() {
                flx_core::json_empty_obj()
            } else {
                flx_core::json_obj(&mut pairs)
            };
            client.call("stream.status", params).await
        }
        StreamCommands::Feedback {
            stream_id,
            rtt_ms,
            jitter_ms,
            loss_rate_bps,
            acked_bytes,
            window_ms,
            probed_path,
            lan_available,
            p2p_available,
            actor,
            actor_id,
        } => {
            let mut pairs: Vec<(&str, Value)> = vec![
                ("stream_id", Value::String(stream_id)),
                ("rtt_ms", Value::from(rtt_ms)),
                ("loss_rate_bps", Value::from(loss_rate_bps)),
                ("actor_kind", Value::String(actor)),
                ("actor_id", Value::String(actor_id)),
            ];
            if let Some(jit) = jitter_ms {
                pairs.push(("jitter_ms", Value::from(jit)));
            }
            if let Some(acked) = acked_bytes {
                pairs.push(("acked_bytes", Value::from(acked)));
            }
            if let Some(win) = window_ms {
                pairs.push(("window_ms", Value::from(win)));
            }
            push_opt_str(&mut pairs, "probed_path", probed_path);
            if let Some(lan) = lan_available {
                pairs.push(("lan_available", Value::Bool(lan)));
            }
            if let Some(p2p) = p2p_available {
                pairs.push(("p2p_available", Value::Bool(p2p)));
            }
            client
                .call("stream.feedback", flx_core::json_obj(&mut pairs))
                .await
        }
        StreamCommands::Rpc { method, params } => client.call(method, params).await,
    }
}

fn push_opt_str(pairs: &mut Vec<(&'static str, Value)>, key: &'static str, val: Option<String>) {
    if let Some(v) = val {
        pairs.push((key, Value::String(v)));
    }
}

fn load_payload_b64(src: &StreamPayloadSource, raw_bytes: bool) -> Result<String, String> {
    let cap = if raw_bytes {
        MAX_STREAM_PAYLOAD_BYTES
    } else {
        MAX_STREAM_B64_FILE_BYTES
    };
    let bytes = match src {
        StreamPayloadSource::Inline(s) => return Ok(s.trim().to_string()),
        StreamPayloadSource::File(path) => read_regular_file_bounded(Path::new(path), cap)?,
        StreamPayloadSource::Stdin => read_bounded(io::stdin(), cap, "stdin")?,
    };
    if raw_bytes {
        if bytes.is_empty() || bytes.len() > MAX_STREAM_PAYLOAD_BYTES {
            return Err(format!(
                "raw payload must be 1..={MAX_STREAM_PAYLOAD_BYTES} bytes"
            ));
        }
        return Ok(encode_standard_base64(&bytes));
    }
    let text = String::from_utf8(bytes)
        .map_err(|_| "payload base64 input is not valid UTF-8".to_string())?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("payload_b64 input is empty".to_string());
    }
    Ok(trimmed.to_string())
}
