//! Execution layer for `flxctl transfer offer|accept|chunk|status|list|cancel`.
//!
//! Reuses `cmd_sync`'s `O_NOFOLLOW | O_NONBLOCK` bounded file/stdin readers so chunk payloads
//! never need to pass through command-line argv.

use std::io;
use std::path::Path;

use flx_daemon::{
    DaemonClient, MAX_PIPE_CHUNK_B64_LEN, MAX_PIPE_CHUNK_BYTES, decode_chunk_b64,
    encode_standard_base64, sha256_hex,
};
use flx_i18n::ResponseEnvelope;
use serde_json::Value;

use crate::args_parse_transfer::{TransferCommands, TransferDataSource};
use crate::cmd_sync::{local_invalid_arg, read_bounded, read_regular_file_bounded};

const MAX_CHUNK_B64_FILE_BYTES: usize = MAX_PIPE_CHUNK_B64_LEN + 64;

pub(crate) async fn execute_transfer_cmd(
    client: &DaemonClient,
    cmd: TransferCommands,
    locale: Option<&str>,
) -> ResponseEnvelope {
    match cmd {
        TransferCommands::Offer {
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
            actor,
            actor_id,
        } => {
            let mut pairs: Vec<(&str, Value)> = vec![
                ("peer_id", Value::String(peer_id)),
                ("actor_kind", Value::String(actor)),
                ("actor_id", Value::String(actor_id)),
            ];
            push_opt_str(&mut pairs, "transfer_id", transfer_id);
            push_opt_str(&mut pairs, "circle_id", circle_id);
            push_opt_str(&mut pairs, "sender_peer_id", sender_peer_id);
            push_opt_str(&mut pairs, "source_path", source_path);
            push_opt_str(&mut pairs, "file_name", file_name);
            if let Some(tb) = total_bytes {
                pairs.push(("total_bytes", Value::from(tb)));
            }
            if let Some(cs) = chunk_size {
                pairs.push(("chunk_size", Value::from(cs)));
            }
            push_opt_str(&mut pairs, "file_sha256", file_sha256);
            if let Some(ttl) = ttl_secs {
                pairs.push(("ttl_secs", Value::from(ttl)));
            }
            if let Some(exp) = expires_at_ms {
                pairs.push(("expires_at_ms", Value::from(exp)));
            }
            push_opt_str(&mut pairs, "circle_mac", circle_mac);
            push_opt_str(&mut pairs, "qos_class", qos_class);
            client
                .call("transfer.offer", flx_core::json_obj(&mut pairs))
                .await
        }
        TransferCommands::Accept {
            transfer_id,
            dest_dir,
            overwrite,
            circle_mac,
            actor,
            actor_id,
        } => {
            let mut pairs: Vec<(&str, Value)> = vec![
                ("transfer_id", Value::String(transfer_id)),
                ("dest_dir", Value::String(dest_dir)),
                ("overwrite", Value::Bool(overwrite)),
                ("actor_kind", Value::String(actor)),
                ("actor_id", Value::String(actor_id)),
            ];
            push_opt_str(&mut pairs, "circle_mac", circle_mac);
            client
                .call("transfer.accept", flx_core::json_obj(&mut pairs))
                .await
        }
        TransferCommands::Chunk {
            transfer_id,
            chunk_index,
            offset,
            data_source,
            raw_bytes,
            chunk_sha256,
            circle_mac,
            sender_peer_id,
            expires_at_ms,
            actor,
            actor_id,
        } => {
            let (data_b64, computed_sha) = match load_chunk_b64(&data_source, raw_bytes) {
                Ok(v) => v,
                Err(msg) => return local_invalid_arg("transfer.chunk", "data_b64", &msg, locale),
            };
            let sha = chunk_sha256.unwrap_or(computed_sha);
            let mut pairs: Vec<(&str, Value)> = vec![
                ("transfer_id", Value::String(transfer_id)),
                ("chunk_index", Value::from(chunk_index)),
                ("offset", Value::from(offset)),
                ("data_b64", Value::String(data_b64)),
                ("chunk_sha256", Value::String(sha)),
                ("circle_mac", Value::String(circle_mac)),
                ("actor_kind", Value::String(actor)),
                ("actor_id", Value::String(actor_id)),
            ];
            push_opt_str(&mut pairs, "sender_peer_id", sender_peer_id);
            if let Some(exp) = expires_at_ms {
                pairs.push(("expires_at_ms", Value::from(exp)));
            }
            client
                .call("transfer.chunk", flx_core::json_obj(&mut pairs))
                .await
        }
        TransferCommands::Status { transfer_id } => {
            let params = match transfer_id {
                Some(tid) => flx_core::json_obj(&mut [("transfer_id", Value::String(tid))]),
                None => flx_core::json_empty_obj(),
            };
            client.call("transfer.status", params).await
        }
        TransferCommands::List {
            state,
            circle_id,
            limit,
        } => {
            let mut pairs: Vec<(&str, Value)> = Vec::new();
            push_opt_str(&mut pairs, "state", state);
            push_opt_str(&mut pairs, "circle_id", circle_id);
            if let Some(l) = limit {
                pairs.push(("limit", Value::from(l)));
            }
            let params = if pairs.is_empty() {
                flx_core::json_empty_obj()
            } else {
                flx_core::json_obj(&mut pairs)
            };
            client.call("transfer.list", params).await
        }
        TransferCommands::Cancel {
            transfer_id,
            reason,
            actor,
            actor_id,
        } => {
            let mut pairs: Vec<(&str, Value)> = vec![
                ("transfer_id", Value::String(transfer_id)),
                ("actor_kind", Value::String(actor)),
                ("actor_id", Value::String(actor_id)),
            ];
            push_opt_str(&mut pairs, "reason", reason);
            client
                .call("transfer.cancel", flx_core::json_obj(&mut pairs))
                .await
        }
    }
}

fn push_opt_str(pairs: &mut Vec<(&'static str, Value)>, key: &'static str, val: Option<String>) {
    if let Some(v) = val {
        pairs.push((key, Value::String(v)));
    }
}

fn load_chunk_b64(src: &TransferDataSource, raw_bytes: bool) -> Result<(String, String), String> {
    let cap = if raw_bytes {
        MAX_PIPE_CHUNK_BYTES as usize
    } else {
        MAX_CHUNK_B64_FILE_BYTES
    };
    let bytes = match src {
        TransferDataSource::Inline(s) => {
            let trimmed = s.trim();
            let decoded = decode_chunk_b64(trimmed).map_err(|e| e.to_string())?;
            return Ok((trimmed.to_string(), sha256_hex(&decoded)));
        }
        TransferDataSource::File(path) => read_regular_file_bounded(Path::new(path), cap)?,
        TransferDataSource::Stdin => read_bounded(io::stdin(), cap, "stdin")?,
    };
    if raw_bytes {
        if bytes.is_empty() || bytes.len() > MAX_PIPE_CHUNK_BYTES as usize {
            return Err(format!(
                "raw chunk must be 1..={MAX_PIPE_CHUNK_BYTES} bytes"
            ));
        }
        let sha = sha256_hex(&bytes);
        return Ok((encode_standard_base64(&bytes), sha));
    }
    let text = String::from_utf8(bytes)
        .map_err(|_| "chunk base64 input is not valid UTF-8".to_string())?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("data_b64 input is empty".to_string());
    }
    let decoded = decode_chunk_b64(trimmed).map_err(|e| e.to_string())?;
    Ok((trimmed.to_string(), sha256_hex(&decoded)))
}
