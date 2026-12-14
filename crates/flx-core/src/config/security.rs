//! Config security helpers: untrusted option sanitization (P1-1), redacted node views (P1-3),
//! and umask-proof atomic `0600` file persistence for `profile.json` and `rules.json` (P1-3 / P2-3).

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::Serialize;

use crate::config::{ConfigError, OutboundNode, OutboundProtocol};

static ATOMIC_TMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// Strip internal dialer-override keys (`protocol_plugin`, `dialer_override`, `outbound_override`)
/// from untrusted subscription/URI/YAML/JSON `transport_options` to prevent cleartext downgrade (P1-1).
pub fn strip_reserved_transport_options(opts: &mut BTreeMap<String, String>) {
    opts.retain(|k, _| {
        let norm = k.trim().to_ascii_lowercase().replace('-', "_");
        !matches!(
            norm.as_str(),
            "protocol_plugin" | "dialer_override" | "outbound_override"
        )
    });
}

/// Returns `true` if a `transport_options` key holds sensitive credential material that MUST be
/// stripped from read-only `nodes.list` / MCP views (P1-3).
pub fn is_sensitive_transport_option_key(key: &str) -> bool {
    let norm = key.trim().to_ascii_lowercase().replace('-', "_");
    matches!(
        norm.as_str(),
        "password"
            | "uuid"
            | "auth"
            | "private_key"
            | "preshared_key"
            | "psk"
            | "token"
            | "secret"
            | "shared_secret"
            | "ipsec_psk"
            | "credential"
    )
}

/// Redacted read-only wire view of an `OutboundNode` (RSI #06 Serialize-only, P1-3 zero plaintext leak).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OutboundNodeView {
    pub name: String,
    pub protocol: OutboundProtocol,
    pub server: String,
    pub port: u16,
    pub has_credentials: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub credential_ref: Option<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub transport_options: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_rtt_ms: Option<u64>,
}

impl OutboundNode {
    /// Build a redacted Serialize-only view safe for `nodes.list`, UI clients, and MCP `flx_list_nodes` (P1-3).
    pub fn to_redacted_view(&self) -> OutboundNodeView {
        let has_credentials = self
            .credential_ref
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
            || self
                .transport_options
                .keys()
                .any(|k| is_sensitive_transport_option_key(k));
        let transport_options = self
            .transport_options
            .iter()
            .filter(|(k, _)| !is_sensitive_transport_option_key(k))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        OutboundNodeView {
            name: self.name.clone(),
            protocol: self.protocol,
            server: self.server.clone(),
            port: self.port,
            has_credentials,
            credential_ref: has_credentials.then(|| "[REDACTED]".to_string()),
            transport_options,
            group: self.group.clone(),
            last_rtt_ms: self.last_rtt_ms,
        }
    }
}

/// Atomically persist `bytes` to `path` via a unique sibling temp file, umask-proof `0600`
/// permissions (on Unix), `sync_all()`, and atomic `rename` (P1-3 / P2-3).
pub fn write_atomic_restricted_file(path: &Path, bytes: &[u8]) -> Result<(), ConfigError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let seq = ATOMIC_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("flx-state");
    let tmp_name = format!(".{file_name}.{pid}.{seq}.tmp");
    let tmp_path = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join(tmp_name),
        _ => Path::new(&tmp_name).to_path_buf(),
    };

    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let write_res: Result<(), ConfigError> = (|| {
        let mut file = opts.open(&tmp_path)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(fs::Permissions::from_mode(0o600))?;
        }
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp_path, path)?;
        Ok(())
    })();
    if write_res.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }
    write_res
}
