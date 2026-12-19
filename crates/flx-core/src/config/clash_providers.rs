//! Clash/Mihomo `dialer-proxy` chain cycle validation and `proxy-providers` / `rule-providers`
//! declarations with strict anti-traversal path confinement.

use std::fs;
use std::io::{Error, ErrorKind};
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::config::ConfigError;
pub use crate::config::clash_dialer::{
    DialerProxyChain, MAX_DIALER_CHAIN_HOPS, resolve_dialer_via_hops, validate_dialer_proxy_chains,
    validate_dialer_proxy_chains_checked, validate_dialer_proxy_chains_strict,
    validate_dialer_proxy_chains_with_groups,
};
pub use crate::config::clash_rules::{
    clash_rule_to_route_rule, parse_clash_rule_line, parse_rule_provider_payload,
};

/// Maximum permitted provider relative path length.
pub const MAX_PROVIDER_PATH_LEN: usize = 256;
/// Maximum rules imported from a single `rule-providers` payload (OOM guard).
pub const MAX_RULE_PROVIDER_RULES: usize = 32_768;

/// Source type of a Clash `proxy-providers` or `rule-providers` entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProviderSourceType {
    Http,
    File,
}

impl ProviderSourceType {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "http" | "https" => Some(Self::Http),
            "file" => Some(Self::File),
            _ => None,
        }
    }
}

/// Behavior mode of a Clash `rule-providers` entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RuleProviderBehavior {
    Domain,
    IpCidr,
    Classical,
}

impl RuleProviderBehavior {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "domain" => Some(Self::Domain),
            "ipcidr" | "ip-cidr" | "ip_cidr" => Some(Self::IpCidr),
            "classical" => Some(Self::Classical),
            _ => None,
        }
    }
}

/// Parsed `proxy-providers` declaration from Clash/Mihomo YAML.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClashProxyProvider {
    pub name: String,
    pub source_type: ProviderSourceType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    pub interval_secs: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub health_check_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub health_check_interval_secs: Option<u64>,
}

/// Parsed `rule-providers` declaration from Clash/Mihomo YAML.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClashRuleProvider {
    pub name: String,
    pub source_type: ProviderSourceType,
    pub behavior: RuleProviderBehavior,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    pub interval_secs: u64,
}

/// Strictly validate a relative provider cache/file path to defeat path traversal (`../`,
/// absolute paths, Windows drive letters, backslashes, NUL/control characters).
pub fn validate_provider_relative_path(raw: &str) -> Result<String, ConfigError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_PROVIDER_PATH_LEN {
        return Err(ConfigError::ParseError(
            "provider path must be 1..=256 bytes".into(),
        ));
    }
    if trimmed.chars().any(char::is_control)
        || trimmed.contains(['\\', '\0'])
        || trimmed.starts_with(['/', '~'])
    {
        return Err(ConfigError::ParseError(format!(
            "unsafe provider path rejected: '{trimmed}'"
        )));
    }
    if trimmed.len() >= 2 && trimmed.as_bytes()[1] == b':' {
        return Err(ConfigError::ParseError(format!(
            "unsafe provider path (drive): '{trimmed}'"
        )));
    }
    let normalized_input = trimmed.strip_prefix("./").unwrap_or(trimmed);
    let mut clean_parts: Vec<String> = Vec::new();
    for comp in Path::new(normalized_input).components() {
        match comp {
            Component::Normal(seg) => {
                let s = seg.to_string_lossy();
                if s.is_empty() || s == "." || s == ".." || s.contains("..") {
                    return Err(ConfigError::ParseError(format!(
                        "unsafe provider path traversal rejected: '{trimmed}'"
                    )));
                }
                clean_parts.push(s.into_owned());
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(ConfigError::ParseError(format!(
                    "unsafe provider path traversal rejected: '{trimmed}'"
                )));
            }
        }
    }
    if clean_parts.is_empty() {
        return Err(ConfigError::ParseError(format!(
            "provider path resolves to empty path: '{trimmed}'"
        )));
    }
    Ok(clean_parts.join("/"))
}

fn symlink_denied(msg: String) -> ConfigError {
    ConfigError::Io(Error::new(ErrorKind::PermissionDenied, msg))
}

/// Join a validated relative provider path inside `sandbox_root`, refusing traversal escapes
/// and intermediate or leaf symlinks beneath `sandbox_root`.
pub fn resolve_confined_provider_path(
    sandbox_root: &Path,
    raw_rel: &str,
) -> Result<PathBuf, ConfigError> {
    let safe_rel = validate_provider_relative_path(raw_rel)?;
    let canon_root = fs::canonicalize(sandbox_root).ok();
    let mut cur = sandbox_root.to_path_buf();
    for comp in Path::new(&safe_rel).components() {
        cur.push(comp);
        match fs::symlink_metadata(&cur) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err(symlink_denied(format!(
                        "symlink component: {}",
                        cur.display()
                    )));
                }
                if let Some(ref root) = canon_root
                    && !fs::canonicalize(&cur)?.starts_with(root)
                {
                    return Err(symlink_denied(format!(
                        "escapes sandbox: {}",
                        cur.display()
                    )));
                }
            }
            Err(e) if e.kind() == ErrorKind::NotFound => break,
            Err(e) => return Err(ConfigError::Io(e)),
        }
    }
    Ok(sandbox_root.join(safe_rel))
}

/// Create missing parent directories beneath `sandbox_root` component-by-component while
/// verifying no intermediate or leaf symlink escapes `sandbox_root`.
pub fn ensure_confined_provider_parent_dirs(
    sandbox_root: &Path,
    raw_rel: &str,
) -> Result<PathBuf, ConfigError> {
    let target = resolve_confined_provider_path(sandbox_root, raw_rel)?;
    let safe_rel = validate_provider_relative_path(raw_rel)?;
    fs::create_dir_all(sandbox_root)?;
    let canon_root = fs::canonicalize(sandbox_root)?;
    if let Some(rel_parent) = Path::new(&safe_rel).parent() {
        let mut cur = sandbox_root.to_path_buf();
        for comp in rel_parent.components() {
            cur.push(comp);
            match fs::symlink_metadata(&cur) {
                Ok(m) if m.file_type().is_symlink() || !m.file_type().is_dir() => {
                    return Err(symlink_denied(format!(
                        "non-dir/symlink: {}",
                        cur.display()
                    )));
                }
                Ok(_) => {}
                Err(e) if e.kind() == ErrorKind::NotFound => fs::create_dir(&cur)?,
                Err(e) => return Err(ConfigError::Io(e)),
            }
            if !fs::canonicalize(&cur)?.starts_with(&canon_root) {
                return Err(symlink_denied(format!(
                    "parent escapes root: {}",
                    cur.display()
                )));
            }
        }
    }
    Ok(target)
}
