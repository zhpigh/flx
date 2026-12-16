//! Clash/Mihomo `dialer-proxy` chain cycle validation and `proxy-providers` / `rule-providers`
//! declarations with strict anti-traversal path confinement.

use std::collections::{BTreeMap, HashMap};
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

pub use crate::config::clash_rules::{
    clash_rule_to_route_rule, parse_clash_rule_line, parse_rule_provider_payload,
};
use crate::config::{ConfigError, OutboundNode};

/// Maximum permitted hops in a `dialer-proxy` proxy chain before rejecting as excessive.
pub const MAX_DIALER_CHAIN_HOPS: usize = 8;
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

/// Validated `dialer-proxy` hop chain resolved from Clash `proxies:` entries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DialerProxyChain {
    pub node_name: String,
    pub hops: Vec<String>,
}

/// Validate `dialer-proxy` links across all parsed nodes and reject self-loops,
/// multi-hop cycles (`A -> B -> A`, `A -> B -> C -> A`), or chains deeper than `MAX_DIALER_CHAIN_HOPS`.
pub fn validate_dialer_proxy_chains(
    nodes: &[OutboundNode],
) -> Result<Vec<DialerProxyChain>, ConfigError> {
    let mut next_hop: HashMap<&str, &str> = HashMap::new();
    for node in nodes {
        if let Some(dp) = node
            .transport_options
            .get("dialer_proxy")
            .or_else(|| node.transport_options.get("dialer-proxy"))
            .map(String::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            next_hop.insert(node.name.as_str(), dp);
        }
    }

    let mut chains = Vec::new();
    for node in nodes {
        let Some(&first_hop) = next_hop.get(node.name.as_str()) else {
            continue;
        };
        let mut hops = Vec::new();
        let mut visited: Vec<&str> = vec![node.name.as_str()];
        let mut cur = first_hop;
        loop {
            if visited.contains(&cur) {
                visited.push(cur);
                return Err(ConfigError::ParseError(format!(
                    "dialer-proxy cycle detected: {}",
                    visited.join(" -> ")
                )));
            }
            if hops.len() >= MAX_DIALER_CHAIN_HOPS {
                return Err(ConfigError::ParseError(format!(
                    "dialer-proxy chain for '{}' exceeds max hops ({MAX_DIALER_CHAIN_HOPS})",
                    node.name
                )));
            }
            hops.push(cur.to_string());
            visited.push(cur);
            match next_hop.get(cur) {
                Some(&nxt) => cur = nxt,
                None => break,
            }
        }
        chains.push(DialerProxyChain {
            node_name: node.name.clone(),
            hops,
        });
    }
    Ok(chains)
}

/// Strictly validate a relative provider cache/file path to defeat path traversal (`../`,
/// absolute paths, Windows drive letters, backslashes, NUL/control characters).
pub fn validate_provider_relative_path(raw: &str) -> Result<String, ConfigError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_PROVIDER_PATH_LEN {
        return Err(ConfigError::ParseError(
            "provider path must be 1..=256 bytes".to_string(),
        ));
    }
    if trimmed.chars().any(char::is_control)
        || trimmed.contains('\\')
        || trimmed.contains('\0')
        || trimmed.starts_with('/')
        || trimmed.starts_with('~')
    {
        return Err(ConfigError::ParseError(format!(
            "unsafe provider path rejected (absolute/control/backslash): '{trimmed}'"
        )));
    }
    if trimmed.len() >= 2 && trimmed.as_bytes()[1] == b':' {
        return Err(ConfigError::ParseError(format!(
            "unsafe provider path rejected (drive prefix): '{trimmed}'"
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

/// Join a validated relative provider path inside `sandbox_root`, refusing traversal escapes.
pub fn resolve_confined_provider_path(
    sandbox_root: &Path,
    raw_rel: &str,
) -> Result<PathBuf, ConfigError> {
    let safe_rel = validate_provider_relative_path(raw_rel)?;
    Ok(sandbox_root.join(safe_rel))
}

pub(crate) fn build_proxy_provider(
    name: String,
    map: &BTreeMap<String, String>,
) -> Result<ClashProxyProvider, ConfigError> {
    let source_type = map
        .get("type")
        .and_then(|s| ProviderSourceType::parse(s))
        .ok_or_else(|| {
            ConfigError::ParseError(format!(
                "proxy-provider '{name}' has invalid or missing type"
            ))
        })?;
    let path = match map.get("path") {
        Some(raw_p) if !raw_p.trim().is_empty() => Some(validate_provider_relative_path(raw_p)?),
        _ => None,
    };
    let url = map
        .get("url")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let interval_secs = map
        .get("interval")
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(3600);
    let health_check_url = map
        .get("health-check.url")
        .or_else(|| map.get("health_check.url"))
        .cloned();
    let health_check_interval_secs = map
        .get("health-check.interval")
        .or_else(|| map.get("health_check.interval"))
        .and_then(|s| s.parse::<u64>().ok());
    Ok(ClashProxyProvider {
        name,
        source_type,
        url,
        path,
        interval_secs,
        health_check_url,
        health_check_interval_secs,
    })
}

pub(crate) fn build_rule_provider(
    name: String,
    map: &BTreeMap<String, String>,
) -> Result<ClashRuleProvider, ConfigError> {
    let source_type = map
        .get("type")
        .and_then(|s| ProviderSourceType::parse(s))
        .ok_or_else(|| {
            ConfigError::ParseError(format!(
                "rule-provider '{name}' has invalid or missing type"
            ))
        })?;
    let behavior = map
        .get("behavior")
        .and_then(|s| RuleProviderBehavior::parse(s))
        .ok_or_else(|| {
            ConfigError::ParseError(format!(
                "rule-provider '{name}' has invalid or missing behavior"
            ))
        })?;
    let path = match map.get("path") {
        Some(raw_p) if !raw_p.trim().is_empty() => Some(validate_provider_relative_path(raw_p)?),
        _ => None,
    };
    let url = map
        .get("url")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let interval_secs = map
        .get("interval")
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(86_400);
    Ok(ClashRuleProvider {
        name,
        source_type,
        behavior,
        url,
        path,
        interval_secs,
    })
}
