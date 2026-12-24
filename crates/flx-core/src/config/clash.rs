//! Clash / Clash Meta (Mihomo-compatible YAML) full clean-room parser.
//!
//! Supports `proxies:`, `proxy-groups:`, `proxy-providers:`, `rule-providers:`, and `rules:`
//! across block YAML, inline flow maps, nested maps (`reality-opts`, `ws-opts`, `grpc-opts`,
//! `xhttp-opts`, `httpupgrade-opts`, `headers`, `health-check`), nested lists, `dialer-proxy`
//! cycle validation, and quote-aware `#` comment stripping.

use std::collections::BTreeMap;

use crate::config::clash_providers::{
    ClashProxyProvider, ClashRuleProvider, ProviderSourceType, RuleProviderBehavior,
    validate_dialer_proxy_chains_checked, validate_provider_relative_path,
};
use crate::config::clash_rules::parse_clash_rule_line;
use crate::config::clash_yaml::{
    parse_yaml_map_list, parse_yaml_named_maps, split_top_level_sections,
};
use crate::config::import::{map_protocol_name, set_opt};
use crate::config::legacy::{ImportReport, MAX_IMPORT_PAYLOAD_BYTES, detect_legacy_warnings};
use crate::config::surge::SurgeProxyGroup;
use crate::config::{
    ConfigError, OutboundNode, OutboundProtocol, strip_reserved_transport_options,
};
use crate::subscription::guard::{MAX_SUBSCRIPTION_NODES, MAX_SUBSCRIPTION_RULES};
use crate::subscription::normalize::normalize_protocol_node;
use crate::subscription::warnings::{ImportWarning, ImportWarningCode, push_import_warning};

