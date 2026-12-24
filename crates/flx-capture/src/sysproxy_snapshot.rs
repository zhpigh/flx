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
        let encoded = flx_core::to_pretty_json_string(record)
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
        let val = flx_core::parse_json_utf8::<serde_json::Value>(&bytes)
            .map_err(|e| Error::new(ErrorKind::InvalidData, format!("parse snapshot: {e}")))?;
        let record = parse_snapshot_record(&val)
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

fn parse_opt_endpoint(
    obj: &flx_core::JsonObj<'_>,
    key: &str,
) -> Result<Option<ProxyEndpoint>, flx_core::GuardrailError> {
    match obj.get(key) {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(v) => {
            let o = flx_core::JsonObj::from_value(v, false)?;
            Ok(Some(ProxyEndpoint {
                host: o.req_str("host")?,
                port: o.req_u16("port")?,
                bypass: o.req_str_vec("bypass")?,
            }))
        }
    }
}

fn parse_snapshot_record(
    val: &serde_json::Value,
) -> Result<SysProxySnapshotRecord, flx_core::GuardrailError> {
    let o = flx_core::JsonObj::from_value(val, false)?;
    let orig_v = o.get("original_snapshot").ok_or_else(|| {
        flx_core::GuardrailError::invalid_argument("original_snapshot", "missing")
    })?;
    let orig_o = flx_core::JsonObj::from_value(orig_v, false)?;
    Ok(SysProxySnapshotRecord {
        platform: o.req_str("platform")?,
        service_name: o.opt_str("service_name")?,
        service_names: o.opt_str_vec("service_names")?.unwrap_or_default(),
        original_snapshot: ProxySnapshot {
            http: parse_opt_endpoint(&orig_o, "http")?,
            https: parse_opt_endpoint(&orig_o, "https")?,
            socks: parse_opt_endpoint(&orig_o, "socks")?,
            captured_at_ms: orig_o.req_u64("captured_at_ms")?,
        },
        applied_endpoint: parse_opt_endpoint(&o, "applied_endpoint")?,
        active: o.req_bool("active")?,
        updated_at_ms: o.req_u64("updated_at_ms")?,
    })
}
