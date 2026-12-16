//! Hardened UDS listener binding (parent dir audit + atomic bind/chmod/lstat/rename)
//! and bounded connection framing / Slowloris & concurrency defense (RSI #30).

use std::fs;
use std::io::{Error, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixListener;
use tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf};
use tokio::sync::watch;

/// Default per-frame read timeout on a local UDS control-plane connection.
pub const DEFAULT_UDS_READ_TIMEOUT: Duration = Duration::from_secs(15);
/// Default per-response write timeout on a local UDS control-plane connection.
pub const DEFAULT_UDS_WRITE_TIMEOUT: Duration = Duration::from_secs(10);
/// Hard maximum single JSON-RPC request frame size in bytes (prevents OOM from newline-less flood).
pub const DEFAULT_MAX_UDS_FRAME_BYTES: usize = 2 * 1024 * 1024;
/// Default maximum concurrent UDS connections accepted simultaneously.
pub const DEFAULT_MAX_UDS_CONNECTIONS: usize = 64;

static UDS_TMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// Runtime resource & anti-Slowloris limits enforced by the UDS control-plane listener.
#[derive(Debug, Clone, Copy)]
pub struct UdsServerLimits {
    pub read_timeout: Duration,
    pub write_timeout: Duration,
    pub max_frame_bytes: usize,
    pub max_connections: usize,
}

impl Default for UdsServerLimits {
    fn default() -> Self {
        Self {
            read_timeout: DEFAULT_UDS_READ_TIMEOUT,
            write_timeout: DEFAULT_UDS_WRITE_TIMEOUT,
            max_frame_bytes: DEFAULT_MAX_UDS_FRAME_BYTES,
            max_connections: DEFAULT_MAX_UDS_CONNECTIONS,
        }
    }
}

/// Outcome of reading a single newline-delimited JSON-RPC frame with hard timeout & size cap.
pub(crate) enum FrameReadOutcome {
    Line(Vec<u8>),
    Eof,
    Oversized,
    TimedOut,
    Shutdown,
}

/// Verify UDS parent directory safety (non-symlink, no group/world-write, no setuid/setgid/sticky),
/// then bind at sibling temp path `.flx.sock.tmp.<pid>.<seq>`, chmod `0600`, `lstat`-verify,
/// and atomically `rename` to `socket_path` (eliminates `bind -> chmod` race window).
pub(crate) fn bind_uds_listener_hardened(socket_path: &Path) -> std::io::Result<UnixListener> {
    let parent = socket_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    verify_or_create_uds_parent(parent)?;

    if let Ok(existing) = fs::symlink_metadata(socket_path) {
        if existing.file_type().is_symlink() {
            return Err(Error::new(
                ErrorKind::PermissionDenied,
                format!(
                    "refusing to bind UDS over symlink: {}",
                    socket_path.display()
                ),
            ));
        }
        if existing.file_type().is_dir() {
            return Err(Error::new(
                ErrorKind::PermissionDenied,
                format!(
                    "refusing to bind UDS over directory: {}",
                    socket_path.display()
                ),
            ));
        }
    }

    let seq = UDS_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let long_tmp: PathBuf = parent.join(format!(".flx.sock.tmp.{}.{seq}", std::process::id()));
    // macOS sockaddr_un.sun_path is 104 bytes (103 + NUL); fall back to a compact sibling
    // temp name in the same parent dir when parent is deep so atomic rename still works.
    let tmp_path = if long_tmp.as_os_str().len() <= 100 {
        long_tmp
    } else {
        parent.join(format!(".f{seq:x}"))
    };
    if let Ok(stale) = fs::symlink_metadata(&tmp_path) {
        if stale.file_type().is_symlink() || stale.file_type().is_dir() {
            return Err(Error::new(
                ErrorKind::PermissionDenied,
                format!("refusing unsafe temporary UDS path: {}", tmp_path.display()),
            ));
        }
        let _ = fs::remove_file(&tmp_path);
    }

    let listener = UnixListener::bind(&tmp_path)?;
    if let Err(err) = harden_and_publish_socket(&tmp_path, socket_path) {
        drop(listener);
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }
    Ok(listener)
}

