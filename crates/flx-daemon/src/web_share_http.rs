//! Minimal pure-Rust HTTP/1.1 connection handler for on-demand one-time PIN Web Share.

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use flx_mesh::{
    TransferError, encode_hex, ensure_confined_parent_dirs, open_regular_file_nofollow,
    resolve_confined_path, validate_safe_rel_path,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::web_share::{WebShareMode, WebShareState};
use crate::web_share_ui::WEB_SHARE_HTML;

pub const MAX_WEB_SHARE_HEADER_BYTES: usize = 8 * 1024;
pub const MAX_WEB_SHARE_UPLOAD_BYTES: u64 = 256 * 1024 * 1024;
const STREAM_BUF_BYTES: usize = 64 * 1024;
const REQ_READ_TIMEOUT: Duration = Duration::from_secs(10);

pub(crate) async fn handle_http_conn(
    mut stream: TcpStream,
    state: Arc<WebShareState>,
) -> Result<(), TransferError> {
    state.touch();
    let mut raw = Vec::with_capacity(1024);
    let mut byte = [0u8; 1];
    let header_end = tokio::time::timeout(REQ_READ_TIMEOUT, async {
        while raw.len() < MAX_WEB_SHARE_HEADER_BYTES {
            let n = stream.read(&mut byte).await?;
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

    let mut headers = HashMap::<String, String>::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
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

async fn handle_download(
    stream: &mut TcpStream,
    state: &Arc<WebShareState>,
    headers: &HashMap<String, String>,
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
    let pin = headers.get("x-flx-pin").map(String::as_str).unwrap_or("");
    if let Err(rem) = state.verify_pin_ct(pin) {
        let status = if rem == 0 {
            "423 Locked"
        } else {
            "403 Forbidden"
        };
        let body =
            format!("{{\"ok\":false,\"code\":\"INVALID_PIN\",\"attempts_remaining\":{rem}}}");
        write_http_resp(stream, status, "application/json", body.as_bytes()).await?;
        return Ok(());
    }
    if state.completed.swap(true, Ordering::AcqRel) {
        write_http_resp(stream, "410 Gone", "text/plain", b"already consumed").await?;
        return Ok(());
    }
    let Some(ref rel) = state.download_rel_path else {
        write_http_resp(stream, "404 Not Found", "text/plain", b"missing file").await?;
        return Ok(());
    };
    let abs = resolve_confined_path(&state.sandbox_root, rel)?;
    let mut file = open_regular_file_nofollow(&abs)?;
    let size = file.metadata()?.len();
    let safe_name = abs
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file.bin");
    let hdr = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {size}\r\nContent-Disposition: attachment; filename=\"{safe_name}\"\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(hdr.as_bytes()).await?;
    let mut buf = [0u8; STREAM_BUF_BYTES];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        state.touch();
        stream.write_all(&buf[..n]).await?;
    }
    stream.flush().await?;
    let _ = stream.shutdown().await;
    state.trigger_destroy("transfer_completed");
    Ok(())
}

async fn handle_upload(
    stream: &mut TcpStream,
    state: &Arc<WebShareState>,
    headers: &HashMap<String, String>,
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
    let pin = headers.get("x-flx-pin").map(String::as_str).unwrap_or("");
    if let Err(rem) = state.verify_pin_ct(pin) {
        let status = if rem == 0 {
            "423 Locked"
        } else {
            "403 Forbidden"
        };
        let body =
            format!("{{\"ok\":false,\"code\":\"INVALID_PIN\",\"attempts_remaining\":{rem}}}");
        write_http_resp(stream, status, "application/json", body.as_bytes()).await?;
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
    if state.completed.swap(true, Ordering::AcqRel) {
        write_http_resp(stream, "410 Gone", "text/plain", b"already consumed").await?;
        return Ok(());
    }
    let final_path = resolve_confined_path(&state.sandbox_root, &rel)?;
    ensure_confined_parent_dirs(&state.sandbox_root, &final_path)?;
    let parent = final_path.parent().unwrap_or(&state.sandbox_root);
    let part_path = parent.join(format!(".mgo_flx_ws_{}.flxpart", state.session_id));
    let mut out = create_upload_part(&part_path)?;
    let mut hasher = blake3::Hasher::new();
    let mut left = content_len;
    let mut buf = [0u8; STREAM_BUF_BYTES];
    while left > 0 {
        let want = (left as usize).min(buf.len());
        let n = tokio::time::timeout(REQ_READ_TIMEOUT, stream.read(&mut buf[..want]))
            .await
            .map_err(|_| TransferError::Protocol("upload body timeout".into()))??;
        if n == 0 {
            drop(out);
            let _ = fs::remove_file(&part_path);
            return Err(TransferError::IntegrityMismatch("truncated upload".into()));
        }
        state.touch();
        hasher.update(&buf[..n]);
        out.write_all(&buf[..n])?;
        left -= n as u64;
    }
    out.sync_all()?;
    drop(out);
    if let Ok(meta) = fs::symlink_metadata(&final_path)
        && meta.file_type().is_symlink()
    {
        let _ = fs::remove_file(&part_path);
        write_http_resp(stream, "403 Forbidden", "text/plain", b"symlink refused").await?;
        return Ok(());
    }
    fs::rename(&part_path, &final_path)?;
    let digest = encode_hex(hasher.finalize().as_bytes());
    let body = format!(
        "{{\"ok\":true,\"rel_path\":\"{rel}\",\"size_bytes\":{content_len},\"blake3\":\"{digest}\"}}"
    );
    write_http_resp(stream, "200 OK", "application/json", body.as_bytes()).await?;
    let _ = stream.shutdown().await;
    state.trigger_destroy("transfer_completed");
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
    stream.write_all(hdr.as_bytes()).await?;
    stream.write_all(body).await?;
    stream.flush().await?;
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
        opts.custom_flags(0x10000);
        #[cfg(all(
            target_os = "linux",
            not(any(target_arch = "aarch64", target_arch = "arm"))
        ))]
        opts.custom_flags(0x20000);
    }
    Ok(opts.open(path)?)
}
