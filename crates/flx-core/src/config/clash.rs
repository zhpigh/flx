//! Clash / Clash Meta (Mihomo-compatible YAML) full clean-room parser.
//!
//! Supports `proxies:`, `proxy-groups:`, `proxy-providers:`, `rule-providers:`, and `rules:`
//! across block YAML, inline flow maps, nested maps (`reality-opts`, `ws-opts`, `grpc-opts`,
//! `xhttp-opts`, `httpupgrade-opts`, `headers`, `health-check`), nested lists, `dialer-proxy`
//! cycle validation, and quote-aware `#` comment stripping.

use std::collections::BTreeMap;

use crate::config::clash_providers::{
    build_proxy_provider, build_rule_provider, validate_dialer_proxy_chains,
};
use crate::config::clash_rules::parse_clash_rule_line;
use crate::config::clash_yaml::{
    parse_yaml_map_list, parse_yaml_named_maps, split_top_level_sections,
};
use crate::config::import::map_protocol_name;
use crate::config::legacy::{ImportReport, detect_legacy_warnings};
use crate::config::surge::SurgeProxyGroup;
use crate::config::{
    ConfigError, OutboundNode, OutboundProtocol, strip_reserved_transport_options,
};

/// Full Clash/Mihomo YAML importer extracting `proxies`, `proxy-groups`, `proxy-providers`,
/// `rule-providers`, `rules`, and validated `dialer-proxy` chains.
pub fn parse_clash_yaml_report(text: &str) -> Result<ImportReport, ConfigError> {
    let sections = split_top_level_sections(text);

    let raw_proxies = sections
        .get("proxies")
        .map(|ls| parse_yaml_map_list(ls))
        .unwrap_or_default();
    let mut nodes = Vec::new();
    for map in raw_proxies {
        if let Some(node) = build_clash_node(map)? {
            nodes.push(node);
        }
    }

    let dialer_chains = validate_dialer_proxy_chains(&nodes)?;

    let mut proxy_groups = Vec::new();
    if let Some(group_lines) = sections.get("proxy-groups") {
        for mut map in parse_yaml_map_list(group_lines) {
            if let Some(group) = build_proxy_group(&mut map) {
                proxy_groups.push(group);
            }
        }
    }

    let mut proxy_providers = Vec::new();
    if let Some(pp_lines) = sections.get("proxy-providers") {
        for (name, map) in parse_yaml_named_maps(pp_lines) {
            proxy_providers.push(build_proxy_provider(name, &map)?);
        }
    }

    let mut rule_providers = Vec::new();
    if let Some(rp_lines) = sections.get("rule-providers") {
        for (name, map) in parse_yaml_named_maps(rp_lines) {
            rule_providers.push(build_rule_provider(name, &map)?);
        }
    }

    let mut rules = Vec::new();
    if let Some(rule_lines) = sections.get("rules") {
        for line in rule_lines {
            let trimmed = line.trim();
            let raw_rule = trimmed.strip_prefix('-').map(str::trim).unwrap_or(trimmed);
            if let Some(rule) = parse_clash_rule_line(raw_rule) {
                rules.push(rule);
            }
        }
    }

    if nodes.is_empty() && proxy_providers.is_empty() {
        return Err(ConfigError::ParseError(
            "no importable proxies found in Clash YAML".to_string(),
        ));
    }

    let legacy_warnings = detect_legacy_warnings(&nodes);
    Ok(ImportReport {
        format: "clash_yaml".to_string(),
        nodes,
        proxy_groups,
        rules,
        proxy_providers,
        rule_providers,
        dialer_chains,
        legacy_warnings,
        ..Default::default()
    })
}

