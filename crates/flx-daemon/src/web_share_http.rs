//! Minimal pure-Rust HTTP/1.1 connection handler for on-demand one-time PIN Web Share (P1-3).
//!
//! Enforces:
//! - Zero unauthenticated `touch()` (unauthenticated traffic NEVER extends the idle deadline).
//! - Atomic single-use PIN consumption via `verify_and_consume_pin`.
//! - Safe `serde_json::to_vec` responses & sanitized `Content-Disposition` filenames (zero injection).
//! - Write timeouts on download, RAII `.flxpart` cleanup on all upload errors, hard transfer deadline,
//!   and unconditional `trigger_destroy` once the single-use token is consumed.

use flx_core::VecMap;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use flx_core::cjson as json;
use flx_mesh::{
    TransferError, encode_hex, ensure_confined_parent_dirs, open_regular_file_nofollow,
    resolve_confined_path, validate_safe_rel_path,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::watch;

use crate::web_share::{PinCheckOutcome, WebShareMode, WebShareState};
use crate::web_share_ui::{WEB_SHARE_HTML, sanitize_content_disposition_filename};

pub const MAX_WEB_SHARE_HEADER_BYTES: usize = 8 * 1024;
pub const MAX_WEB_SHARE_UPLOAD_BYTES: u64 = 256 * 1024 * 1024;
const STREAM_BUF_BYTES: usize = 64 * 1024;
const PROGRESS_TOUCH_BYTES: usize = 16 * 1024;
const REQ_IO_TIMEOUT: Duration = Duration::from_secs(10);
static UPLOAD_PART_SEQ: AtomicU64 = AtomicU64::new(1);

struct PartFileGuard(Option<PathBuf>);
impl Drop for PartFileGuard {
    fn drop(&mut self) {
        if let Some(ref p) = self.0 {
            let _ = fs::remove_file(p);
        }
    }
}

struct ConsumeDestroyGuard<'a> {
    state: &'a WebShareState,
    reason: &'static str,
}
impl Drop for ConsumeDestroyGuard<'_> {
    fn drop(&mut self) {
        self.state.trigger_destroy(self.reason);
    }
}

pub(crate) async fn handle_http_conn(
    mut stream: TcpStream,
    state: Arc<WebShareState>,
    mut shutdown_rx: watch::Receiver<bool>,
) -> Result<(), TransferError> {
    if *shutdown_rx.borrow() {
        return Ok(());
    }
    // P1-3: NEVER call state.touch() here — unauthenticated connections must not extend idle TTL.
    let mut raw = Vec::with_capacity(1024);
    let mut byte = [0u8; 1];
    let header_end = tokio::time::timeout(REQ_IO_TIMEOUT, async {
        while raw.len() < MAX_WEB_SHARE_HEADER_BYTES {
            let n = tokio::select! {
                _ = shutdown_rx.changed() => return Ok::<Option<usize>, std::io::Error>(None),
                r = stream.read(&mut byte) => r?,
            };
            if n == 0 {
                return Ok::<Option<usize>, std::io::Error>(None);
            }
            raw.push(byte[0]);
            if raw.ends_with(b"\r\n\r\n") {
                return Ok(Some(raw.len()));
            }
        }
        Ok(None)
    })
    .await
    .map_err(|_| TransferError::Protocol("http header timeout".into()))??;

    if *shutdown_rx.borrow() {
        return Ok(());
    }
    let Some(end_idx) = header_end else {
        write_http_resp(&mut stream, "400 Bad Request", "text/plain", b"bad request").await?;
        return Ok(());
    };
    let head = std::str::from_utf8(&raw[..end_idx])
        .map_err(|_| TransferError::Protocol("non-utf8 http header".into()))?;
    let mut lines = head.split("\r\n");
    let req_line = lines.next().unwrap_or("");
    let mut parts = req_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("/").split('?').next().unwrap_or("/");

    let mut headers = VecMap::<String, String>::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            let dup = headers.insert(key.clone(), v.trim().to_string()).is_some();
            if dup
                && matches!(
                    key.as_str(),
                    "content-length" | "x-flx-pin" | "x-flx-filename"
                )
            {
                write_http_resp(
                    &mut stream,
                    "400 Bad Request",
                    "text/plain",
                    b"duplicate header",
                )
                .await?;
                return Ok(());
            }
        }
    }

    match (method, path) {
        ("GET", "/") => {
            write_http_resp(
                &mut stream,
                "200 OK",
                "text/html; charset=utf-8",
                WEB_SHARE_HTML.as_bytes(),
            )
            .await?;
        }
        ("GET", "/download") => handle_download(&mut stream, &state, &headers).await?,
        ("POST", "/upload") => handle_upload(&mut stream, &state, &headers).await?,
        _ => {
            write_http_resp(&mut stream, "404 Not Found", "text/plain", b"not found").await?;
        }
    }
    Ok(())
}

