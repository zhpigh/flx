#[path = "surge_lex.rs"]
mod lex;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use self::lex::{
    is_secret_key, map_surge_protocol, split_csv_respecting_quotes, strip_surge_comment,
};

use crate::config::clash_providers::clash_rule_to_route_rule;
use crate::config::legacy::{ImportReport, MAX_IMPORT_PAYLOAD_BYTES, detect_legacy_warnings};
use crate::config::{
    ConfigError, OutboundNode, OutboundProtocol, strip_reserved_transport_options,
};
use crate::routing::RouteRule;
use crate::subscription::guard::{
    MAX_SUBSCRIPTION_NODES, MAX_SUBSCRIPTION_RULES, has_control_char,
};
use crate::subscription::normalize::normalize_protocol_node;
use crate::subscription::warnings::{ImportWarning, ImportWarningCode, push_import_warning};

/// Parsed `[Proxy Group]` entry from a Shadowrocket / Surge `.conf` file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SurgeProxyGroup {
    pub name: String,
    pub strategy: String,
    pub members: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub options: BTreeMap<String, String>,
}

/// Parsed `[Rule]` entry from a Shadowrocket / Surge `.conf` file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SurgeRule {
    pub rule_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
    pub target: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modifiers: Vec<String>,
}

impl SurgeRule {
    /// Convert a Surge/Shadowrocket/Clash rule to a `flx-core` `RouteRule` when representable.
    pub fn to_route_rule(&self, id: String) -> Option<RouteRule> {
        clash_rule_to_route_rule(self, id)
    }

    /// Returns `true` when this rule specifies Clash's `no-resolve` modifier.
    pub fn is_no_resolve(&self) -> bool {
        self.modifiers
            .iter()
            .any(|m| m.eq_ignore_ascii_case("no-resolve"))
    }
}

/// Detect whether raw text looks like a Shadowrocket / Surge INI `.conf` payload.
pub fn is_surge_or_shadowrocket_conf(raw: &str) -> bool {
    let raw = raw.strip_prefix('\u{FEFF}').unwrap_or(raw);
    let mut has_general = false;
    for line in raw.lines() {
        let t = line.trim();
        match t.to_ascii_lowercase().as_str() {
            "[proxy]" | "[proxy group]" | "[rule]" => return true,
            "[general]" => has_general = true,
            _ => {}
        }
    }
    has_general && raw.to_ascii_lowercase().contains("[proxy]")
}

