//! Default per-user private `0700` UDS runtime path resolution and inode-checked unlink helpers.

use std::fs;
use std::path::{Path, PathBuf};

/// Maximum UTF-8 byte length kept for default UDS socket paths (macOS `sun_path` safety margin).
const MAX_DEFAULT_SOCK_PATH_BYTES: usize = 95;

/// Platform inode identity `(dev, ino)` used to prevent unlinking a newer daemon's socket/token.
#[cfg(unix)]
pub(crate) type PathInodeId = (u64, u64);
#[cfg(not(unix))]
pub(crate) type PathInodeId = ();

/// Resolve the default per-user private `0700` runtime directory for `flx.sock` and `flx.token`.
///
/// Order:
/// - Explicit `$XDG_RUNTIME_DIR/flx` (all Unix, when path fits `< 96` bytes)
/// - macOS: `$HOME/Library/Application Support/flx` (aligned with `FlxMacApp`) -> `$HOME/.flx/run`
/// - Linux/other Unix: `$HOME/.flx/run`
/// - Fallback: private per-user temp subdirectory (strictly `< 96` bytes on macOS).
pub fn default_runtime_dir() -> PathBuf {
    #[cfg(unix)]
    {
        let xdg = std::env::var("XDG_RUNTIME_DIR").ok();
        let home = std::env::var("HOME").ok();
        let user = std::env::var("USER")
            .or_else(|_| std::env::var("LOGNAME"))
            .ok();
        default_runtime_dir_from(xdg.as_deref(), home.as_deref(), user.as_deref())
    }
    #[cfg(not(unix))]
    {
        let local_app_data = std::env::var("LOCALAPPDATA").ok();
        let home = std::env::var("USERPROFILE")
            .or_else(|_| std::env::var("HOME"))
            .ok();
        let user = std::env::var("USERNAME")
            .or_else(|_| std::env::var("USER"))
            .ok();
        default_runtime_dir_from(local_app_data.as_deref(), home.as_deref(), user.as_deref())
    }
}

fn fits_default_sock_path(dir: &Path) -> bool {
    dir.join("flx.sock").as_os_str().len() <= MAX_DEFAULT_SOCK_PATH_BYTES
}

#[cfg(target_os = "macos")]
fn macos_app_support_dir(home: &str) -> PathBuf {
    PathBuf::from(home)
        .join("Library")
        .join("Application Support")
        .join("flx")
}

#[cfg(target_os = "macos")]
fn socket_exists_nofollow(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| !meta.file_type().is_symlink())
}

/// Pure helper for [`default_runtime_dir`] (deterministic and unit-testable without mutating env).
pub fn default_runtime_dir_from(
    xdg_runtime_dir: Option<&str>,
    home_dir: Option<&str>,
    user_hint: Option<&str>,
) -> PathBuf {
    if let Some(xdg) = xdg_runtime_dir.map(str::trim).filter(|s| !s.is_empty()) {
        let cand = PathBuf::from(xdg).join("flx");
        if fits_default_sock_path(&cand) {
            return cand;
        }
    }
    if let Some(home) = home_dir.map(str::trim).filter(|s| !s.is_empty()) {
        #[cfg(target_os = "macos")]
        {
            let app_support = macos_app_support_dir(home);
            if fits_default_sock_path(&app_support) {
                return app_support;
            }
        }
        let cand = PathBuf::from(home).join(".flx").join("run");
        if fits_default_sock_path(&cand) {
            return cand;
        }
    }
    let sub = fallback_private_subdir_name(user_hint);
    let cand = std::env::temp_dir().join(&sub);
    if fits_default_sock_path(&cand) {
        cand
    } else {
        std::env::temp_dir().join("flx")
    }
}

/// Resolve the default client discovery runtime directory.
///
/// On macOS without an explicit `XDG_RUNTIME_DIR`:
/// 1. `~/Library/Application Support/flx` if `flx.sock` exists (non-symlink)
/// 2. `~/.flx/run` if `flx.sock` exists (non-symlink)
/// 3. Defaults to `~/Library/Application Support/flx` when neither exists.
///
/// On Linux/other Unix and Windows, matches [`default_runtime_dir`] unchanged.
pub fn default_client_runtime_dir() -> PathBuf {
    #[cfg(unix)]
    {
        let xdg = std::env::var("XDG_RUNTIME_DIR").ok();
        let home = std::env::var("HOME").ok();
        let user = std::env::var("USER")
            .or_else(|_| std::env::var("LOGNAME"))
            .ok();
        default_client_runtime_dir_from(xdg.as_deref(), home.as_deref(), user.as_deref())
    }
    #[cfg(not(unix))]
    {
        default_runtime_dir()
    }
}

