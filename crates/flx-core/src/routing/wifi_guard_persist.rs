//! RSI #09 atomic `0600` persistence, `.bak` recovery, and read-time sanitization for `wifi-guard.json`.
//!
//! Ephemeral runtime state (`WifiGuardEphemeral`) is NEVER written to disk and NEVER accepted from
//! untrusted JSON (RSI #10 bidirectional ephemeral isolation).

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::config::{
    ConfigError, LoadRecoveryMeta, backup_path_for, is_permission_refusal, path_exists_nofollow,
    read_regular_file_nofollow, sanitize_control_text, write_atomic_restricted_file_checked,
};
use crate::routing::validate_rule_outbound_target;
use crate::routing::wifi_guard::{WifiGuardEphemeral, WifiGuardPolicy};
use crate::safety::GuardrailError;

pub const MAX_TRUSTED_SSIDS: usize = 64;
pub const MAX_SSID_LEN: usize = 64;

/// Action taken when connected to an untrusted / public Wi-Fi network.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UntrustedWifiAction {
    KeepCurrent,
    SwitchOutbound(String),
}

impl Default for UntrustedWifiAction {
    fn default() -> Self {
        Self::SwitchOutbound("auto:fastest".to_string())
    }
}

impl UntrustedWifiAction {
    /// Validate and canonicalize an untrusted Wi-Fi action; refuses `"reject"` (anti-self-lockout).
    pub fn parse(raw: &str) -> Result<Self, GuardrailError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
            return Err(GuardrailError::invalid_argument(
                "untrusted_action",
                "untrusted_action must be a non-empty printable string",
            ));
        }
        let lower = trimmed.to_ascii_lowercase().replace('-', "_");
        if matches!(lower.as_str(), "keep_current" | "keep" | "none") {
            return Ok(Self::KeepCurrent);
        }
        let canonical = validate_rule_outbound_target(trimmed)?;
        if canonical.eq_ignore_ascii_case("reject") {
            return Err(GuardrailError::invalid_argument(
                "untrusted_action",
                "wifi guard refuses 'reject' outbound to prevent self-lockout",
            ));
        }
        Ok(Self::SwitchOutbound(canonical))
    }

    pub fn as_wire_str(&self) -> &str {
        match self {
            Self::KeepCurrent => "keep_current",
            Self::SwitchOutbound(target) => target.as_str(),
        }
    }
}

/// Validate a single SSID string (printable, non-empty after trim, `<= MAX_SSID_LEN`).
pub fn validate_ssid(raw: &str) -> Result<String, GuardrailError> {
    if raw.chars().any(char::is_control) {
        return Err(GuardrailError::invalid_argument(
            "ssid",
            "SSID must not contain control characters",
        ));
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_SSID_LEN {
        return Err(GuardrailError::invalid_argument(
            "ssid",
            "SSID must be 1..=64 printable bytes",
        ));
    }
    Ok(trimmed.to_string())
}

/// Validate, deduplicate, and bound a list of trusted SSIDs (`<= MAX_TRUSTED_SSIDS`).
pub fn validate_trusted_ssids(raw: &[String]) -> Result<Vec<String>, GuardrailError> {
    if raw.len() > MAX_TRUSTED_SSIDS {
        return Err(GuardrailError::invalid_argument(
            "trusted_ssids",
            "trusted_ssids exceeds maximum capacity (64)",
        ));
    }
    let mut out = Vec::with_capacity(raw.len());
    for item in raw {
        let valid = validate_ssid(item)?;
        if !out.contains(&valid) {
            out.push(valid);
        }
    }
    Ok(out)
}

#[derive(Debug, Serialize)]
struct PersistedWifiGuardOut<'a> {
    version: u32,
    enabled: bool,
    trusted_ssids: &'a [String],
    untrusted_action: &'a str,
}

