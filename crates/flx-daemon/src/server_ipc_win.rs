//! Thin, zero-`unsafe` Windows local IPC transport (`\\.\pipe\*`) and pipe-name derivation.
//!
//! Keeps Unix UDS behavior in `server_uds.rs` 100% isolated under `#[cfg(unix)]`, while giving
//! Windows native local Named Pipe transport (`PIPE_REJECT_REMOTE_CLIENTS` + `first_pipe_instance`)
//! with the same 2 MiB framing, read/write timeouts, 64-connection cap, and `<500ms` shutdown.

use std::io::{Error, ErrorKind};
use std::path::Path;

use crate::server_uds_paths::PathInodeId;

/// Platform-native local IPC stream (`UnixStream` on Unix, `NamedPipeServer` on Windows).
#[cfg(unix)]
pub(crate) type LocalIpcStream = tokio::net::UnixStream;
#[cfg(unix)]
pub(crate) type LocalReadHalf = tokio::net::unix::OwnedReadHalf;
#[cfg(unix)]
pub(crate) type LocalWriteHalf = tokio::net::unix::OwnedWriteHalf;

#[cfg(windows)]
pub(crate) type LocalIpcStream = tokio::net::windows::named_pipe::NamedPipeServer;
#[cfg(windows)]
pub(crate) type LocalReadHalf = tokio::io::ReadHalf<LocalIpcStream>;
#[cfg(windows)]
pub(crate) type LocalWriteHalf = tokio::io::WriteHalf<LocalIpcStream>;

#[cfg(unix)]
pub(crate) fn split_local_stream(stream: LocalIpcStream) -> (LocalReadHalf, LocalWriteHalf) {
    stream.into_split()
}

#[cfg(windows)]
pub(crate) fn split_local_stream(stream: LocalIpcStream) -> (LocalReadHalf, LocalWriteHalf) {
    tokio::io::split(stream)
}

#[cfg(unix)]
#[derive(Debug)]
pub(crate) struct LocalIpcListener(tokio::net::UnixListener);

#[cfg(windows)]
#[derive(Debug)]
pub(crate) struct LocalIpcListener(WindowsPipeListener);

impl LocalIpcListener {
    pub(crate) async fn accept(&mut self) -> std::io::Result<LocalIpcStream> {
        #[cfg(unix)]
        {
            self.0.accept().await.map(|(stream, _)| stream)
        }
        #[cfg(windows)]
        {
            self.0.accept().await
        }
    }
}

/// Bind the local control-plane listener (`0600` UDS on Unix, local Named Pipe on Windows).
pub(crate) fn bind_local_listener(
    socket_path: &Path,
) -> std::io::Result<(LocalIpcListener, Option<PathInodeId>)> {
    #[cfg(unix)]
    {
        let (listener, sock_id) = crate::server_uds::bind_uds_listener_hardened(socket_path)?;
        Ok((LocalIpcListener(listener), sock_id))
    }
    #[cfg(windows)]
    {
        let listener = WindowsPipeListener::bind(socket_path)?;
        Ok((LocalIpcListener(listener), None))
    }
}

/// Canonical Windows Named Pipe path matching `clients/windows/FlxService/FlxWindowsService.cs`.
pub const WINDOWS_DEFAULT_PIPE_PATH: &str = r"\\.\pipe\flx-daemon";

const MAX_WINDOWS_PIPE_NAME_BYTES: usize = 256;

/// Returns `true` if `path` already targets a Windows local Named Pipe (`\\.\pipe\<name>`).
pub fn is_windows_named_pipe_path(path: &Path) -> bool {
    path.to_str().and_then(strip_windows_pipe_prefix).is_some()
}

fn strip_windows_pipe_prefix(raw: &str) -> Option<&str> {
    if raw.len() < 9 || !raw.is_char_boundary(9) {
        return None;
    }
    let prefix = &raw[..9];
    if prefix.eq_ignore_ascii_case(r"\\.\pipe\") || prefix.eq_ignore_ascii_case("//./pipe/") {
        Some(&raw[9..])
    } else {
        None
    }
}

/// Resolve a Windows local Named Pipe name from `socket_path`.
///
/// - Direct `\\.\pipe\<name>` paths are validated and preserved verbatim.
/// - Regular filesystem paths (e.g. `C:\Users\dev\.flx\run\flx.sock`) are deterministically
///   mapped to `\\.\pipe\flx-<16-hex>` via BLAKE3 so multiple daemons/tests never collide.
pub fn windows_pipe_name_for_path(path: &Path) -> std::io::Result<String> {
    let raw = path.to_str().ok_or_else(|| {
        Error::new(
            ErrorKind::InvalidInput,
            "local IPC socket path must be valid UTF-8",
        )
    })?;
    if raw.is_empty() || raw.contains('\0') {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "local IPC socket path must not be empty or contain NUL",
        ));
    }
    if let Some(name) = strip_windows_pipe_prefix(raw) {
        if name.is_empty()
            || name.contains(['\\', '/', '\0'])
            || name.contains("..")
            || name.chars().any(char::is_control)
        {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                format!("invalid Windows named pipe name: {raw}"),
            ));
        }
        let full = format!(r"\\.\pipe\{name}");
        if full.len() > MAX_WINDOWS_PIPE_NAME_BYTES {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "Windows named pipe path exceeds 256 bytes",
            ));
        }
        return Ok(full);
    }

    let normalized: String = raw
        .chars()
        .map(|c| {
            if c == '/' {
                '\\'
            } else {
                c.to_ascii_lowercase()
            }
        })
        .collect();
    let digest = blake3::hash(normalized.as_bytes());
    let mut hex = String::with_capacity(16);
    const HEX: &[u8; 16] = b"0123456789abcdef";
    for &b in &digest.as_bytes()[..8] {
        hex.push(HEX[(b >> 4) as usize] as char);
        hex.push(HEX[(b & 0x0f) as usize] as char);
    }
    Ok(format!(r"\\.\pipe\flx-{hex}"))
}

