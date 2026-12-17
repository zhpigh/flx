use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::config::clash_providers::clash_rule_to_route_rule;
use crate::config::legacy::{ImportReport, MAX_IMPORT_PAYLOAD_BYTES, detect_legacy_warnings};
use crate::config::{
    ConfigError, OutboundNode, OutboundProtocol, strip_reserved_transport_options,
};
use crate::routing::RouteRule;
use crate::subscription::guard::has_control_char;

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
                if let Some(node) = parse_proxy_line(cleaned)? {
                    nodes.push(node);
                }
            }
            Section::ProxyGroup => {
                if let Some(group) = parse_proxy_group_line(cleaned) {
                    proxy_groups.push(group);
                }
            }
            Section::Rule => {
                if let Some(rule) = parse_rule_line(cleaned) {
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
        ..Default::default()
    })
}

fn parse_proxy_line(line: &str) -> Result<Option<OutboundNode>, ConfigError> {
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

    let mut protocol = map_surge_protocol(&kind).ok_or_else(|| {
        ConfigError::ParseError(format!(
            "unsupported Surge/Shadowrocket proxy type '{kind}'"
        ))
    })?;

    if fields.len() < 3 {
        return Err(ConfigError::ParseError(format!(
            "proxy '{name}' missing server or port"
        )));
    }
    let server = fields[1].trim().to_string();
    if has_control_char(&name) || has_control_char(&server) {
        return Err(ConfigError::ParseError(format!(
            "proxy '{name}' contains forbidden control characters"
        )));
    }
    let port = fields[2]
        .trim()
        .parse::<u16>()
        .ok()
        .filter(|&p| p > 0)
        .ok_or_else(|| ConfigError::ParseError(format!("invalid port for proxy '{name}'")))?;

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

fn parse_proxy_group_line(line: &str) -> Option<SurgeProxyGroup> {
    let (name_raw, rhs_raw) = line.split_once('=')?;
    let name = name_raw.trim().to_string();
    let fields = split_csv_respecting_quotes(rhs_raw);
    if name.is_empty() || fields.is_empty() {
        return None;
    }
    let strategy = fields[0].trim().to_ascii_lowercase();
    let mut members = Vec::new();
    let mut options = BTreeMap::new();
    for field in fields.into_iter().skip(1) {
        let t = field.trim();
        if t.is_empty() {
            continue;
        }
        if let Some((k, v)) = t.split_once('=') {
            options.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        } else {
            members.push(t.to_string());
        }
    }
    Some(SurgeProxyGroup {
        name,
        strategy,
        members,
        options,
    })
}

fn parse_rule_line(line: &str) -> Option<SurgeRule> {
    let fields = split_csv_respecting_quotes(line);
    if fields.len() < 2 {
        return None;
    }
    let rule_type = fields[0].trim().to_ascii_uppercase();
    let (pattern, target_idx) = if matches!(rule_type.as_str(), "FINAL" | "MATCH") {
        (None, 1)
    } else if fields.len() >= 3 {
        (Some(fields[1].trim().to_string()), 2)
    } else {
        return None;
    };
    let target = fields[target_idx].trim().to_string();
    let modifiers = fields
        .into_iter()
        .skip(target_idx + 1)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    Some(SurgeRule {
        rule_type,
        pattern,
        target,
        modifiers,
    })
}

fn map_surge_protocol(kind: &str) -> Option<OutboundProtocol> {
    match kind {
        "ss" | "shadowsocks" | "custom" => Some(OutboundProtocol::Shadowsocks),
        "ss2022" | "shadowsocks2022" => Some(OutboundProtocol::Shadowsocks2022),
        "vmess" => Some(OutboundProtocol::Vmess),
        "vless" => Some(OutboundProtocol::Vless),
        "anytls" => Some(OutboundProtocol::AnyTls),
        "trojan" => Some(OutboundProtocol::Trojan),
        "hysteria2" | "hy2" => Some(OutboundProtocol::Hysteria2),
        "tuic" => Some(OutboundProtocol::Tuic),
        "wireguard" | "wg" => Some(OutboundProtocol::WireGuard),
        "http" | "https" => Some(OutboundProtocol::HttpConnect),
        "socks5" | "socks5-tls" => Some(OutboundProtocol::Socks5),
        "snell" => Some(OutboundProtocol::Snell),
        "ssh" => Some(OutboundProtocol::Ssh),
        "l2tp" | "l2tp-ipsec" | "l2tp_ipsec" => Some(OutboundProtocol::L2tpIpsec),
        "pptp" => Some(OutboundProtocol::Pptp),
        "softether" => Some(OutboundProtocol::SoftEther),
        _ => None,
    }
}

fn is_secret_key(key: &str) -> bool {
    matches!(
        key,
        "password" | "username" | "uuid" | "psk" | "private-key" | "private_key" | "token"
    )
}

fn strip_surge_comment(line: &str) -> &str {
    let mut in_quotes = false;
    let mut prev_ch: Option<char> = None;
    let mut slash_start_idx: Option<usize> = None;
    for (idx, ch) in line.char_indices() {
        if ch == '"' {
            in_quotes = !in_quotes;
            slash_start_idx = None;
            prev_ch = Some(ch);
            continue;
        }
        if !in_quotes {
            if ch == '#' || ch == ';' {
                return &line[..idx];
            }
            if ch == '/' {
                if let Some(start) = slash_start_idx {
                    return &line[..start];
                }
                // Only treat `//` as a comment at start-of-line or after whitespace (never `http://`).
                if prev_ch.is_none_or(char::is_whitespace) {
                    slash_start_idx = Some(idx);
                } else {
                    slash_start_idx = None;
                }
            } else {
                slash_start_idx = None;
            }
        }
        prev_ch = Some(ch);
    }
    line
}

fn split_csv_respecting_quotes(input: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    for ch in input.chars() {
        match ch {
            '"' => in_quotes = !in_quotes,
            ',' if !in_quotes => out.push(std::mem::take(&mut cur)),
            _ => cur.push(ch),
        }
    }
    if !cur.trim().is_empty() || !out.is_empty() {
        out.push(cur);
    }
    out
}
