use std::fs::{self, OpenOptions};
use std::io::{Error, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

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

    /// Atomically persist `record` via a `0600` sibling temporary file + `sync_all` + `rename`.
    pub fn save_atomic(&self, record: &SysProxySnapshotRecord) -> Result<(), Error> {
        if let Some(parent) = self.path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        let encoded = serde_json::to_string_pretty(record)
            .map(String::into_bytes)
            .map_err(|e| Error::new(ErrorKind::InvalidData, format!("serialize snapshot: {e}")))?;

        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let file_name = self
            .path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("sysproxy-snapshot.json");
        let tmp_path = self
            .path
            .with_file_name(format!(".{file_name}.tmp.{}.{nanos}", std::process::id()));

        write_file_restricted(&tmp_path, &encoded)?;
        if let Err(err) = fs::rename(&tmp_path, &self.path) {
            let _ = fs::remove_file(&tmp_path);
            return Err(err);
        }
        Ok(())
    }

    /// Load an existing snapshot record if present; returns `Ok(None)` when absent.
    pub fn load(&self) -> Result<Option<SysProxySnapshotRecord>, Error> {
        let meta = match fs::metadata(&self.path) {
            Ok(m) => m,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        if meta.len() > MAX_SNAPSHOT_FILE_BYTES {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "sysproxy snapshot file exceeds 64 KiB cap",
            ));
        }
        let bytes = fs::read(&self.path)?;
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

#[cfg(unix)]
fn write_file_restricted(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    file.set_permissions(fs::Permissions::from_mode(0o600))?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(())
}

#[cfg(not(unix))]
fn write_file_restricted(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(())
}
