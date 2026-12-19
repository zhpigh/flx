//! Shared bounded file/stdin/inline base64 execution layer for `flxctl sync send`,
//! `flxctl stream send`, and `flxctl transfer chunk`.
//!
//! Reads payloads safely via `O_NOFOLLOW | O_NONBLOCK`, regular file check, and hard byte caps
//! so large opaque ciphertexts/chunks never enter argv.

use std::fs::{self, OpenOptions};
use std::io::{self, Read};
use std::path::Path;

use flx_core::cjson as json;
use flx_daemon::{DaemonClient, decode_chunk_b64, encode_standard_base64, sha256_hex};
use flx_i18n::{LocaleCatalog, MessageKey, ResponseCode, ResponseEnvelope};
use serde_json::Value;

use crate::args::{BlobRpcCmd, BlobSource};
use crate::offline::cli_build_env;

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd"))]
const SAFE_OPEN_FLAGS: i32 = 0x0100 | 0x0004; // O_NOFOLLOW | O_NONBLOCK
#[cfg(all(target_os = "linux", any(target_arch = "aarch64", target_arch = "arm")))]
const SAFE_OPEN_FLAGS: i32 = 0o100000 | 0o4000;
#[cfg(all(
    target_os = "linux",
    not(any(target_arch = "aarch64", target_arch = "arm"))
))]
const SAFE_OPEN_FLAGS: i32 = 0x20000 | 0x0800;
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

#[inline(never)]
pub(crate) async fn execute_blob_rpc(
    client: &DaemonClient,
    mut cmd: BlobRpcCmd,
    locale: Option<&str>,
) -> ResponseEnvelope {
    let (b64, sha_opt) = match load_blob_b64(&cmd) {
        Ok(v) => v,
        Err(msg) => {
            let catalog = LocaleCatalog::new();
            return cli_build_env(
                &catalog,
                locale.unwrap_or("system"),
                ResponseCode::InvalidArgument,
                (cmd.method, MessageKey::ErrInvalidArgument),
                json!({}),
                &[("field", cmd.field), ("detail", &msg)],
                Some(msg.clone()),
            );
        }
    };
    if let Some(map) = cmd.params.as_object_mut() {
        map.insert(cmd.field.to_string(), Value::String(b64));
        if let Some(sha) = sha_opt {
            map.entry("chunk_sha256".to_string())
                .or_insert_with(|| Value::String(sha));
        }
    }
    client.call(cmd.method, cmd.params).await
}

#[inline(never)]
fn load_blob_b64(cmd: &BlobRpcCmd) -> Result<(String, Option<String>), String> {
    let cap = if cmd.raw_bytes {
        cmd.max_raw_bytes
    } else {
        cmd.max_b64_bytes
    };
    let bytes = match &cmd.source {
        BlobSource::Inline(s) => {
            let trimmed = s.trim();
            let sha = if cmd.fill_chunk_sha256 {
                let decoded = decode_chunk_b64(trimmed).map_err(|e| e.to_string())?;
                Some(sha256_hex(&decoded))
            } else {
                None
            };
            return Ok((trimmed.to_string(), sha));
        }
        BlobSource::File(path) => read_regular_file_bounded(Path::new(path), cap)?,
        BlobSource::Stdin => read_bounded(io::stdin(), cap, "stdin")?,
    };
    if cmd.raw_bytes {
        if bytes.is_empty() || bytes.len() > cmd.max_raw_bytes {
            return Err(format!(
                "raw payload must be 1..={} bytes",
                cmd.max_raw_bytes
            ));
        }
        let sha = cmd.fill_chunk_sha256.then(|| sha256_hex(&bytes));
        return Ok((encode_standard_base64(&bytes), sha));
    }
    let text = String::from_utf8(bytes)
        .map_err(|_| "base64 input is not valid UTF-8 (use --raw for binary)".to_string())?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(format!("{} input is empty", cmd.field));
    }
    let sha = if cmd.fill_chunk_sha256 {
        let decoded = decode_chunk_b64(trimmed).map_err(|e| e.to_string())?;
        Some(sha256_hex(&decoded))
    } else {
        None
    };
    Ok((trimmed.to_string(), sha))
}

#[inline(never)]
fn read_regular_file_bounded(path: &Path, max_bytes: usize) -> Result<Vec<u8>, String> {
    let pre = fs::symlink_metadata(path).map_err(|e| format!("failed to stat input file: {e}"))?;
    if pre.file_type().is_symlink() {
        return Err("refusing symlink input file".to_string());
    }
    if !pre.file_type().is_file() {
        return Err("refusing non-regular input file".to_string());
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
        .map_err(|e| format!("failed to open input file: {e}"))?;
    let meta = file
        .metadata()
        .map_err(|e| format!("failed to inspect input file: {e}"))?;
    if !meta.file_type().is_file() {
        return Err("refusing non-regular input file".to_string());
    }
    if meta.len() > max_bytes as u64 {
        return Err(format!("input file exceeds {max_bytes} byte limit"));
    }
    read_bounded(file, max_bytes, "input file")
}

fn read_bounded<R: Read>(reader: R, max_bytes: usize, label: &str) -> Result<Vec<u8>, String> {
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