async fn authorize_pin_or_respond(
    stream: &mut TcpStream,
    state: &WebShareState,
    headers: &VecMap<String, String>,
) -> Result<bool, TransferError> {
    let pin = headers.get("x-flx-pin").map(String::as_str).unwrap_or("");
    match state.verify_and_consume_pin(pin) {
        PinCheckOutcome::Authorized => Ok(true),
        PinCheckOutcome::AlreadyConsumed => {
            write_http_resp(stream, "410 Gone", "text/plain", b"already consumed").await?;
            Ok(false)
        }
        PinCheckOutcome::Invalid { attempts_remaining } => {
            let status = if attempts_remaining == 0 {
                "423 Locked"
            } else {
                "403 Forbidden"
            };
            let body = flx_core::to_compact_json_vec(&json!({
                "ok": false,
                "code": "INVALID_PIN",
                "attempts_remaining": attempts_remaining,
            }))
            .unwrap_or_default();
            write_http_resp(stream, status, "application/json", &body).await?;
            Ok(false)
        }
    }
}

async fn handle_download(
    stream: &mut TcpStream,
    state: &Arc<WebShareState>,
    headers: &VecMap<String, String>,
) -> Result<(), TransferError> {
    if state.mode != WebShareMode::Download {
        write_http_resp(
            stream,
            "405 Method Not Allowed",
            "text/plain",
            b"upload mode",
        )
        .await?;
        return Ok(());
    }
    if !authorize_pin_or_respond(stream, state, headers).await? {
        return Ok(());
    }

    let mut destroy_guard = ConsumeDestroyGuard {
        state,
        reason: "transfer_aborted",
    };
    let Some(ref rel) = state.download_rel_path else {
        write_http_resp(stream, "404 Not Found", "text/plain", b"missing file").await?;
        return Ok(());
    };
    let abs = resolve_confined_path(&state.sandbox_root, rel)?;
    let mut file = open_regular_file_nofollow(&abs)?;
    let size = file.metadata()?.len();
    let safe_name = sanitize_content_disposition_filename(
        abs.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file.bin"),
    );
    let hdr = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {size}\r\nContent-Disposition: attachment; filename=\"{safe_name}\"\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n"
    );
    tokio::time::timeout(REQ_IO_TIMEOUT, stream.write_all(hdr.as_bytes()))
        .await
        .map_err(|_| TransferError::Protocol("download header write timeout".into()))??;

    let deadline = Instant::now() + state.max_lifetime;
    let mut buf = [0u8; STREAM_BUF_BYTES];
    let mut since_touch = 0usize;
    loop {
        if Instant::now() >= deadline {
            return Err(TransferError::Protocol(
                "download transfer deadline exceeded".into(),
            ));
        }
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        tokio::time::timeout(REQ_IO_TIMEOUT, stream.write_all(&buf[..n]))
            .await
            .map_err(|_| TransferError::Protocol("download body write timeout".into()))??;
        since_touch += n;
        if since_touch >= PROGRESS_TOUCH_BYTES {
            state.touch_authenticated();
            since_touch = 0;
        }
    }
    tokio::time::timeout(REQ_IO_TIMEOUT, stream.flush())
        .await
        .map_err(|_| TransferError::Protocol("download flush timeout".into()))??;
    let _ = stream.shutdown().await;
    destroy_guard.reason = "transfer_completed";
    Ok(())
}

