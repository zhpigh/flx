//! Execution layer for `flxctl stream send` (bounded file/stdin payload reader).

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
    let StreamCommands::Send {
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
    } = cmd;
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
    if let Some(v) = circle_mac {
        pairs.push(("circle_mac", Value::String(v)));
    }
    if let Some(v) = sender_peer_id {
        pairs.push(("sender_peer_id", Value::String(v)));
    }
    if let Some(age) = max_age_ms {
        pairs.push(("max_age_ms", Value::from(age)));
    }
    if let Some(exp) = expires_at_ms {
        pairs.push(("expires_at_ms", Value::from(exp)));
    }
    if let Some(v) = direction {
        pairs.push(("direction", Value::String(v)));
    }
    client
        .call("stream.send", flx_core::json_obj(&mut pairs))
        .await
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
    let text = String::from_utf8(bytes).map_err(|_| {
        "payload source is not valid UTF-8 base64 (use --raw for binary)".to_string()
    })?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("payload_b64 source is empty".to_string());
    }
    Ok(trimmed.to_string())
}