#[derive(Debug, Deserialize)]
struct UntrustedWifiGuardDiskFile {
    #[allow(dead_code)]
    version: u32,
    #[serde(default)]
    enabled: bool,
    #[serde(default)]
    trusted_ssids: Vec<String>,
    #[serde(default = "default_action_str")]
    untrusted_action: String,
}

fn default_action_str() -> String {
    "auto:fastest".to_string()
}

fn is_valid_wifi_guard_bytes(raw: &[u8]) -> bool {
    serde_json::from_slice::<UntrustedWifiGuardDiskFile>(raw).is_ok()
}

/// Atomically persist `WifiGuardPolicy` config (`0600` + `.bak`, excluding ephemeral runtime state).
pub fn save_wifi_guard_atomic(path: &Path, policy: &WifiGuardPolicy) -> Result<(), ConfigError> {
    let body = serde_json::to_string_pretty(&PersistedWifiGuardOut {
        version: 1,
        enabled: policy.enabled,
        trusted_ssids: &policy.trusted_ssids,
        untrusted_action: policy.untrusted_action.as_wire_str(),
    })?;
    write_atomic_restricted_file_checked(path, body.as_bytes(), is_valid_wifi_guard_bytes)
}

/// Load `WifiGuardPolicy` with RSI #09 `.bak` disaster recovery and read-time sanitization.
pub fn load_wifi_guard_with_recovery(
    path: &Path,
) -> Result<(WifiGuardPolicy, LoadRecoveryMeta), ConfigError> {
    let bak = backup_path_for(path);
    if !path_exists_nofollow(path) {
        if path_exists_nofollow(&bak) {
            let (policy, sanitized_fields) = parse_and_sanitize_wifi_guard(&bak)?;
            return Ok((
                policy,
                LoadRecoveryMeta {
                    recovered_from_backup: true,
                    primary_error: Some("primary wifi-guard file missing".to_string()),
                    sanitized_fields,
                },
            ));
        }
        return Ok((WifiGuardPolicy::default(), LoadRecoveryMeta::default()));
    }
    match parse_and_sanitize_wifi_guard(path) {
        Ok((policy, sanitized_fields)) => Ok((
            policy,
            LoadRecoveryMeta {
                recovered_from_backup: false,
                primary_error: None,
                sanitized_fields,
            },
        )),
        Err(primary_err) => {
            if !is_permission_refusal(&primary_err)
                && path_exists_nofollow(&bak)
                && let Ok((policy, sanitized_fields)) = parse_and_sanitize_wifi_guard(&bak)
            {
                return Ok((
                    policy,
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

fn parse_and_sanitize_wifi_guard(path: &Path) -> Result<(WifiGuardPolicy, usize), ConfigError> {
    let raw = read_regular_file_nofollow(path)?;
    let text = String::from_utf8(raw)
        .map_err(|e| ConfigError::ParseError(format!("invalid UTF-8 in wifi-guard.json: {e}")))?;
    let parsed: UntrustedWifiGuardDiskFile = serde_json::from_str(&text)?;
    let mut sanitized = 0usize;
    let mut ssids = Vec::new();
    for raw_ssid in parsed.trusted_ssids {
        if ssids.len() >= MAX_TRUSTED_SSIDS {
            sanitized += 1;
            continue;
        }
        let (clean, changed) = sanitize_control_text(&raw_ssid);
        if changed {
            sanitized += 1;
        }
        if clean.is_empty() || clean.len() > MAX_SSID_LEN || ssids.contains(&clean) {
            sanitized += 1;
            continue;
        }
        ssids.push(clean);
    }
    let action = match UntrustedWifiAction::parse(&parsed.untrusted_action) {
        Ok(a) => a,
        Err(_) => {
            sanitized += 1;
            UntrustedWifiAction::default()
        }
    };
    Ok((
        WifiGuardPolicy {
            enabled: parsed.enabled,
            trusted_ssids: ssids,
            untrusted_action: action,
            ephemeral: WifiGuardEphemeral::default(),
        },
        sanitized,
    ))
}