async fn handle_upload(
    stream: &mut TcpStream,
    state: &Arc<WebShareState>,
    headers: &VecMap<String, String>,
) -> Result<(), TransferError> {
    if state.mode != WebShareMode::Upload {
        write_http_resp(
            stream,
            "405 Method Not Allowed",
            "text/plain",
            b"download mode",
        )
        .await?;
        return Ok(());
    }
    let raw_name = headers
        .get("x-flx-filename")
        .map(String::as_str)
        .unwrap_or("");
    let Ok(rel) = validate_safe_rel_path(raw_name) else {
        write_http_resp(stream, "400 Bad Request", "text/plain", b"unsafe filename").await?;
        return Ok(());
    };
    let content_len: u64 = match headers.get("content-length").and_then(|s| s.parse().ok()) {
        Some(n) if n <= MAX_WEB_SHARE_UPLOAD_BYTES => n,
        _ => {
            write_http_resp(
                stream,
                "413 Payload Too Large",
                "text/plain",
                b"invalid length",
            )
            .await?;
            return Ok(());
        }
    };

    if !authorize_pin_or_respond(stream, state, headers).await? {
        return Ok(());
    }

    let mut destroy_guard = ConsumeDestroyGuard {
        state,
        reason: "transfer_aborted",
    };
    let final_path = resolve_confined_path(&state.sandbox_root, &rel)?;
    ensure_confined_parent_dirs(&state.sandbox_root, &final_path)?;
    let parent = final_path.parent().unwrap_or(&state.sandbox_root);
    let seq = UPLOAD_PART_SEQ.fetch_add(1, Ordering::Relaxed);
    let part_path = parent.join(format!(
        ".mgo_flx_ws_{}.tmp.{}.{seq}",
        state.session_id,
        std::process::id()
    ));
    let mut out = create_upload_part(&part_path)?;
    let mut part_guard = PartFileGuard(Some(part_path.clone()));

    let deadline = Instant::now() + state.max_lifetime;
    let mut hasher = blake3::Hasher::new();
    let mut left = content_len;
    let mut since_touch = 0usize;
    let mut buf = [0u8; STREAM_BUF_BYTES];
    while left > 0 {
        if Instant::now() >= deadline {
            return Err(TransferError::Protocol(
                "upload transfer deadline exceeded".into(),
            ));
        }
        let want = (left as usize).min(buf.len());
        let n = tokio::time::timeout(REQ_IO_TIMEOUT, stream.read(&mut buf[..want]))
            .await
            .map_err(|_| TransferError::Protocol("upload body timeout".into()))??;
        if n == 0 {
            return Err(TransferError::IntegrityMismatch("truncated upload".into()));
        }
        hasher.update(&buf[..n]);
        out.write_all(&buf[..n])?;
        left -= n as u64;
        since_touch += n;
        if since_touch >= PROGRESS_TOUCH_BYTES {
            state.touch_authenticated();
            since_touch = 0;
        }
    }
    out.sync_all()?;
    drop(out);
    if let Ok(meta) = fs::symlink_metadata(&final_path)
        && meta.file_type().is_symlink()
    {
        write_http_resp(stream, "403 Forbidden", "text/plain", b"symlink refused").await?;
        return Ok(());
    }
    fs::rename(&part_path, &final_path)?;
    part_guard.0 = None;

    let digest = encode_hex(hasher.finalize().as_bytes());
    let body = flx_core::to_compact_json_vec(&json!({
        "ok": true,
        "rel_path": rel,
        "size_bytes": content_len,
        "blake3": digest,
    }))
    .unwrap_or_default();
    write_http_resp(stream, "200 OK", "application/json", &body).await?;
    destroy_guard.reason = "transfer_completed";
    Ok(())
}

async fn write_http_resp(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
) -> std::io::Result<()> {
    let hdr = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nContent-Security-Policy: default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; connect-src 'self'\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = tokio::time::timeout(REQ_IO_TIMEOUT, async {
        stream.write_all(hdr.as_bytes()).await?;
        stream.write_all(body).await?;
        stream.flush().await
    })
    .await;
    let _ = stream.shutdown().await;
    let mut sink = [0u8; 1024];
    let _ = tokio::time::timeout(Duration::from_millis(20), async {
        while let Ok(n) = stream.read(&mut sink).await {
            if n == 0 {
                break;
            }
        }
    })
    .await;
    Ok(())
}

fn create_upload_part(path: &Path) -> Result<File, TransferError> {
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
        #[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd"))]
        opts.custom_flags(0x0100);
        #[cfg(all(target_os = "linux", any(target_arch = "aarch64", target_arch = "arm")))]
        opts.custom_flags(0o100000);
        #[cfg(all(
            target_os = "linux",
            not(any(target_arch = "aarch64", target_arch = "arm"))
        ))]
        opts.custom_flags(0x20000);
    }
    Ok(opts.open(path)?)
}
