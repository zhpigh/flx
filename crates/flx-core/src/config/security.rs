//! Config security helpers: untrusted option sanitization (P1-1), redacted node views (P1-3),
//! and RSI #09 anti-TOCTOU `0600` atomic file persistence with `.bak` dual-generation recovery
//! and read-time control-character sanitization for `profile.json` and `rules.json`.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{Error, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::Serialize;

use crate::config::{ConfigError, OutboundNode, OutboundProtocol, Profile};

static ATOMIC_TMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// Serialize-only recovery & sanitization telemetry reported on persisted state load (RSI #06 / #09).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct LoadRecoveryMeta {
    pub recovered_from_backup: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub primary_error: Option<String>,
    pub sanitized_fields: usize,
}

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

/// Strip control characters (`\x00..=\x1f`, `\x7f`, Unicode control scalars) and trim outer whitespace.
pub fn sanitize_control_text(raw: &str) -> (String, bool) {
    let cleaned: String = raw.chars().filter(|c| !c.is_control()).collect();
    let trimmed = cleaned.trim().to_string();
    let changed = trimmed != raw;
    (trimmed, changed)
}

/// Secondary read-time sanitization of an `OutboundNode` (`name`, `server`, `group`, `transport_options`).
/// Returns the number of modified or stripped fields (RSI #09).
pub fn sanitize_outbound_node(node: &mut OutboundNode) -> usize {
    let mut changes = 0usize;
    let (clean_name, name_changed) = sanitize_control_text(&node.name);
    if name_changed {
        node.name = clean_name;
        changes += 1;
    }
    let (clean_server, server_changed) = sanitize_control_text(&node.server);
    if server_changed {
        node.server = clean_server;
        changes += 1;
    }
    if let Some(ref grp) = node.group {
        let (clean_grp, grp_changed) = sanitize_control_text(grp);
        if clean_grp.is_empty() {
            node.group = None;
            changes += 1;
        } else if grp_changed {
            node.group = Some(clean_grp);
            changes += 1;
        }
    }
    let before_opts = node.transport_options.len();
    strip_reserved_transport_options(&mut node.transport_options);
    if node.transport_options.len() < before_opts {
        changes += before_opts - node.transport_options.len();
    }
    let mut rebuilt = BTreeMap::new();
    let mut opt_changed = false;
    for (k, v) in &node.transport_options {
        let (ck, kc) = sanitize_control_text(k);
        let (cv, vc) = sanitize_control_text(v);
        if kc || vc {
            opt_changed = true;
            changes += 1;
        }
        if !ck.is_empty() {
            rebuilt.insert(ck, cv);
        } else {
            opt_changed = true;
        }
    }
    if opt_changed {
        node.transport_options = rebuilt;
    }
    changes
}

/// Secondary read-time sanitization of a persisted `Profile` (RSI #09).
pub fn sanitize_profile(profile: &mut Profile) -> usize {
    let mut changes = 0usize;
    let (clean_sel, sel_changed) = sanitize_control_text(&profile.selected_outbound);
    if sel_changed {
        profile.selected_outbound = if clean_sel.is_empty() {
            "direct".to_string()
        } else {
            clean_sel
        };
        changes += 1;
    }
    for node in &mut profile.nodes {
        changes += sanitize_outbound_node(node);
    }
    changes
}

/// Derive the previous-generation sibling `.bak` path for a state file (e.g. `profile.json.bak`).
pub fn backup_path_for(path: &Path) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(".bak");
    PathBuf::from(os)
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