/// Pure helper for [`default_client_runtime_dir`] (deterministic and testable without mutating env).
pub fn default_client_runtime_dir_from(
    xdg_runtime_dir: Option<&str>,
    home_dir: Option<&str>,
    user_hint: Option<&str>,
) -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        if let Some(xdg) = xdg_runtime_dir.map(str::trim).filter(|s| !s.is_empty()) {
            let cand = PathBuf::from(xdg).join("flx");
            if fits_default_sock_path(&cand) {
                return cand;
            }
        }
        if let Some(home) = home_dir.map(str::trim).filter(|s| !s.is_empty()) {
            let primary = macos_app_support_dir(home);
            let legacy = PathBuf::from(home).join(".flx").join("run");
            let primary_fits = fits_default_sock_path(&primary);
            let legacy_fits = fits_default_sock_path(&legacy);
            if primary_fits && socket_exists_nofollow(&primary.join("flx.sock")) {
                return primary;
            }
            if legacy_fits && socket_exists_nofollow(&legacy.join("flx.sock")) {
                return legacy;
            }
            if primary_fits {
                return primary;
            }
            if legacy_fits {
                return legacy;
            }
        }
    }
    default_runtime_dir_from(xdg_runtime_dir, home_dir, user_hint)
}

/// Resolve the paired `(socket_path, token_file)` for local CLI/`LinkCoreClient` connections.
pub fn default_client_socket_and_token() -> (PathBuf, PathBuf) {
    #[cfg(windows)]
    {
        (
            PathBuf::from(crate::server_ipc_win::WINDOWS_DEFAULT_PIPE_PATH),
            default_token_file(),
        )
    }
    #[cfg(not(windows))]
    {
        let dir = default_client_runtime_dir();
        (dir.join("flx.sock"), dir.join("flx.token"))
    }
}

fn fallback_private_subdir_name(user_hint: Option<&str>) -> String {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::MetadataExt;
        if let Ok(meta) = fs::metadata("/proc/self") {
            return format!("flx-u{}", meta.uid());
        }
    }
    if let Some(raw) = user_hint {
        let clean: String = raw
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
            .take(16)
            .collect();
        if !clean.is_empty() {
            return format!("flx-{clean}");
        }
    }
    "flx-run".to_string()
}

/// Canonical default local IPC endpoint (`<default_runtime_dir>/flx.sock` on Unix,
/// `\\.\pipe\flx-daemon` on Windows).
pub fn default_socket_path() -> PathBuf {
    #[cfg(windows)]
    {
        PathBuf::from(crate::server_ipc_win::WINDOWS_DEFAULT_PIPE_PATH)
    }
    #[cfg(not(windows))]
    {
        default_runtime_dir().join("flx.sock")
    }
}

/// Canonical default `0600` capability token file path (`<default_runtime_dir>/flx.token`).
pub fn default_token_file() -> PathBuf {
    default_runtime_dir().join("flx.token")
}

pub(crate) fn path_inode_id(path: &Path) -> Option<PathInodeId> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let meta = fs::symlink_metadata(path).ok()?;
        Some((meta.dev(), meta.ino()))
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        None
    }
}

/// Unlink `path` on shutdown ONLY if its current `(dev, ino)` matches the file/socket we created.
pub(crate) fn remove_path_if_matching_inode(path: &Path, expected: Option<PathInodeId>) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if let Some((exp_dev, exp_ino)) = expected {
            let Ok(meta) = fs::symlink_metadata(path) else {
                return;
            };
            if meta.dev() != exp_dev || meta.ino() != exp_ino {
                return;
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = expected;
        if crate::server_ipc_win::is_windows_named_pipe_path(path) {
            return;
        }
    }
    let _ = fs::remove_file(path);
}
