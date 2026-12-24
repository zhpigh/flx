use std::collections::BTreeMap;

use serde::{Deserialize, Serialize, Serializer};

use crate::config::clash_providers::{ClashProxyProvider, ClashRuleProvider, DialerProxyChain};
use crate::config::surge::{SurgeProxyGroup, SurgeRule};
use crate::config::wg_quick::WgQuickConfig;
use crate::config::{ConfigError, OutboundNode, OutboundProtocol};
use crate::subscription::warnings::ImportWarning;

/// Maximum config payload accepted by Wave 5 importers (1 MiB, prevents remote OOM under L-007).
pub const MAX_IMPORT_PAYLOAD_BYTES: usize = 1024 * 1024;

/// Explicit warning emitted whenever a legacy/weak-crypto protocol (`L2TP/IPsec`, `PPTP`, `SoftEther`)
/// is imported. Legacy configs are preserved for enterprise migration, NEVER silently treated as modern crypto.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LegacyWeakCryptoWarning {
    pub code: String,
    pub node_name: String,
    pub protocol: OutboundProtocol,
    pub severity: String,
    pub recommended_upgrades: Vec<String>,
    pub detail: String,
}

/// Rich lossless import report returned alongside imported `OutboundNode`s.
/// Serializes `nodes` through `OutboundNode::to_redacted_view()` so plaintext secrets never leak.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ImportReport {
    pub format: String,
    #[serde(serialize_with = "serialize_redacted_nodes")]
    pub nodes: Vec<OutboundNode>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub general: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub proxy_groups: Vec<SurgeProxyGroup>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<SurgeRule>,
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        serialize_with = "serialize_redacted_proxy_providers"
    )]
    pub proxy_providers: Vec<ClashProxyProvider>,
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        serialize_with = "serialize_redacted_rule_providers"
    )]
    pub rule_providers: Vec<ClashRuleProvider>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dialer_chains: Vec<DialerProxyChain>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wg_quick: Option<WgQuickConfig>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub legacy_warnings: Vec<LegacyWeakCryptoWarning>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub import_warnings: Vec<ImportWarning>,
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub skipped_nodes: usize,
}

fn is_zero_usize(v: &usize) -> bool {
    *v == 0
}

fn serialize_redacted_nodes<S: Serializer>(
    nodes: &[OutboundNode],
    serializer: S,
) -> Result<S::Ok, S::Error> {
    let views: Vec<_> = nodes.iter().map(OutboundNode::to_redacted_view).collect();
    views.serialize(serializer)
}

fn serialize_redacted_proxy_providers<S: Serializer>(
    providers: &[ClashProxyProvider],
    serializer: S,
) -> Result<S::Ok, S::Error> {
    let redacted: Vec<ClashProxyProvider> = providers
        .iter()
        .map(|p| {
            let mut copy = p.clone();
            if copy.url.is_some() {
                copy.url = Some("[REDACTED]".to_string());
            }
            copy
        })
        .collect();
    redacted.serialize(serializer)
}

fn serialize_redacted_rule_providers<S: Serializer>(
    providers: &[ClashRuleProvider],
    serializer: S,
) -> Result<S::Ok, S::Error> {
    let redacted: Vec<ClashRuleProvider> = providers
        .iter()
        .map(|p| {
            let mut copy = p.clone();
            if copy.url.is_some() {
                copy.url = Some("[REDACTED]".to_string());
            }
            copy
        })
        .collect();
    redacted.serialize(serializer)
}

/// Inspect a list of imported nodes and produce explicit `LegacyWeakCryptoWarning` entries
/// for every `L2TP/IPsec`, `PPTP`, or `SoftEther` node.
pub fn detect_legacy_warnings(nodes: &[OutboundNode]) -> Vec<LegacyWeakCryptoWarning> {
    let mut warnings = Vec::new();
    for node in nodes {
        if !node.protocol.is_legacy_weak_crypto() {
            continue;
        }
        let detail = match node.protocol {
            OutboundProtocol::Pptp => {
                "PPTP uses MS-CHAPv2/MPPE which is cryptographically broken; migrate to WireGuard, VLESS, or Hysteria2"
            }
            OutboundProtocol::L2tpIpsec => {
                "L2TP/IPsec relies on legacy IKEv1/PSK framing prone to weak ciphers and NAT breakage; upgrade to WireGuard, VLESS, or Hysteria2"
            }
            OutboundProtocol::SoftEther => {
                "SoftEther legacy SSL-VPN descriptor detected; verify TLS 1.3 cipher policy and prefer migrating to WireGuard, VLESS, or Hysteria2"
            }
            _ => continue,
        };
        warnings.push(LegacyWeakCryptoWarning {
            code: "LegacyWeakCryptoWarning".to_string(),
            node_name: node.name.clone(),
            protocol: node.protocol,
            severity: "warning".to_string(),
            recommended_upgrades: vec![
                "wireguard".to_string(),
                "vless".to_string(),
                "hysteria2".to_string(),
            ],
            detail: detail.to_string(),
        });
    }
    warnings
}