pub(crate) fn verify_or_create_uds_parent(parent: &Path) -> std::io::Result<()> {
    match fs::symlink_metadata(parent) {
        Ok(_) => {}
        Err(e) if e.kind() == ErrorKind::NotFound => {
            fs::create_dir_all(parent)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(parent, fs::Permissions::from_mode(0o700))?;
            }
        }
        Err(e) => return Err(e),
    }

    let meta = fs::symlink_metadata(parent)?;
    if meta.file_type().is_symlink() {
        return Err(Error::new(
            ErrorKind::PermissionDenied,
            format!(
                "UDS parent directory must not be a symlink: {}",
                parent.display()
            ),
        ));
    }
    if !meta.file_type().is_dir() {
        return Err(Error::new(
            ErrorKind::PermissionDenied,
            format!("UDS parent path is not a directory: {}", parent.display()),
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = meta.permissions().mode() & 0o7777;
        if mode & 0o022 != 0 {
            return Err(Error::new(
                ErrorKind::PermissionDenied,
                format!(
                    "UDS parent directory {} is group/world-writable (mode {:04o})",
                    parent.display(),
                    mode
                ),
            ));
        }
        if mode & 0o7000 != 0 {
            return Err(Error::new(
                ErrorKind::PermissionDenied,
                format!(
                    "UDS parent directory {} has forbidden special mode bits (mode {:04o})",
                    parent.display(),
                    mode
                ),
            ));
        }
    }
    Ok(())
}

fn harden_and_publish_socket(tmp_path: &Path, socket_path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{FileTypeExt, PermissionsExt};
        fs::set_permissions(tmp_path, fs::Permissions::from_mode(0o600))?;
        let meta = fs::symlink_metadata(tmp_path)?;
        if meta.file_type().is_symlink() {
            return Err(Error::new(
                ErrorKind::PermissionDenied,
                "temporary UDS path was replaced by a symlink",
            ));
        }
        if !meta.file_type().is_socket() {
            return Err(Error::new(
                ErrorKind::PermissionDenied,
                "temporary UDS path is not a Unix socket",
            ));
        }
        let mode = meta.permissions().mode() & 0o7777;
        if mode != 0o600 {
            return Err(Error::new(
                ErrorKind::PermissionDenied,
                format!("temporary UDS socket mode is {:04o}; expected 0600", mode),
            ));
        }
    }
    fs::rename(tmp_path, socket_path)?;
    Ok(())
}

/// Returns `true` for transient `accept()` errors (such as EMFILE/ENFILE/ECONNABORTED/EINTR)
/// that should trigger exponential backoff instead of terminating the daemon accept loop.
pub(crate) fn is_transient_accept_error(err: &Error) -> bool {
    if matches!(
        err.kind(),
        ErrorKind::Interrupted
            | ErrorKind::WouldBlock
            | ErrorKind::ConnectionAborted
            | ErrorKind::ConnectionReset
            | ErrorKind::TimedOut
    ) {
        return true;
    }
    // Unix EMFILE (24), ENFILE (23), ENOBUFS (55 macOS / 105 Linux), ENOMEM (12)
    matches!(err.raw_os_error(), Some(12 | 23 | 24 | 55 | 105))
}

/// Read one `\n`-delimited frame enforcing both total-frame read timeout (anti-Slowloris)
/// and strict byte cap (anti-OOM), waking immediately on daemon shutdown.
pub(crate) async fn read_bounded_line(
    reader: &mut BufReader<OwnedReadHalf>,
    max_bytes: usize,
    read_timeout: Duration,
    shutdown_rx: &mut watch::Receiver<bool>,
) -> std::io::Result<FrameReadOutcome> {
    let deadline = tokio::time::Instant::now() + read_timeout;
    let mut out = Vec::new();
    loop {
        if *shutdown_rx.borrow() {
            return Ok(FrameReadOutcome::Shutdown);
        }
        let fill_res = tokio::select! {
            biased;
            _ = shutdown_rx.changed() => {
                if *shutdown_rx.borrow() {
                    return Ok(FrameReadOutcome::Shutdown);
                }
                continue;
            }
            _ = tokio::time::sleep_until(deadline) => {
                return Ok(FrameReadOutcome::TimedOut);
            }
            res = reader.fill_buf() => res,
        };
        let buf = fill_res?;
        if buf.is_empty() {
            return Ok(if out.is_empty() {
                FrameReadOutcome::Eof
            } else {
                FrameReadOutcome::Line(out)
            });
        }
        if let Some(nl_pos) = buf.iter().position(|&b| b == b'\n') {
            if out.len().saturating_add(nl_pos) > max_bytes {
                reader.consume(nl_pos + 1);
                return Ok(FrameReadOutcome::Oversized);
            }
            out.extend_from_slice(&buf[..nl_pos]);
            reader.consume(nl_pos + 1);
            if out.last() == Some(&b'\r') {
                out.pop();
            }
            return Ok(FrameReadOutcome::Line(out));
        }
        let avail = buf.len();
        if out.len().saturating_add(avail) > max_bytes {
            reader.consume(avail);
            return Ok(FrameReadOutcome::Oversized);
        }
        out.extend_from_slice(buf);
        reader.consume(avail);
    }
}

/// Write a complete response frame under a hard write timeout while honoring shutdown immediately.
pub(crate) async fn write_bounded_frame(
    writer: &mut OwnedWriteHalf,
    bytes: &[u8],
    write_timeout: Duration,
    shutdown_rx: &mut watch::Receiver<bool>,
) -> std::io::Result<bool> {
    if *shutdown_rx.borrow() {
        return Ok(false);
    }
    let write_fut = async {
        writer.write_all(bytes).await?;
        writer.flush().await
    };
    tokio::select! {
        biased;
        _ = shutdown_rx.changed() => Ok(false),
        res = tokio::time::timeout(write_timeout, write_fut) => {
            match res {
                Ok(Ok(())) => Ok(true),
                Ok(Err(e)) => Err(e),
                Err(_) => Ok(false),
            }
        }
    }
}
