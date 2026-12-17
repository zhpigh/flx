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
/// Order: `$XDG_RUNTIME_DIR/flx` -> `$HOME/.flx/run` -> private per-user temp subdirectory
/// (ensuring the resulting `flx.sock` path stays strictly `< 96` bytes on macOS).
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

/// Pure helper for [`default_runtime_dir`] (deterministic and unit-testable without mutating env).
pub fn default_runtime_dir_from(
    xdg_runtime_dir: Option<&str>,
    home_dir: Option<&str>,
    user_hint: Option<&str>,
) -> PathBuf {
    let fits = |dir: &Path| dir.join("flx.sock").as_os_str().len() <= MAX_DEFAULT_SOCK_PATH_BYTES;
    if let Some(xdg) = xdg_runtime_dir.map(str::trim).filter(|s| !s.is_empty()) {
        let cand = PathBuf::from(xdg).join("flx");
        if fits(&cand) {
            return cand;
        }
    }
    if let Some(home) = home_dir.map(str::trim).filter(|s| !s.is_empty()) {
        let cand = PathBuf::from(home).join(".flx").join("run");
        if fits(&cand) {
            return cand;
        }
    }
    let sub = fallback_private_subdir_name(user_hint);
    let cand = std::env::temp_dir().join(&sub);
    if fits(&cand) {
        cand
    } else {
        std::env::temp_dir().join("flx")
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