/// Full Clash/Mihomo YAML importer extracting `proxies`, `proxy-groups`, `proxy-providers`,
/// `rule-providers`, `rules`, and validated `dialer-proxy` chains.
pub fn parse_clash_yaml_report(text: &str) -> Result<ImportReport, ConfigError> {
    if text.len() > MAX_IMPORT_PAYLOAD_BYTES {
        return Err(ConfigError::ParseError(
            "Clash YAML exceeds 1 MiB limit".to_string(),
        ));
    }
    let sections = split_top_level_sections(text);

    let raw_proxies = match sections.get("proxies") {
        Some(ls) => parse_yaml_map_list(ls, MAX_SUBSCRIPTION_NODES)?,
        None => Vec::new(),
    };
    let mut nodes = Vec::new();
    let mut import_warnings = Vec::new();
    let mut skipped_nodes = 0usize;
    for (idx, map) in raw_proxies.into_iter().enumerate() {
        match build_clash_node(map, idx) {
            Ok(Some(mut node)) => {
                if nodes.len() >= MAX_SUBSCRIPTION_NODES {
                    return Err(ConfigError::ParseError(format!(
                        "Clash YAML exceeds maximum {MAX_SUBSCRIPTION_NODES} proxies"
                    )));
                }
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

    let mut proxy_groups = Vec::new();
    if let Some(group_lines) = sections.get("proxy-groups") {
        for mut map in parse_yaml_map_list(group_lines, MAX_SUBSCRIPTION_NODES)? {
            if let Some(group) = build_proxy_group(&mut map) {
                proxy_groups.push(group);
            }
        }
    }

    let mut proxy_providers = Vec::new();
    if let Some(pp_lines) = sections.get("proxy-providers") {
        for (name, map) in parse_yaml_named_maps(pp_lines, MAX_SUBSCRIPTION_NODES)? {
            proxy_providers.push(build_proxy_provider(name, &map)?);
        }
    }

    let (dialer_chains, missing_upstreams) =
        validate_dialer_proxy_chains_checked(&nodes, &proxy_groups, proxy_providers.is_empty())?;
    for (idx, node_name) in missing_upstreams.into_iter().enumerate() {
        push_import_warning(
            &mut import_warnings,
            ImportWarning::sanitized(
                ImportWarningCode::DialerProxyInvalid,
                idx,
                Some(&node_name),
                "dialer-proxy upstream pending provider resolution",
            ),
        );
    }

    let mut rule_providers = Vec::new();
    if let Some(rp_lines) = sections.get("rule-providers") {
        for (name, map) in parse_yaml_named_maps(rp_lines, MAX_SUBSCRIPTION_NODES)? {
            rule_providers.push(build_rule_provider(name, &map)?);
        }
    }

    let mut rules = Vec::new();
    if let Some(rule_lines) = sections.get("rules") {
        for line in rule_lines {
            let trimmed = line.trim();
            let raw_rule = trimmed.strip_prefix('-').map(str::trim).unwrap_or(trimmed);
            if let Some(rule) = parse_clash_rule_line(raw_rule) {
                if rules.len() >= MAX_SUBSCRIPTION_RULES {
                    return Err(ConfigError::ParseError(format!(
                        "Clash YAML exceeds maximum {MAX_SUBSCRIPTION_RULES} rules"
                    )));
                }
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
        import_warnings,
        skipped_nodes,
        ..Default::default()
    })
}

fn build_clash_node(
    mut map: BTreeMap<String, String>,
    index: usize,
) -> Result<Option<OutboundNode>, ImportWarning> {
    let name_opt = map
        .remove("name")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let kind = map.remove("type").unwrap_or_default();
    let kind_norm = kind.trim().to_ascii_lowercase();
    if matches!(kind_norm.as_str(), "direct" | "reject" | "block") {
        return Ok(None);
    }
    let Some(mut protocol) = map_protocol_name(&kind_norm) else {
        return Err(ImportWarning::sanitized(
            ImportWarningCode::UnsupportedProtocol,
            index,
            name_opt.as_deref(),
            "unsupported Clash proxy protocol type",
        ));
    };
    let name = name_opt.unwrap_or_else(|| "clash-node".to_string());
    let server = map.remove("server").unwrap_or_default();
    if server.trim().is_empty() {
        return Err(ImportWarning::sanitized(
            ImportWarningCode::EmptyHost,
            index,
            Some(&name),
            "missing or empty Clash proxy server",
        ));
    }
    let Some(port) = map
        .remove("port")
        .and_then(|p| p.trim().parse::<u16>().ok())
        .filter(|&p| p > 0)
    else {
        return Err(ImportWarning::sanitized(
            ImportWarningCode::InvalidPort,
            index,
            Some(&name),
            "missing or invalid port in Clash proxy",
        ));
    };

    normalize_clash_nested_opts(&mut map);
    strip_reserved_transport_options(&mut map);

    if let Some(dp) = map.remove("dialer-proxy")
        && !dp.trim().is_empty()
    {
        map.insert("dialer_proxy".to_string(), dp.trim().to_string());
    }

    let password = map.remove("password");
    let uuid = map.remove("uuid");
    let private_key = map
        .remove("private-key")
        .or_else(|| map.remove("private_key"));
    let credential = match (&password, &uuid, &private_key) {
        (Some(pw), Some(u), _)
            if protocol == OutboundProtocol::Tuic && !pw.is_empty() && !u.is_empty() =>
        {
            map.insert("uuid".to_string(), u.clone());
            Some(pw.clone())
        }
        (_, _, Some(pk)) if protocol == OutboundProtocol::WireGuard && !pk.is_empty() => {
            Some(pk.clone())
        }
        _ => password
            .or(uuid)
            .or(private_key)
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
                set_opt(map, "pbk", &v);
                set_opt(map, "reality_public_key", &v);
                set_opt(map, "security", "reality");
                set_opt(map, "reality", "true");
            }
            "reality-opts.short-id" | "reality_opts.short_id" => {
                set_opt(map, "sid", &v);
                set_opt(map, "reality_short_id", &v);
            }
            "ws-opts.path" | "ws_opts.path" => set_opt(map, "ws_path", &v),
            "ws-opts.max-early-data" | "ws_opts.max_early_data" => {
                set_opt(map, "ws_max_early_data", &v)
            }
            "ws-opts.early-data-header-name" | "ws_opts.early_data_header_name" => {
                set_opt(map, "ws_early_data_header_name", &v)
            }
            "grpc-opts.grpc-service-name" | "grpc_opts.grpc_service_name" => {
                set_opt(map, "serviceName", &v)
            }
            "xhttp-opts.path" | "xhttp_opts.path" => set_opt(map, "xhttp_path", &v),
            "xhttp-opts.mode" | "xhttp_opts.mode" => set_opt(map, "xhttp_mode", &v),
            "httpupgrade-opts.path" | "httpupgrade_opts.path" => {
                set_opt(map, "http_upgrade_path", &v)
            }
            "httpupgrade-opts.host" | "httpupgrade_opts.host" => set_opt(map, "host", &v),
            other => {
                if let Some(hdr) = other
                    .strip_prefix("ws-opts.headers.")
                    .or_else(|| other.strip_prefix("ws_opts.headers."))
                    .or_else(|| other.strip_prefix("httpupgrade-opts.headers."))
                    .or_else(|| other.strip_prefix("xhttp-opts.headers."))
                    .or_else(|| other.strip_prefix("grpc-opts.headers."))
                {
                    if hdr.eq_ignore_ascii_case("host") {
                        set_opt(map, "ws_host", &v);
                        if !map.contains_key("host") {
                            set_opt(map, "host", &v);
                        }
                    } else {
                        set_opt(map, &format!("ws_header_{hdr}"), &v);
                    }
                } else {
                    set_opt(map, other, &v);
                }
            }
        }
    }
}

fn build_proxy_provider(
    name: String,
    map: &BTreeMap<String, String>,
) -> Result<ClashProxyProvider, ConfigError> {
    let source_type = map
        .get("type")
        .and_then(|s| ProviderSourceType::parse(s))
        .ok_or_else(|| {
            ConfigError::ParseError(format!("proxy-provider '{name}' invalid/missing type"))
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

fn build_rule_provider(
    name: String,
    map: &BTreeMap<String, String>,
) -> Result<ClashRuleProvider, ConfigError> {
    let source_type = map
        .get("type")
        .and_then(|s| ProviderSourceType::parse(s))
        .ok_or_else(|| {
            ConfigError::ParseError(format!("rule-provider '{name}' invalid/missing type"))
        })?;
    let behavior = map
        .get("behavior")
        .and_then(|s| RuleProviderBehavior::parse(s))
        .ok_or_else(|| {
            ConfigError::ParseError(format!("rule-provider '{name}' invalid/missing behavior"))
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
