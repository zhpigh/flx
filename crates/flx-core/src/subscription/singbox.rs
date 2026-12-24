//! Sing-box JSON subscription & config importer (`outbounds` + `route.rules` + `route.final`).
//!
//! Supports `vless`, `vmess`, `trojan`, `shadowsocks`/`ss2022`, `hysteria2`, `tuic`,
//! `wireguard`, `anytls`, `socks`, `http`, `masque`, `snell`, plus `selector`/`urltest`
//! proxy groups and `route.rules` mapped into `SurgeRule` / `RouteRule`.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use crate::config::import::{map_protocol_name, set_opt};
use crate::config::legacy::{ImportReport, detect_legacy_warnings};
use crate::config::surge::SurgeProxyGroup;
use crate::config::{
    ConfigError, OutboundNode, OutboundProtocol, strip_reserved_transport_options,
};
use crate::subscription::guard::{MAX_SUBSCRIPTION_NODES, has_control_char};
use crate::subscription::normalize::normalize_protocol_node;
use crate::subscription::singbox_opts::{
    extract_credential, extract_protocol_options, extract_tls_options, extract_transport_options,
};
use crate::subscription::singbox_rules::parse_singbox_route_rules;
use crate::subscription::warnings::{ImportWarning, ImportWarningCode, push_import_warning};

/// Parse a Sing-box JSON document (`{"outbounds": [...], "route": {"rules": [...]}}` or bare array).
#[inline(never)]
pub fn parse_singbox_json_report(text: &str) -> Result<ImportReport, ConfigError> {
    let root: Value = crate::parse_strict_json_str(text)?;
    parse_singbox_json_value(&root)
}

/// Parse an already-parsed strict JSON `Value` as Sing-box JSON.
#[inline(never)]
pub fn parse_singbox_json_value(root: &Value) -> Result<ImportReport, ConfigError> {
    let arr = if let Some(outbounds) = root.get("outbounds").and_then(Value::as_array) {
        outbounds
    } else if let Some(arr) = root.as_array() {
        arr
    } else {
        return Err(ConfigError::ParseError(
            "sing-box JSON missing 'outbounds' array".to_string(),
        ));
    };

    let (mut nodes, mut proxy_groups, mut import_warnings) = (Vec::new(), Vec::new(), Vec::new());
    let (mut seen_nodes, mut skipped_nodes) = (0usize, 0usize);
    for (idx, item) in arr.iter().enumerate() {
        let Some(obj) = item.as_object() else {
            skipped_nodes += 1;
            push_import_warning(
                &mut import_warnings,
                ImportWarning::sanitized(
                    ImportWarningCode::MalformedNode,
                    idx,
                    None,
                    "sing-box outbound entry is not a JSON object",
                ),
            );
            continue;
        };
        let kind = obj
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if matches!(kind.as_str(), "selector" | "urltest") {
            if let Some(grp) = parse_singbox_group(obj, &kind)? {
                proxy_groups.push(grp);
            }
            continue;
        }
        if matches!(kind.as_str(), "direct" | "block" | "reject" | "dns") {
            continue;
        }
        seen_nodes += 1;
        if seen_nodes > MAX_SUBSCRIPTION_NODES {
            return Err(ConfigError::ParseError(format!(
                "sing-box JSON exceeds maximum {MAX_SUBSCRIPTION_NODES} outbounds"
            )));
        }
        let Some(protocol) = map_protocol_name(&kind) else {
            skipped_nodes += 1;
            let raw_tag = obj.get("tag").and_then(Value::as_str);
            push_import_warning(
                &mut import_warnings,
                ImportWarning::sanitized(
                    ImportWarningCode::UnsupportedProtocol,
                    idx,
                    raw_tag,
                    "unsupported sing-box outbound type",
                ),
            );
            continue;
        };
        match parse_singbox_outbound(obj, protocol, idx) {
            Ok(mut node) => {
                normalize_protocol_node(&mut node);
                nodes.push(node);
            }
            Err(warn) => {
                skipped_nodes += 1;
                push_import_warning(&mut import_warnings, warn);
            }
        }
    }

    let rules = parse_singbox_route_rules(root)?;
    if nodes.is_empty() {
        return Err(ConfigError::ParseError(
            "no importable outbound nodes found in sing-box JSON".to_string(),
        ));
    }

    let legacy_warnings = detect_legacy_warnings(&nodes);
    Ok(ImportReport {
        format: "singbox_json".to_string(),
        nodes,
        proxy_groups,
        rules,
        legacy_warnings,
        import_warnings,
        skipped_nodes,
        ..Default::default()
    })
}

