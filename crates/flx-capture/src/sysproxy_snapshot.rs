use std::fs;
use std::io::{Error, ErrorKind};
use std::path::{Path, PathBuf};

use flx_core::config::persistence::{
    read_regular_file_nofollow_bounded, write_atomic_file_no_backup,
};
use serde::{Deserialize, Serialize};

use crate::sysproxy::{ProxyEndpoint, ProxySnapshot};

const MAX_SNAPSHOT_FILE_BYTES: u64 = 64 * 1024;

/// Crash-safe persisted snapshot record written atomically (`0600`) before mutating OS proxy settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SysProxySnapshotRecord {
    pub platform: String,
    pub service_name: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub service_names: Vec<String>,
    pub original_snapshot: ProxySnapshot,
    pub applied_endpoint: Option<ProxyEndpoint>,
    pub active: bool,
    pub updated_at_ms: u64,
}

impl SysProxySnapshotRecord {
    /// Return the authoritative list of OS network services to restore after a restart or toggle-off.
    pub fn resolved_services(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .service_names
            .iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect();
        if out.is_empty()
            && let Some(svc) = self
                .service_name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
        {
            out.push(svc.to_string());
        }
        if out.is_empty() {
            out.push("auto".to_string());
        }
        out
    }
}

/// Atomic `0600` file store for crash-safe OS system proxy restoration across daemon restarts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProxySnapshotFile {
    path: PathBuf,
}

impl ProxySnapshotFile {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Atomically persist `record` via a `0600` `.tmp.<pid>.<atomic_seq>` sibling + `sync_all` + `rename` (RSI #27).
    pub fn save_atomic(&self, record: &SysProxySnapshotRecord) -> Result<(), Error> {
        let encoded = serde_json::to_string_pretty(record)
            .map(String::into_bytes)
            .map_err(|e| Error::new(ErrorKind::InvalidData, format!("serialize snapshot: {e}")))?;

        write_atomic_file_no_backup(&self.path, &encoded).map_err(|err| match err {
            flx_core::ConfigError::Io(io_err) => io_err,
            other => Error::other(other.to_string()),
        })
    }

    /// Load an existing snapshot record if present; returns `Ok(None)` when absent.
    /// Uses `O_NOFOLLOW` + pre-read/streaming size bound to defeat symlink attacks and size TOCTOU.
    pub fn load(&self) -> Result<Option<SysProxySnapshotRecord>, Error> {
        let bytes = match read_regular_file_nofollow_bounded(&self.path, MAX_SNAPSHOT_FILE_BYTES) {
            Ok(b) => b,
            Err(flx_core::ConfigError::Io(e)) if e.kind() == ErrorKind::NotFound => {
                return Ok(None);
            }
            Err(flx_core::ConfigError::Io(e)) => return Err(e),
            Err(other) => return Err(Error::new(ErrorKind::InvalidData, other.to_string())),
        };
        let record = flx_core::parse_json_utf8::<SysProxySnapshotRecord>(&bytes)
            .map_err(|e| Error::new(ErrorKind::InvalidData, format!("parse snapshot: {e}")))?;
        Ok(Some(record))
    }

    /// Remove the snapshot file once original OS proxy settings have been restored.
    pub fn remove(&self) -> Result<bool, Error> {
        match fs::remove_file(&self.path) {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e),
        }
    }
}