/// Lossless importer for Shadowrocket `.conf` and Surge `.conf` profiles.
/// Parses `[General]`, `[Proxy]`, `[Proxy Group]`, and `[Rule]` while stripping plaintext secrets.
pub fn parse_surge_conf(raw: &str) -> Result<ImportReport, ConfigError> {
    if raw.len() > MAX_IMPORT_PAYLOAD_BYTES {
        return Err(ConfigError::ParseError(
            "Surge/Shadowrocket config exceeds 1 MiB limit".to_string(),
        ));
    }
    let raw = raw.strip_prefix('\u{FEFF}').unwrap_or(raw);

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Section {
        None,
        General,
        Proxy,
        ProxyGroup,
        Rule,
        Other,
    }

    let (mut section, mut general, mut nodes, mut proxy_groups, mut rules) = (
        Section::None,
        BTreeMap::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
    );
    let (mut import_warnings, mut seen_proxies, mut skipped_nodes) = (Vec::new(), 0usize, 0usize);

    for line in raw.lines() {
        let cleaned = strip_surge_comment(line).trim();
        if cleaned.is_empty() {
            continue;
        }
        if let Some(sec) = cleaned.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            section = match sec.trim().to_ascii_lowercase().as_str() {
                "general" => Section::General,
                "proxy" => Section::Proxy,
                "proxy group" => Section::ProxyGroup,
                "rule" => Section::Rule,
                _ => Section::Other,
            };
            continue;
        }

        match section {
            Section::General => {
                if let Some((k, v)) = cleaned.split_once('=') {
                    let key = k.trim().to_string();
                    let val = v.trim().to_string();
                    if !key.is_empty() {
                        general.insert(key, val);
                    }
                }
            }
            Section::Proxy => {
                if seen_proxies >= MAX_SUBSCRIPTION_NODES {
                    return Err(ConfigError::ParseError(format!(
                        "Surge/Shadowrocket config exceeds maximum {MAX_SUBSCRIPTION_NODES} proxies"
                    )));
                }
                let idx = seen_proxies;
                seen_proxies += 1;
                match parse_proxy_line(cleaned, idx) {
                    Ok(Some(mut node)) => {
                        normalize_protocol_node(&mut node);
                        nodes.push(node);
                    }
                    Ok(None) => {}
                    Err(warn) => {
                        skipped_nodes += 1;
                        push_import_warning(&mut import_warnings, warn);
                    }
                }
            }
            Section::ProxyGroup => {
                if let Some(group) = parse_proxy_group_line(cleaned)? {
                    if proxy_groups.len() >= MAX_SUBSCRIPTION_NODES {
                        return Err(ConfigError::ParseError(format!(
                            "Surge/Shadowrocket config exceeds maximum {MAX_SUBSCRIPTION_NODES} proxy groups"
                        )));
                    }
                    proxy_groups.push(group);
                }
            }
            Section::Rule => {
                if let Some(rule) = parse_rule_line(cleaned)? {
                    if rules.len() >= MAX_SUBSCRIPTION_RULES {
                        return Err(ConfigError::ParseError(format!(
                            "Surge/Shadowrocket config exceeds maximum {MAX_SUBSCRIPTION_RULES} rules"
                        )));
                    }
                    rules.push(rule);
                }
            }
            Section::None | Section::Other => {}
        }
    }

    if nodes.is_empty() && proxy_groups.is_empty() && rules.is_empty() {
        return Err(ConfigError::ParseError(
            "no importable entries found in Shadowrocket/Surge config".to_string(),
        ));
    }

    let legacy_warnings = detect_legacy_warnings(&nodes);
    Ok(ImportReport {
        format: "surge_shadowrocket_conf".to_string(),
        nodes,
        general,
        proxy_groups,
        rules,
        wg_quick: None,
        legacy_warnings,
        import_warnings,
        skipped_nodes,
        ..Default::default()
    })
}

fn parse_proxy_line(line: &str, index: usize) -> Result<Option<OutboundNode>, ImportWarning> {
    let Some((name_raw, rhs_raw)) = line.split_once('=') else {
        return Ok(None);
    };
    let name = name_raw.trim().to_string();
    if name.is_empty() {
        return Ok(None);
    }

    let fields = split_csv_respecting_quotes(rhs_raw);
    if fields.is_empty() {
        return Ok(None);
    }
    let kind = fields[0].trim().to_ascii_lowercase();
    if matches!(kind.as_str(), "direct" | "reject" | "reject-tinygif") {
        return Ok(None);
    }

    let Some(mut protocol) = map_surge_protocol(&kind) else {
        return Err(ImportWarning::sanitized(
            ImportWarningCode::UnsupportedProtocol,
            index,
            Some(&name),
            "unsupported Surge/Shadowrocket proxy protocol",
        ));
    };

    if fields.len() < 3 {
        return Err(ImportWarning::sanitized(
            ImportWarningCode::MalformedNode,
            index,
            Some(&name),
            "Surge/Shadowrocket proxy missing server or port",
        ));
    }
    let server = fields[1].trim().to_string();
    if has_control_char(&name) || has_control_char(&server) {
        return Err(ImportWarning::sanitized(
            ImportWarningCode::ControlCharRejected,
            index,
            None,
            "Surge/Shadowrocket proxy contains forbidden control characters",
        ));
    }
    if server.is_empty() {
        return Err(ImportWarning::sanitized(
            ImportWarningCode::EmptyHost,
            index,
            Some(&name),
            "Surge/Shadowrocket proxy has empty server",
        ));
    }
    let Some(port) = fields[2].trim().parse::<u16>().ok().filter(|&p| p > 0) else {
        return Err(ImportWarning::sanitized(
            ImportWarningCode::InvalidPort,
            index,
            Some(&name),
            "Surge/Shadowrocket proxy has invalid port",
        ));
    };

    let mut opts = BTreeMap::new();
    let mut credential: Option<String> = None;

    if kind == "https" || kind == "socks5-tls" {
        opts.insert("tls".to_string(), "true".to_string());
    }

    for (idx, raw_field) in fields.iter().enumerate().skip(3) {
        let token = raw_field.trim();
        if token.is_empty() {
            continue;
        }
        if let Some((k, v)) = token.split_once('=') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim().trim_matches(['"', '\'']).to_string();
            if is_secret_key(&key) {
                if !val.is_empty() && (credential.is_none() || key == "password") {
                    credential = Some(val);
                }
                continue;
            }
            if key == "encrypt-method" || key == "method" {
                opts.insert("cipher".to_string(), val);
            } else {
                opts.insert(key, val);
            }
        } else if matches!(protocol, OutboundProtocol::Shadowsocks) && idx == 3 {
            // Positional cipher in Surge `ss, server, port, cipher, password`
            opts.insert("cipher".to_string(), token.to_string());
        } else if (matches!(protocol, OutboundProtocol::Shadowsocks) && idx == 4)
            || (matches!(
                protocol,
                OutboundProtocol::HttpConnect | OutboundProtocol::Socks5
            ) && idx >= 3)
        {
            credential = Some(token.trim_matches(['"', '\'']).to_string());
        }
    }

    if protocol == OutboundProtocol::Shadowsocks
        && opts.get("cipher").is_some_and(|c| c.starts_with("2022-"))
    {
        protocol = OutboundProtocol::Shadowsocks2022;
    }

    if protocol.is_legacy_weak_crypto() {
        opts.insert("legacy_weak_crypto".to_string(), "true".to_string());
        opts.insert(
            "recommended_upgrade".to_string(),
            "wireguard,vless,hysteria2".to_string(),
        );
    }

    strip_reserved_transport_options(&mut opts);
    Ok(Some(OutboundNode::new(
        name, protocol, server, port, credential, opts,
    )))
}