#[cfg(windows)]
mod win_transport {
    use std::io::{Error, ErrorKind};
    use std::path::Path;
    use std::time::Duration;

    use tokio::net::windows::named_pipe::{
        ClientOptions, NamedPipeClient, NamedPipeServer, ServerOptions,
    };

    use super::windows_pipe_name_for_path;

    const ERROR_PIPE_BUSY: i32 = 231;
    const MAX_BUSY_RETRIES: u8 = 25;

    /// Cancel-safe Windows local Named Pipe listener (`PIPE_REJECT_REMOTE_CLIENTS` enabled).
    #[derive(Debug)]
    pub(crate) struct WindowsPipeListener {
        pipe_name: String,
        next_server: Option<NamedPipeServer>,
    }

    impl WindowsPipeListener {
        pub(crate) fn bind(socket_path: &Path) -> std::io::Result<Self> {
            let pipe_name = windows_pipe_name_for_path(socket_path)?;
            let first = ServerOptions::new()
                .first_pipe_instance(true)
                .reject_remote_clients(true)
                .create(&pipe_name)?;
            Ok(Self {
                pipe_name,
                next_server: Some(first),
            })
        }

        pub(crate) async fn accept(&mut self) -> std::io::Result<NamedPipeServer> {
            if self.next_server.is_none() {
                let server = ServerOptions::new()
                    .reject_remote_clients(true)
                    .create(&self.pipe_name)?;
                self.next_server = Some(server);
            }
            if let Some(ref server) = self.next_server
                && let Err(err) = server.connect().await
            {
                let _ = self.next_server.take();
                return Err(err);
            }
            let connected = self.next_server.take().ok_or_else(|| {
                Error::new(ErrorKind::BrokenPipe, "named pipe server instance missing")
            })?;
            if let Ok(replacement) = ServerOptions::new()
                .reject_remote_clients(true)
                .create(&self.pipe_name)
            {
                self.next_server = Some(replacement);
            }
            Ok(connected)
        }
    }

    pub(crate) async fn connect_windows_pipe(
        socket_path: &Path,
    ) -> std::io::Result<NamedPipeClient> {
        let pipe_name = windows_pipe_name_for_path(socket_path)?;
        for attempt in 0..=MAX_BUSY_RETRIES {
            match ClientOptions::new().open(&pipe_name) {
                Ok(client) => return Ok(client),
                Err(err)
                    if err.raw_os_error() == Some(ERROR_PIPE_BUSY)
                        && attempt < MAX_BUSY_RETRIES =>
                {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
                Err(err) => return Err(err),
            }
        }
        Err(Error::new(
            ErrorKind::TimedOut,
            format!("Windows named pipe busy after retries: {pipe_name}"),
        ))
    }
}

#[cfg(windows)]
pub(crate) use win_transport::{WindowsPipeListener, connect_windows_pipe};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_explicit_named_pipe_paths() {
        assert!(is_windows_named_pipe_path(Path::new(
            WINDOWS_DEFAULT_PIPE_PATH
        )));
        assert_eq!(
            windows_pipe_name_for_path(Path::new(r"\\.\pipe\flx-daemon")).unwrap(),
            r"\\.\pipe\flx-daemon"
        );
        assert_eq!(
            windows_pipe_name_for_path(Path::new("//./PIPE/flx-custom")).unwrap(),
            r"\\.\pipe\flx-custom"
        );
        assert!(windows_pipe_name_for_path(Path::new(r"\\.\pipe\")).is_err());
        assert!(windows_pipe_name_for_path(Path::new(r"\\.\pipe\..\evil")).is_err());
        assert!(windows_pipe_name_for_path(Path::new(r"\\.\pipe\sub\bad")).is_err());
        assert!(windows_pipe_name_for_path(Path::new("")).is_err());
    }

    #[test]
    fn maps_filesystem_paths_deterministically_and_case_insensitively() {
        assert!(!is_windows_named_pipe_path(Path::new(
            r"C:\Users\dev\.flx\run\flx.sock"
        )));
        let p1 = windows_pipe_name_for_path(Path::new(r"C:\Users\Dev\.flx\run\flx.sock")).unwrap();
        let p2 = windows_pipe_name_for_path(Path::new("c:/users/dev/.flx/run/flx.sock")).unwrap();
        let p3 =
            windows_pipe_name_for_path(Path::new(r"C:\Users\Dev\.flx\run\other.sock")).unwrap();
        assert_eq!(p1, p2);
        assert_ne!(p1, p3);
        assert!(p1.starts_with(r"\\.\pipe\flx-"));
        assert_eq!(p1.len(), r"\\.\pipe\flx-".len() + 16);
    }
}
