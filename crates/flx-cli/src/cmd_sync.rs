//! Execution layer for `flxctl sync send|recv|ack|status`.
//!
//! Reads ciphertext safely from `--ciphertext-file` (`O_NOFOLLOW | O_NONBLOCK`, regular file,
//! hard byte cap) or `stdin` (hard byte cap) so large opaque ciphertexts never enter argv.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{self, Read};
use std::path::Path;

use flx_core::cjson as json;
use flx_daemon::{DaemonClient, MAX_SYNC_B64_LEN, MAX_SYNC_PAYLOAD_BYTES, encode_standard_base64};
use flx_i18n::{EnvelopeInput, LocaleCatalog, MessageKey, ResponseCode, ResponseEnvelope, params};
use serde_json::Value;

use crate::args::{SyncCiphertextSource, SyncCommands};

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd"))]
const SAFE_OPEN_FLAGS: i32 = 0x0100 | 0x0004; // O_NOFOLLOW | O_NONBLOCK
#[cfg(all(target_os = "linux", any(target_arch = "aarch64", target_arch = "arm")))]
const SAFE_OPEN_FLAGS: i32 = 0o100000 | 0o4000; // O_NOFOLLOW (0x8000) | O_NONBLOCK (0x0800)
#[cfg(all(
    target_os = "linux",
    not(any(target_arch = "aarch64", target_arch = "arm"))
))]
const SAFE_OPEN_FLAGS: i32 = 0x20000 | 0x0800; // O_NOFOLLOW | O_NONBLOCK
#[cfg(all(
    unix,
    not(any(
        target_os = "macos",
        target_os = "ios",
        target_os = "freebsd",
        target_os = "linux"
    ))
))]
const SAFE_OPEN_FLAGS: i32 = 0;

const MAX_B64_FILE_READ_BYTES: usize = MAX_SYNC_B64_LEN + 64;

pub(crate) async fn execute_sync_cmd(
    client: &DaemonClient,
    cmd: SyncCommands,
    locale: Option<&str>,
) -> ResponseEnvelope {
    match cmd {
        SyncCommands::Send {
            topic,
            circle_id,
            target_peer_id,
            msg_id,
            ciphertext_source,
            raw_bytes,
            ttl_sec,
            require_online,
            actor,
            actor_id,
        } => {
            let ciphertext_b64 = match load_ciphertext_b64(&ciphertext_source, raw_bytes) {
                Ok(v) => v,
                Err(msg) => return local_invalid_arg("sync.send", "ciphertext_b64", &msg, locale),
            };
            let mut pairs: Vec<(&str, Value)> = vec![
                ("topic", Value::String(topic)),
                ("msg_id", Value::String(msg_id)),
                ("ciphertext_b64", Value::String(ciphertext_b64)),
                ("actor_kind", Value::String(actor)),
                ("actor_id", Value::String(actor_id)),
            ];
            if let Some(cid) = circle_id {
                pairs.push(("circle_id", Value::String(cid)));
            }
            if let Some(peer) = target_peer_id {
                pairs.push(("target_peer_id", Value::String(peer)));
            }
            if let Some(ttl) = ttl_sec {
                pairs.push(("ttl_sec", Value::from(ttl)));
            }
            if require_online {
                pairs.push(("require_online", Value::Bool(true)));
            }
            client
                .call("sync.send", flx_core::json_obj(&mut pairs))
                .await
        }
        SyncCommands::Recv {
            topic,
            circle_id,
            cursor,
            limit,
            peer_id,
        } => {
            let mut pairs: Vec<(&str, Value)> = vec![("topic", Value::String(topic))];
            if let Some(cid) = circle_id {
                pairs.push(("circle_id", Value::String(cid)));
            }
            if let Some(c) = cursor {
                pairs.push(("cursor", Value::from(c)));
            }
            if let Some(l) = limit {
                pairs.push(("limit", Value::from(l)));
            }
            if let Some(p) = peer_id {
                pairs.push(("peer_id", Value::String(p)));
            }
            client
                .call("sync.recv", flx_core::json_obj(&mut pairs))
                .await
        }
        SyncCommands::Ack {
            topic,
            circle_id,
            up_to_seq,
            msg_ids,
            actor,
            actor_id,
        } => {
            let mut pairs: Vec<(&str, Value)> = vec![
                ("topic", Value::String(topic)),
                ("actor_kind", Value::String(actor)),
                ("actor_id", Value::String(actor_id)),
            ];
            if let Some(cid) = circle_id {
                pairs.push(("circle_id", Value::String(cid)));
            }
            if let Some(seq) = up_to_seq {
                pairs.push(("up_to_seq", Value::from(seq)));
            }
            if !msg_ids.is_empty() {
                pairs.push((
                    "msg_ids",
                    Value::Array(msg_ids.into_iter().map(Value::String).collect()),
                ));
            }
            client
                .call("sync.ack", flx_core::json_obj(&mut pairs))
                .await
        }
        SyncCommands::Status { topic, circle_id } => {
            let mut pairs: Vec<(&str, Value)> = Vec::new();
            if let Some(t) = topic {
                pairs.push(("topic", Value::String(t)));
            }
            if let Some(cid) = circle_id {
                pairs.push(("circle_id", Value::String(cid)));
            }
            let params = if pairs.is_empty() {
                flx_core::json_empty_obj()
            } else {
                flx_core::json_obj(&mut pairs)
            };
            client.call("sync.status", params).await
        }
    }
}