fn reject_ctrl(val: &str, ctx: &str) -> Result<(), ConfigError> {
    if has_control_char(val) {
        return Err(ConfigError::ParseError(format!(
            "{ctx} contains forbidden control characters"
        )));
    }
    Ok(())
}

fn parse_proxy_group_line(line: &str) -> Result<Option<SurgeProxyGroup>, ConfigError> {
    let Some((name_raw, rhs_raw)) = line.split_once('=') else {
        return Ok(None);
    };
    let name = name_raw.trim().to_string();
    let fields = split_csv_respecting_quotes(rhs_raw);
    if name.is_empty() || fields.is_empty() {
        return Ok(None);
    }
    let strategy = fields[0].trim().to_ascii_lowercase();
    reject_ctrl(&name, "Surge proxy group name")?;
    reject_ctrl(&strategy, "Surge proxy group strategy")?;
    let mut members = Vec::new();
    let mut options = BTreeMap::new();
    for field in fields.into_iter().skip(1) {
        let t = field.trim();
        if t.is_empty() {
            continue;
        }
        if let Some((k, v)) = t.split_once('=') {
            let (kk, vv) = (k.trim().to_ascii_lowercase(), v.trim().to_string());
            reject_ctrl(&kk, "Surge proxy group option key")?;
            reject_ctrl(&vv, "Surge proxy group option value")?;
            options.insert(kk, vv);
        } else {
            reject_ctrl(t, "Surge proxy group member")?;
            members.push(t.to_string());
        }
    }
    Ok(Some(SurgeProxyGroup {
        name,
        strategy,
        members,
        options,
    }))
}

fn parse_rule_line(line: &str) -> Result<Option<SurgeRule>, ConfigError> {
    let fields = split_csv_respecting_quotes(line);
    if fields.len() < 2 {
        return Ok(None);
    }
    let rule_type = fields[0].trim().to_ascii_uppercase();
    let (pattern, target_idx) = if matches!(rule_type.as_str(), "FINAL" | "MATCH") {
        (None, 1)
    } else if fields.len() >= 3 {
        (Some(fields[1].trim().to_string()), 2)
    } else {
        return Ok(None);
    };
    let target = fields[target_idx].trim().to_string();
    reject_ctrl(&rule_type, "Surge rule type")?;
    if let Some(ref pat) = pattern {
        reject_ctrl(pat, "Surge rule pattern")?;
    }
    reject_ctrl(&target, "Surge rule target")?;
    let mut modifiers = Vec::new();
    for raw_mod in fields.into_iter().skip(target_idx + 1) {
        let m = raw_mod.trim();
        if !m.is_empty() {
            reject_ctrl(m, "Surge rule modifier")?;
            modifiers.push(m.to_string());
        }
    }
    Ok(Some(SurgeRule {
        rule_type,
        pattern,
        target,
        modifiers,
    }))
}