fn parse_singbox_group(
    obj: &Map<String, Value>,
    strategy: &str,
) -> Result<Option<SurgeProxyGroup>, ConfigError> {
    let Some(name_raw) = obj.get("tag").and_then(Value::as_str) else {
        return Ok(None);
    };
    let name = name_raw.trim();
    if name.is_empty() {
        return Ok(None);
    }
    if has_control_char(name) {
        return Err(ConfigError::ParseError(
            "sing-box group tag contains forbidden control characters".to_string(),
        ));
    }
    let mut members = Vec::new();
    if let Some(arr) = obj.get("outbounds").and_then(Value::as_array) {
        for raw_m in arr.iter().filter_map(Value::as_str) {
            let m = raw_m.trim();
            if m.is_empty() {
                continue;
            }
            if has_control_char(m) {
                return Err(ConfigError::ParseError(
                    "sing-box group outbound member contains forbidden control characters"
                        .to_string(),
                ));
            }
            members.push(m.to_string());
        }
    }
    let mut options = BTreeMap::new();
    for key in ["url", "interval", "default"] {
        if let Some(val) = obj.get(key).and_then(Value::as_str) {
            if has_control_char(val) {
                return Err(ConfigError::ParseError(format!(
                    "sing-box group option '{key}' contains forbidden control characters"
                )));
            }
            set_opt(&mut options, key, val);
        }
    }
    Ok(Some(SurgeProxyGroup {
        name: name.to_string(),
        strategy: strategy.to_string(),
        members,
        options,
    }))
}

fn parse_singbox_outbound(
    obj: &Map<String, Value>,
    base_protocol: OutboundProtocol,
    index: usize,
) -> Result<OutboundNode, ImportWarning> {
    let name = obj
        .get("tag")
        .or_else(|| obj.get("name"))
        .and_then(Value::as_str)
        .unwrap_or("imported-node")
        .to_string();
    if has_control_char(&name) {
        return Err(ImportWarning::sanitized(
            ImportWarningCode::ControlCharRejected,
            index,
            None,
            "sing-box outbound tag contains forbidden control characters",
        ));
    }
    let server = obj
        .get("server")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if server.trim().is_empty() {
        return Err(ImportWarning::sanitized(
            ImportWarningCode::EmptyHost,
            index,
            Some(&name),
            "sing-box outbound missing server host",
        ));
    }
    let port = obj
        .get("server_port")
        .or_else(|| obj.get("port"))
        .and_then(Value::as_u64)
        .and_then(|p| u16::try_from(p).ok())
        .filter(|&p| p > 0)
        .ok_or_else(|| {
            ImportWarning::sanitized(
                ImportWarningCode::InvalidPort,
                index,
                Some(&name),
                "sing-box outbound missing valid server_port",
            )
        })?;

    let mut opts = BTreeMap::new();
    extract_tls_options(obj, &mut opts);
    extract_transport_options(obj, &mut opts);
    extract_protocol_options(obj, base_protocol, &mut opts);

    let credential = extract_credential(obj, base_protocol, &mut opts);
    let protocol = if base_protocol == OutboundProtocol::Shadowsocks
        && opts.get("cipher").is_some_and(|c| c.starts_with("2022-"))
    {
        OutboundProtocol::Shadowsocks2022
    } else {
        base_protocol
    };

    strip_reserved_transport_options(&mut opts);
    Ok(OutboundNode::new(
        name, protocol, server, port, credential, opts,
    ))
}