/// Atomically persist `bytes` to `path` with RSI #09 anti-TOCTOU hardening:
/// 1. Refuses symlink destinations (`symlink_metadata` check);
/// 2. Preserves the previous generation in `<path>.bak` via atomic `0600` temp+sync+rename;
/// 3. Writes the new content to a CSPRNG-randomized sibling temp file created with
///    `OpenOptions::new().write(true).create_new(true).mode(0o600)`, `sync_all()`, and atomic `rename`.
pub fn write_atomic_restricted_file(path: &Path, bytes: &[u8]) -> Result<(), ConfigError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }

    match fs::symlink_metadata(path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                return Err(ConfigError::Io(Error::new(
                    ErrorKind::PermissionDenied,
                    format!(
                        "refusing to overwrite symlink state file: {}",
                        path.display()
                    ),
                )));
            }
            if meta.file_type().is_file() {
                let prev = fs::read(path)?;
                let bak = backup_path_for(path);
                if let Ok(bak_meta) = fs::symlink_metadata(&bak)
                    && bak_meta.file_type().is_symlink()
                {
                    return Err(ConfigError::Io(Error::new(
                        ErrorKind::PermissionDenied,
                        format!(
                            "refusing to overwrite symlink backup file: {}",
                            bak.display()
                        ),
                    )));
                }
                write_atomic_single(&bak, &prev)?;
            }
        }
        Err(err) if err.kind() == ErrorKind::NotFound => {}
        Err(err) => return Err(ConfigError::Io(err)),
    }

    write_atomic_single(path, bytes)
}

fn write_atomic_single(path: &Path, bytes: &[u8]) -> Result<(), ConfigError> {
    let pid = std::process::id();
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("flx-state");

    let mut last_err = None;
    for _ in 0..4 {
        let seq = ATOMIC_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let rand_hex = random_hex_suffix();
        let tmp_name = format!(".{file_name}.{pid}.{seq}.{rand_hex}.tmp");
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

        let mut file = match opts.open(&tmp_path) {
            Ok(f) => f,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                last_err = Some(e);
                continue;
            }
            Err(e) => return Err(ConfigError::Io(e)),
        };

        let write_res: Result<(), ConfigError> = (|| {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                file.set_permissions(fs::Permissions::from_mode(0o600))?;
            }
            file.write_all(bytes)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&tmp_path, path)?;
            #[cfg(unix)]
            if let Some(parent) = path.parent()
                && !parent.as_os_str().is_empty()
                && let Ok(dir) = fs::File::open(parent)
            {
                let _ = dir.sync_all();
            }
            Ok(())
        })();
        if write_res.is_err() {
            let _ = fs::remove_file(&tmp_path);
        }
        return write_res;
    }

    Err(ConfigError::Io(last_err.unwrap_or_else(|| {
        Error::new(
            ErrorKind::AlreadyExists,
            "failed to allocate unique temp file",
        )
    })))
}

fn random_hex_suffix() -> String {
    let mut raw = [0u8; 8];
    if getrandom::fill(&mut raw).is_err() {
        let fallback = ATOMIC_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        raw = fallback.to_le_bytes();
    }
    let mut out = String::with_capacity(16);
    for b in raw {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

/// Load a persisted `Profile` from `path` with RSI #09 read-time sanitization and automatic
/// `.bak` dual-generation disaster recovery if the primary file is corrupted or truncated.
pub fn load_profile_with_recovery(path: &Path) -> Result<(Profile, LoadRecoveryMeta), ConfigError> {
    match parse_and_sanitize_profile_file(path) {
        Ok((profile, sanitized_fields)) => Ok((
            profile,
            LoadRecoveryMeta {
                recovered_from_backup: false,
                primary_error: None,
                sanitized_fields,
            },
        )),
        Err(primary_err) => {
            let bak = backup_path_for(path);
            if bak.exists()
                && let Ok((profile, sanitized_fields)) = parse_and_sanitize_profile_file(&bak)
            {
                return Ok((
                    profile,
                    LoadRecoveryMeta {
                        recovered_from_backup: true,
                        primary_error: Some(primary_err.to_string()),
                        sanitized_fields,
                    },
                ));
            }
            Err(primary_err)
        }
    }
}

fn parse_and_sanitize_profile_file(path: &Path) -> Result<(Profile, usize), ConfigError> {
    let body = fs::read_to_string(path)?;
    let mut profile: Profile = serde_json::from_str(&body)?;
    profile.locale = Profile::validate_locale_pref(&profile.locale)?;
    let sanitized = sanitize_profile(&mut profile);
    Ok((profile, sanitized))
}