fn load_ciphertext_b64(src: &SyncCiphertextSource, raw_bytes: bool) -> Result<String, String> {
    let cap = if raw_bytes {
        MAX_SYNC_PAYLOAD_BYTES
    } else {
        MAX_B64_FILE_READ_BYTES
    };
    let bytes = match src {
        SyncCiphertextSource::Inline(s) => return Ok(s.trim().to_string()),
        SyncCiphertextSource::File(path) => read_regular_file_bounded(Path::new(path), cap)?,
        SyncCiphertextSource::Stdin => read_bounded(io::stdin(), cap, "stdin")?,
    };
    if raw_bytes {
        if bytes.is_empty() || bytes.len() > MAX_SYNC_PAYLOAD_BYTES {
            return Err(format!(
                "raw ciphertext must be 1..={MAX_SYNC_PAYLOAD_BYTES} bytes"
            ));
        }
        return Ok(encode_standard_base64(&bytes));
    }
    let text = String::from_utf8(bytes)
        .map_err(|_| "ciphertext base64 input is not valid UTF-8".to_string())?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("ciphertext_b64 input is empty".to_string());
    }
    Ok(trimmed.to_string())
}

pub(crate) fn read_regular_file_bounded(path: &Path, max_bytes: usize) -> Result<Vec<u8>, String> {
    let pre =
        fs::symlink_metadata(path).map_err(|e| format!("failed to stat ciphertext file: {e}"))?;
    if pre.file_type().is_symlink() {
        return Err("refusing symlink ciphertext file".to_string());
    }
    if !pre.file_type().is_file() {
        return Err("refusing non-regular ciphertext file".to_string());
    }
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        if SAFE_OPEN_FLAGS != 0 {
            opts.custom_flags(SAFE_OPEN_FLAGS);
        }
    }
    let file = opts
        .open(path)
        .map_err(|e| format!("failed to open ciphertext file: {e}"))?;
    let meta = file
        .metadata()
        .map_err(|e| format!("failed to inspect ciphertext file: {e}"))?;
    if !meta.file_type().is_file() {
        return Err("refusing non-regular ciphertext file".to_string());
    }
    if meta.len() > max_bytes as u64 {
        return Err(format!("ciphertext file exceeds {max_bytes} byte limit"));
    }
    read_bounded(file, max_bytes, "ciphertext file")
}

pub(crate) fn read_bounded<R: Read>(
    reader: R,
    max_bytes: usize,
    label: &str,
) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    reader
        .take((max_bytes + 1) as u64)
        .read_to_end(&mut buf)
        .map_err(|e| format!("failed to read {label}: {e}"))?;
    if buf.len() > max_bytes {
        return Err(format!("{label} exceeds {max_bytes} byte limit"));
    }
    Ok(buf)
}

pub(crate) fn local_invalid_arg(
    step: &str,
    field: &str,
    detail: &str,
    locale: Option<&str>,
) -> ResponseEnvelope {
    let catalog = LocaleCatalog::new();
    ResponseEnvelope::build(
        &catalog,
        locale.unwrap_or("system"),
        EnvelopeInput {
            ok: false,
            code: ResponseCode::InvalidArgument,
            step_id: Some(step.to_string()),
            retryable: false,
            facts: json!({}),
            message_key: MessageKey::ErrInvalidArgument,
            params: params(&[("field", field), ("detail", detail)]),
            next_action_key: None,
            next_action_params: BTreeMap::new(),
            diagnostic: Some(detail.to_string()),
        },
    )
}