/// Format a concise diagnostic summary for legacy weak-crypto warnings (for two-layer envelope `diagnostic`).
pub fn format_legacy_warning_diagnostic(warnings: &[LegacyWeakCryptoWarning]) -> Option<String> {
    if warnings.is_empty() {
        return None;
    }
    let summary: Vec<String> = warnings
        .iter()
        .map(|w| {
            format!(
                "LegacyWeakCryptoWarning({}: {} -> upgrade to WireGuard/VLESS/Hysteria2)",
                w.node_name,
                w.protocol.as_str()
            )
        })
        .collect();
    Some(summary.join("; "))
}

/// Parse standalone legacy enterprise VPN descriptors (`[L2TP]`, `[PPTP]`, `[SoftEther]`).
/// Strips plaintext secrets (`password`, `psk`, `shared_secret`, `ipsec_psk`) into `credential_ref`.
pub fn parse_legacy_vpn_descriptor(raw: &str) -> Result<ImportReport, ConfigError> {
    if raw.len() > MAX_IMPORT_PAYLOAD_BYTES {
        return Err(ConfigError::ParseError(
            "legacy VPN descriptor exceeds 1 MiB limit".to_string(),
        ));
    }

    let mut current_proto: Option<OutboundProtocol> = None;
    let mut current_map: BTreeMap<String, String> = BTreeMap::new();
    let mut nodes = Vec::new();

    for line in raw.lines() {
        let trimmed = strip_comment(line).trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(section) = trimmed.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            if let Some(proto) = current_proto.take() {
                nodes.push(build_legacy_node(proto, &mut current_map)?);
                current_map.clear();
            }
            current_proto = parse_legacy_section_header(section);
            continue;
        }
        if current_proto.is_some()
            && let Some((k, v)) = trimmed.split_once('=').or_else(|| trimmed.split_once(':'))
        {
            let key = k.trim().to_ascii_lowercase().replace('-', "_");
            let val = v.trim().trim_matches(['"', '\'']).to_string();
            if !key.is_empty() && !val.is_empty() {
                current_map.insert(key, val);
            }
        }
    }

    if let Some(proto) = current_proto.take() {
        nodes.push(build_legacy_node(proto, &mut current_map)?);
    }

    if nodes.is_empty() {
        return Err(ConfigError::ParseError(
            "no legacy VPN descriptor sections found".to_string(),
        ));
    }

    let legacy_warnings = detect_legacy_warnings(&nodes);
    Ok(ImportReport {
        format: "legacy_vpn_descriptor".to_string(),
        nodes,
        legacy_warnings,
        ..Default::default()
    })
}

pub(crate) fn is_legacy_vpn_descriptor(raw: &str) -> bool {
    raw.lines().any(|line| {
        let t = line.trim();
        t.starts_with('[')
            && t.ends_with(']')
            && parse_legacy_section_header(&t[1..t.len() - 1]).is_some()
    })
}

fn parse_legacy_section_header(header: &str) -> Option<OutboundProtocol> {
    match header.trim().to_ascii_lowercase().as_str() {
        "l2tp" | "l2tp/ipsec" | "l2tp_ipsec" | "l2tp-ipsec" => Some(OutboundProtocol::L2tpIpsec),
        "pptp" => Some(OutboundProtocol::Pptp),
        "softether" | "softether_vpn" | "softether-vpn" => Some(OutboundProtocol::SoftEther),
        _ => None,
    }
}

fn build_legacy_node(
    protocol: OutboundProtocol,
    map: &mut BTreeMap<String, String>,
) -> Result<OutboundNode, ConfigError> {
    let default_port = match protocol {
        OutboundProtocol::L2tpIpsec => 1701,
        OutboundProtocol::Pptp => 1723,
        OutboundProtocol::SoftEther => 443,
        _ => 443,
    };
    let server = map
        .remove("server")
        .or_else(|| map.remove("host"))
        .or_else(|| map.remove("remote"))
        .ok_or_else(|| {
            ConfigError::ParseError("legacy VPN descriptor missing server".to_string())
        })?;
    let port = match map.remove("port") {
        Some(raw) => raw
            .parse::<u16>()
            .map_err(|_| ConfigError::ParseError(format!("invalid legacy VPN port: {raw}")))?,
        None => default_port,
    };
    let name = map
        .remove("name")
        .unwrap_or_else(|| format!("{}-{server}", protocol.as_str()));

    let mut has_secret = false;
    for secret_key in ["password", "psk", "shared_secret", "ipsec_psk", "secret"] {
        if map.remove(secret_key).is_some() {
            has_secret = true;
        }
    }
    map.insert("legacy_weak_crypto".to_string(), "true".to_string());
    map.insert(
        "recommended_upgrade".to_string(),
        "wireguard,vless,hysteria2".to_string(),
    );

    Ok(OutboundNode::new(
        name,
        protocol,
        server,
        port,
        has_secret.then(|| "legacy_vpn_credential".to_string()),
        std::mem::take(map),
    ))
}

fn strip_comment(line: &str) -> &str {
    for (idx, ch) in line.char_indices() {
        if ch == '#' || ch == ';' {
            return &line[..idx];
        }
    }
    line
}
