//! Open Access configuration (`open-access.json`) shared by CLI/HTTP MCP server and UI clients.
//!
//! Persists stdio/HTTP MCP transport toggles, listening port, per-LAN circle whitelist,
//! per-call timeout, global permission policy, disabled capability IDs, and per-resource ACLs.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config::{
    ConfigError, LoadRecoveryMeta, read_regular_file_nofollow, write_atomic_restricted_file_checked,
};
use crate::safety::GuardrailError;

pub const DEFAULT_OPEN_ACCESS_HTTP_PORT: u16 = 7891;
pub const DEFAULT_OPEN_ACCESS_TIMEOUT_SEC: u32 = 15;
pub const MAX_OPEN_ACCESS_TIMEOUT_SEC: u32 = 3600;
pub const MAX_OPEN_ACCESS_LAN_CIRCLES: usize = 64;
pub const MAX_OPEN_ACCESS_DISABLED_CAPS: usize = 256;
pub const MAX_OPEN_ACCESS_RESOURCE_ACLS: usize = 512;

/// Canonical Open Access configuration persisted in daemon state (`open-access.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenAccessConfig {
    pub stdio_enabled: bool,
    pub http_enabled: bool,
    pub http_port: u16,
    pub http_lan_circles: Vec<String>,
    pub timeout_sec: u32,
    pub global_policy: String,
    pub disabled_capabilities: Vec<String>,
    pub resource_acls: BTreeMap<String, Value>,
}

impl Default for OpenAccessConfig {
    fn default() -> Self {
        Self {
            stdio_enabled: true,
            http_enabled: false,
            http_port: DEFAULT_OPEN_ACCESS_HTTP_PORT,
            http_lan_circles: Vec::new(),
            timeout_sec: DEFAULT_OPEN_ACCESS_TIMEOUT_SEC,
            global_policy: "ask_approval".to_string(),
            disabled_capabilities: Vec::new(),
            resource_acls: BTreeMap::new(),
        }
    }
}

/// Normalize and validate an Open Access policy level (`deny_all | read_only | ask_approval | full_access`,
/// plus optional `inherit` for per-resource overrides).
pub fn normalize_open_access_policy(
    raw: &str,
    allow_inherit: bool,
) -> Result<String, GuardrailError> {
    let norm = raw.trim().to_ascii_lowercase().replace('-', "_");
    match norm.as_str() {
        "deny_all" | "deny" => Ok("deny_all".to_string()),
        "read_only" | "readonly" => Ok("read_only".to_string()),
        "ask_approval" | "confirm" | "ask" => Ok("ask_approval".to_string()),
        "full_access" | "full_auto" | "allow" | "auto" => Ok("full_access".to_string()),
        "inherit" if allow_inherit => Ok("inherit".to_string()),
        _ => Err(GuardrailError::invalid_argument(
            "policy",
            if allow_inherit {
                "policy must be deny_all, read_only, ask_approval, full_access, or inherit"
            } else {
                "global_policy must be deny_all, read_only, ask_approval, or full_access"
            },
        )),
    }
}

impl OpenAccessConfig {
    pub fn set_http_port(&mut self, port: u16) -> Result<(), GuardrailError> {
        if port == 0 {
            return Err(GuardrailError::invalid_argument(
                "http_port",
                "http_port must be 1..=65535",
            ));
        }
        self.http_port = port;
        Ok(())
    }

    pub fn set_timeout_sec(&mut self, secs: u32) -> Result<(), GuardrailError> {
        if secs > MAX_OPEN_ACCESS_TIMEOUT_SEC {
            return Err(GuardrailError::invalid_argument(
                "timeout_sec",
                "timeout_sec must be 0..=3600",
            ));
        }
        self.timeout_sec = secs;
        Ok(())
    }

    pub fn set_global_policy(&mut self, raw: &str) -> Result<(), GuardrailError> {
        self.global_policy = normalize_open_access_policy(raw, false)?;
        Ok(())
    }

    pub fn set_http_lan_circles(&mut self, circles: Vec<String>) -> Result<(), GuardrailError> {
        if circles.len() > MAX_OPEN_ACCESS_LAN_CIRCLES {
            return Err(GuardrailError::invalid_argument(
                "http_lan_circles",
                "too many http_lan_circles entries (max 64)",
            ));
        }
        let mut clean = Vec::with_capacity(circles.len());
        for c in circles {
            let trimmed = c.trim();
            if !crate::is_valid_identifier_slug(trimmed) {
                return Err(GuardrailError::invalid_argument(
                    "http_lan_circles",
                    "circle id must be a valid identifier slug",
                ));
            }
            if !clean.iter().any(|x| x == trimmed) {
                clean.push(trimmed.to_string());
            }
        }
        crate::compact_sort(&mut clean);
        self.http_lan_circles = clean;
        Ok(())
    }

    pub fn set_disabled_capabilities(&mut self, caps: Vec<String>) -> Result<(), GuardrailError> {
        if caps.len() > MAX_OPEN_ACCESS_DISABLED_CAPS {
            return Err(GuardrailError::invalid_argument(
                "disabled_capabilities",
                "too many disabled_capabilities entries (max 256)",
            ));
        }
        let mut clean = Vec::with_capacity(caps.len());
        for cap in caps {
            let trimmed = cap.trim();
            if !crate::is_valid_identifier_slug(trimmed) {
                return Err(GuardrailError::invalid_argument(
                    "disabled_capabilities",
                    "capability id must be a valid identifier slug",
                ));
            }
            if !clean.iter().any(|x| x == trimmed) {
                clean.push(trimmed.to_string());
            }
        }
        crate::compact_sort(&mut clean);
        self.disabled_capabilities = clean;
        Ok(())
    }

