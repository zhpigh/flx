//! Clash/Mihomo `dialer-proxy` chain cycle validation and `proxy-providers` / `rule-providers`
//! declarations with strict anti-traversal path confinement.

use crate::vec_map::VecMap;
use std::fs;
use std::io::{Error, ErrorKind};
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

pub use crate::config::clash_rules::{
    clash_rule_to_route_rule, parse_clash_rule_line, parse_rule_provider_payload,
};
use crate::config::surge::SurgeProxyGroup;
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
/// multi-hop cycles, duplicate names, or chains deeper than `MAX_DIALER_CHAIN_HOPS`.
pub fn validate_dialer_proxy_chains(
    nodes: &[OutboundNode],
) -> Result<Vec<DialerProxyChain>, ConfigError> {
    validate_dialer_proxy_chains_with_groups(nodes, &[])
}

/// Validate `dialer-proxy` and `proxy-groups` dependency graph for direct/indirect cycles,
/// duplicate proxy/group names, and chains deeper than `MAX_DIALER_CHAIN_HOPS`.
pub fn validate_dialer_proxy_chains_with_groups(
    nodes: &[OutboundNode],
    groups: &[SurgeProxyGroup],
) -> Result<Vec<DialerProxyChain>, ConfigError> {
    let mut seen_names: Vec<&str> = Vec::new();
    let mut next_hop: VecMap<&str, &str> = VecMap::new();
    let mut edges: VecMap<&str, Vec<&str>> = VecMap::new();

    for node in nodes {
        let name = node.name.trim();
        if seen_names.contains(&name) {
            return Err(ConfigError::ParseError(format!(
                "duplicate proxy or group name detected: '{name}'"
            )));
        }
        seen_names.push(name);
        if let Some(dp) = node
            .transport_options
            .get("dialer_proxy")
            .or_else(|| node.transport_options.get("dialer-proxy"))
            .map(String::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            next_hop.insert(name, dp);
            edges.entry(name).or_default().push(dp);
        }
    }
    for group in groups {
        let gname = group.name.trim();
        if seen_names.contains(&gname) {
            return Err(ConfigError::ParseError(format!(
                "duplicate proxy or group name detected: '{gname}'"
            )));
        }
        seen_names.push(gname);
        let members: Vec<&str> = group
            .members
            .iter()
            .map(|m| m.trim())
            .filter(|m| !m.is_empty())
            .collect();
        edges.entry(gname).or_default().extend(members);
    }

    let mut stack: Vec<&str> = Vec::new();
    for &start in edges.keys() {
        stack.clear();
        stack.push(start);
        dfs_check_cycle_and_depth(start, &edges, &mut stack)?;
    }

    let mut chains = Vec::new();
    for node in nodes {
        let name = node.name.trim();
        let Some(&first_hop) = next_hop.get(name) else {
            continue;
        };
        let mut hops = Vec::new();
        let mut cur = first_hop;
        loop {
            hops.push(cur.to_string());
            match next_hop.get(cur) {
                Some(&nxt) => cur = nxt,
                None => break,
            }
        }
        chains.push(DialerProxyChain {
            node_name: name.to_string(),
            hops,
        });
    }
    Ok(chains)
}

fn dfs_check_cycle_and_depth<'a>(
    cur: &'a str,
    edges: &VecMap<&'a str, Vec<&'a str>>,
    stack: &mut Vec<&'a str>,
) -> Result<(), ConfigError> {
    let Some(neighbors) = edges.get(cur) else {
        return Ok(());
    };
    for &nxt in neighbors {
        if stack.contains(&nxt) {
            stack.push(nxt);
            return Err(ConfigError::ParseError(format!(
                "dialer-proxy cycle detected: {}",
                stack.join(" -> ")
            )));
        }
        if stack.len() > MAX_DIALER_CHAIN_HOPS {
            return Err(ConfigError::ParseError(format!(
                "dialer-proxy chain for '{}' exceeds max hops ({MAX_DIALER_CHAIN_HOPS})",
                stack[0]
            )));
        }
        stack.push(nxt);
        dfs_check_cycle_and_depth(nxt, edges, stack)?;
        stack.pop();
    }
    Ok(())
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