fn build_clash_node(
    mut map: BTreeMap<String, String>,
) -> Result<Option<OutboundNode>, ConfigError> {
    let kind = map.remove("type").unwrap_or_default();
    let Some(mut protocol) = map_protocol_name(&kind) else {
        return Ok(None);
    };
    let name = map
        .remove("name")
        .unwrap_or_else(|| "clash-node".to_string());
    let server = map.remove("server").unwrap_or_default();
    let port = map
        .remove("port")
        .and_then(|p| p.parse::<u16>().ok())
        .ok_or_else(|| {
            ConfigError::ParseError(format!("missing valid port in Clash proxy '{name}'"))
        })?;

    normalize_clash_nested_opts(&mut map);
    strip_reserved_transport_options(&mut map);

    if let Some(dp) = map.remove("dialer-proxy")
        && !dp.trim().is_empty()
    {
        map.insert("dialer_proxy".to_string(), dp.trim().to_string());
    }

    let password = map.remove("password");
    let uuid = map.remove("uuid");
    let credential = match (&password, &uuid) {
        (Some(pw), Some(u))
            if protocol == OutboundProtocol::Tuic && !pw.is_empty() && !u.is_empty() =>
        {
            map.insert("uuid".to_string(), u.clone());
            Some(pw.clone())
        }
        _ => password
            .or(uuid)
            .filter(|s| !s.is_empty())
            .or_else(|| Some("clash_credential".to_string())),
    };

    if let Some(sn) = map.get("servername").cloned()
        && !map.contains_key("sni")
    {
        map.insert("sni".to_string(), sn);
    }
    if let Some(skip) = map.get("skip-cert-verify").cloned()
        && !map.contains_key("skip_cert_verify")
    {
        map.insert("skip_cert_verify".to_string(), skip);
    }
    if protocol == OutboundProtocol::Shadowsocks
        && map.get("cipher").is_some_and(|c| c.starts_with("2022-"))
    {
        protocol = OutboundProtocol::Shadowsocks2022;
    }
    Ok(Some(OutboundNode::new(
        name, protocol, server, port, credential, map,
    )))
}

fn build_proxy_group(map: &mut BTreeMap<String, String>) -> Option<SurgeProxyGroup> {
    let name = map.remove("name")?.trim().to_string();
    let strategy = map.remove("type")?.trim().to_ascii_lowercase();
    if name.is_empty() || strategy.is_empty() {
        return None;
    }
    let members = map
        .remove("proxies")
        .map(|s| {
            s.split(',')
                .map(str::trim)
                .filter(|m| !m.is_empty())
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();
    Some(SurgeProxyGroup {
        name,
        strategy,
        members,
        options: std::mem::take(map),
    })
}

fn normalize_clash_nested_opts(map: &mut BTreeMap<String, String>) {
    let entries: Vec<(String, String)> = map
        .iter()
        .filter(|(k, _)| k.contains('.'))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    for (k, v) in entries {
        map.remove(&k);
        match k.as_str() {
            "reality-opts.public-key" | "reality_opts.public_key" => {
                map.insert("pbk".to_string(), v.clone());
                map.insert("reality_public_key".to_string(), v);
                map.insert("security".to_string(), "reality".to_string());
                map.insert("reality".to_string(), "true".to_string());
            }
            "reality-opts.short-id" | "reality_opts.short_id" => {
                map.insert("sid".to_string(), v.clone());
                map.insert("reality_short_id".to_string(), v);
            }
            "ws-opts.path" | "ws_opts.path" => {
                map.insert("ws_path".to_string(), v);
            }
            "ws-opts.max-early-data" | "ws_opts.max_early_data" => {
                map.insert("ws_max_early_data".to_string(), v);
            }
            "ws-opts.early-data-header-name" | "ws_opts.early_data_header_name" => {
                map.insert("ws_early_data_header_name".to_string(), v);
            }
            "grpc-opts.grpc-service-name" | "grpc_opts.grpc_service_name" => {
                map.insert("serviceName".to_string(), v);
            }
            "xhttp-opts.path" | "xhttp_opts.path" => {
                map.insert("xhttp_path".to_string(), v);
            }
            "xhttp-opts.mode" | "xhttp_opts.mode" => {
                map.insert("xhttp_mode".to_string(), v);
            }
            "httpupgrade-opts.path" | "httpupgrade_opts.path" => {
                map.insert("http_upgrade_path".to_string(), v);
            }
            "httpupgrade-opts.host" | "httpupgrade_opts.host" => {
                map.insert("host".to_string(), v);
            }
            other => {
                if let Some(hdr) = other
                    .strip_prefix("ws-opts.headers.")
                    .or_else(|| other.strip_prefix("ws_opts.headers."))
                    .or_else(|| other.strip_prefix("httpupgrade-opts.headers."))
                    .or_else(|| other.strip_prefix("xhttp-opts.headers."))
                    .or_else(|| other.strip_prefix("grpc-opts.headers."))
                {
                    if hdr.eq_ignore_ascii_case("host") {
                        map.insert("ws_host".to_string(), v.clone());
                        map.entry("host".to_string()).or_insert(v);
                    } else {
                        map.insert(format!("ws_header_{hdr}"), v);
                    }
                } else {
                    map.insert(other.to_string(), v);
                }
            }
        }
    }
}