    pub fn set_capability_enabled(
        &mut self,
        capability: &str,
        enabled: bool,
    ) -> Result<(), GuardrailError> {
        let trimmed = capability.trim();
        if !crate::is_valid_identifier_slug(trimmed) {
            return Err(GuardrailError::invalid_argument(
                "capability",
                "capability id must be a valid identifier slug",
            ));
        }
        if enabled {
            self.disabled_capabilities.retain(|c| c != trimmed);
        } else if !self.disabled_capabilities.iter().any(|c| c == trimmed) {
            if self.disabled_capabilities.len() >= MAX_OPEN_ACCESS_DISABLED_CAPS {
                return Err(GuardrailError::invalid_argument(
                    "disabled_capabilities",
                    "disabled_capabilities capacity reached",
                ));
            }
            self.disabled_capabilities.push(trimmed.to_string());
            crate::compact_sort(&mut self.disabled_capabilities);
        }
        Ok(())
    }

    pub fn set_resource_acl(&mut self, key: &str, value: Value) -> Result<(), GuardrailError> {
        let trimmed = key.trim();
        if trimmed.is_empty() || trimmed.len() > 128 || trimmed.chars().any(char::is_control) {
            return Err(GuardrailError::invalid_argument(
                "resource",
                "resource ACL key must be 1..=128 printable characters",
            ));
        }
        if value.is_null() {
            self.resource_acls.remove(trimmed);
            return Ok(());
        }
        if !self.resource_acls.contains_key(trimmed)
            && self.resource_acls.len() >= MAX_OPEN_ACCESS_RESOURCE_ACLS
        {
            return Err(GuardrailError::invalid_argument(
                "resource_acls",
                "maximum resource ACL entries (512) reached",
            ));
        }
        let normalized = match value {
            Value::String(ref s) => Value::String(normalize_open_access_policy(s, true)?),
            other => other,
        };
        self.resource_acls.insert(trimmed.to_string(), normalized);
        Ok(())
    }
}

#[derive(Debug, Serialize)]
struct PersistedOpenAccess<'a> {
    version: u32,
    #[serde(flatten)]
    config: &'a OpenAccessConfig,
}

fn parse_open_access_bytes(raw: &[u8]) -> Result<OpenAccessConfig, ConfigError> {
    let val: Value = crate::parse_json_utf8(raw)?;
    parse_open_access_value(&val)
}

pub(crate) fn parse_open_access_value(val: &Value) -> Result<OpenAccessConfig, ConfigError> {
    let obj = crate::JsonObj::from_value(val, false)
        .map_err(|e| ConfigError::ParseError(e.to_string()))?;
    let mut cfg = OpenAccessConfig::default();
    if let Ok(Some(v)) = obj.opt_bool("stdio_enabled") {
        cfg.stdio_enabled = v;
    }
    if let Ok(Some(v)) = obj.opt_bool("http_enabled") {
        cfg.http_enabled = v;
    }
    if let Ok(Some(p)) = obj.opt_u64("http_port")
        && let Ok(port) = u16::try_from(p)
        && port > 0
    {
        cfg.http_port = port;
    }
    if let Ok(Some(t)) = obj.opt_u64("timeout_sec")
        && let Ok(secs) = u32::try_from(t)
    {
        let _ = cfg.set_timeout_sec(secs);
    }
    if let Ok(Some(p)) = obj.opt_str("global_policy") {
        let _ = cfg.set_global_policy(&p);
    }
    if let Some(arr) = obj.get("http_lan_circles").and_then(Value::as_array) {
        let list = arr
            .iter()
            .filter_map(Value::as_str)
            .map(String::from)
            .collect();
        let _ = cfg.set_http_lan_circles(list);
    }
    if let Some(arr) = obj.get("disabled_capabilities").and_then(Value::as_array) {
        let list = arr
            .iter()
            .filter_map(Value::as_str)
            .map(String::from)
            .collect();
        let _ = cfg.set_disabled_capabilities(list);
    }
    if let Some(map) = obj.get("resource_acls").and_then(Value::as_object) {
        for (k, v) in map.iter().take(MAX_OPEN_ACCESS_RESOURCE_ACLS) {
            let _ = cfg.set_resource_acl(k, v.clone());
        }
    }
    Ok(cfg)
}

fn is_valid_open_access_bytes(raw: &[u8]) -> bool {
    parse_open_access_bytes(raw).is_ok()
}

/// Atomically persist `open-access.json` (`0600` + CSPRNG temp + `fsync` + `.bak`).
pub fn save_open_access_atomic(path: &Path, cfg: &OpenAccessConfig) -> Result<(), ConfigError> {
    let body = crate::to_pretty_json_string(&PersistedOpenAccess {
        version: 1,
        config: cfg,
    })?;
    write_atomic_restricted_file_checked(path, body.as_bytes(), is_valid_open_access_bytes)
}

/// Load `open-access.json` with RSI #09 `.bak` recovery.
pub fn load_open_access_with_recovery(
    path: &Path,
) -> Result<(OpenAccessConfig, LoadRecoveryMeta), ConfigError> {
    crate::config::persistence::load_file_with_bak_recovery(
        path,
        "primary open-access file missing",
        OpenAccessConfig::default,
        |p| {
            let raw = read_regular_file_nofollow(p)?;
            Ok((parse_open_access_bytes(&raw)?, 0))
        },
    )
}
