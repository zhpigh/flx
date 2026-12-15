//! Clash / Clash Meta (Mihomo-compatible YAML format) `proxies:` clean-room parser.
//!
//! Supports block YAML, inline flow maps (`- { ... }`), nested YAML maps (`reality-opts`,
//! `ws-opts`, `grpc-opts`, `xhttp-opts`, `httpupgrade-opts`, `headers`), nested YAML lists
//! (`alpn: [h2, http/1.1]` or multiline `- h2`), and quote-aware `#` comment stripping.
//! Plaintext secrets are moved into `credential_ref` and never kept in `transport_options`.

use std::collections::BTreeMap;

use crate::config::import::map_protocol_name;
use crate::config::{
    ConfigError, OutboundNode, OutboundProtocol, strip_reserved_transport_options,
};

pub(crate) fn parse_clash_yaml(text: &str) -> Result<Vec<OutboundNode>, ConfigError> {
    let mut in_proxies = false;
    let mut proxy_dash_indent: Option<usize> = None;
    let mut current: Option<BTreeMap<String, String>> = None;
    let mut scope_stack: Vec<(usize, String)> = Vec::new();
    let mut last_key: Option<String> = None;
    let mut raw_maps: Vec<BTreeMap<String, String>> = Vec::new();

    for line in text.lines() {
        let stripped = strip_yaml_comment(line).trim_end();
        let trimmed = stripped.trim();
        if trimmed.is_empty() {
            continue;
        }
        let indent = stripped
            .bytes()
            .take_while(|&b| b == b' ' || b == b'\t')
            .count();
        if indent == 0 && !trimmed.starts_with('-') {
            if trimmed == "proxies:" {
                in_proxies = true;
                continue;
            } else if in_proxies {
                break;
            }
        }
        if !in_proxies {
            continue;
        }

        if let Some(after_dash) = trimmed.strip_prefix('-') {
            let is_nested_list_item = proxy_dash_indent.is_some_and(|base| indent > base)
                && current.is_some()
                && last_key.is_some();
            if is_nested_list_item {
                let item = clean_yaml_scalar(after_dash.trim());
                if !item.is_empty()
                    && let (Some(map), Some(k)) = (current.as_mut(), last_key.as_ref())
                {
                    let entry = map.entry(k.clone()).or_default();
                    if !entry.is_empty() {
                        entry.push(',');
                    }
                    entry.push_str(&item);
                }
                continue;
            }

            if proxy_dash_indent.is_none() {
                proxy_dash_indent = Some(indent);
            }
            if let Some(map) = current.take() {
                raw_maps.push(map);
            }
            scope_stack.clear();
            last_key = None;
            let body = after_dash.trim();
            if body.starts_with('{') && body.ends_with('}') {
                raw_maps.push(parse_inline_yaml_map(&body[1..body.len() - 1]));
            } else {
                let mut map = BTreeMap::new();
                if let Some((k, raw_v)) = split_yaml_kv_raw(body) {
                    insert_kv_or_nested(&mut map, None, &k, raw_v, &mut last_key);
                }
                current = Some(map);
            }
        } else if let Some(ref mut map) = current
            && let Some((k, raw_v)) = split_yaml_kv_raw(trimmed)
        {
            while scope_stack.last().is_some_and(|(ind, _)| indent <= *ind) {
                scope_stack.pop();
            }
            let prefix = if scope_stack.is_empty() {
                None
            } else {
                Some(
                    scope_stack
                        .iter()
                        .map(|(_, s)| s.as_str())
                        .collect::<Vec<_>>()
                        .join("."),
                )
            };
            if raw_v.is_empty() {
                scope_stack.push((indent, k.clone()));
                last_key = Some(match prefix {
                    Some(p) => format!("{p}.{k}"),
                    None => k,
                });
            } else {
                insert_kv_or_nested(map, prefix.as_deref(), &k, raw_v, &mut last_key);
            }
        }
    }
    if let Some(map) = current.take() {
        raw_maps.push(map);
    }

    let mut nodes = Vec::new();
    for mut map in raw_maps {
        let kind = map.remove("type").unwrap_or_default();
        let Some(mut protocol) = map_protocol_name(&kind) else {
            continue;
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
        nodes.push(OutboundNode::new(
            name, protocol, server, port, credential, map,
        ));
    }

    if nodes.is_empty() {
        return Err(ConfigError::ParseError(
            "no importable proxies found in Clash YAML".to_string(),
        ));
    }
    Ok(nodes)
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

fn insert_kv_or_nested(
    map: &mut BTreeMap<String, String>,
    prefix: Option<&str>,
    key: &str,
    raw_val: &str,
    last_key: &mut Option<String>,
) {
    let full_key = match prefix {
        Some(p) => format!("{p}.{key}"),
        None => key.to_string(),
    };
    *last_key = Some(full_key.clone());
    if raw_val.starts_with('{') && raw_val.ends_with('}') {
        let nested = parse_inline_yaml_map(&raw_val[1..raw_val.len() - 1]);
        for (nk, nv) in nested {
            map.insert(format!("{full_key}.{nk}"), nv);
        }
        return;
    }
    let val = parse_yaml_scalar_or_list(raw_val);
    if !val.is_empty() {
        map.insert(full_key, val);
    }
}

fn strip_yaml_comment(line: &str) -> &str {
    let mut in_single = false;
    let mut in_double = false;
    let mut prev_ws = true;
    for (idx, ch) in line.char_indices() {
        match ch {
            '\'' if !in_double => in_single = !in_single,
            '"' if !in_single => in_double = !in_double,
            '#' if !in_single && !in_double && prev_ws => return &line[..idx],
            _ => {}
        }
        prev_ws = ch.is_whitespace();
    }
    line
}

fn parse_inline_yaml_map(inner: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let mut dummy = None;
    for pair in split_top_level_commas(inner) {
        if let Some((k, raw_v)) = split_yaml_kv_raw(pair.trim())
            && !raw_v.is_empty()
        {
            insert_kv_or_nested(&mut map, None, &k, raw_v, &mut dummy);
        }
    }
    map
}

fn split_top_level_commas(input: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0usize;
    let mut depth = 0usize;
    let mut in_single = false;
    let mut in_double = false;
    for (idx, ch) in input.char_indices() {
        match ch {
            '\'' if !in_double => in_single = !in_single,
            '"' if !in_single => in_double = !in_double,
            '[' | '{' if !in_single && !in_double => depth += 1,
            ']' | '}' if !in_single && !in_double => depth = depth.saturating_sub(1),
            ',' if !in_single && !in_double && depth == 0 => {
                parts.push(&input[start..idx]);
                start = idx + 1;
            }
            _ => {}
        }
    }
    parts.push(&input[start..]);
    parts
}

fn split_yaml_kv_raw(input: &str) -> Option<(String, &str)> {
    let (k, v) = input.split_once(':')?;
    let key = clean_yaml_scalar(k);
    if key.is_empty() {
        return None;
    }
    Some((key, v.trim()))
}

fn parse_yaml_scalar_or_list(val_raw: &str) -> String {
    if val_raw.starts_with('[') && val_raw.ends_with(']') {
        let items: Vec<String> = split_top_level_commas(&val_raw[1..val_raw.len() - 1])
            .into_iter()
            .map(clean_yaml_scalar)
            .filter(|s| !s.is_empty())
            .collect();
        items.join(",")
    } else {
        clean_yaml_scalar(val_raw)
    }
}

fn clean_yaml_scalar(s: &str) -> String {
    let t = s.trim();
    if t.len() >= 2
        && ((t.starts_with('"') && t.ends_with('"')) || (t.starts_with('\'') && t.ends_with('\'')))
    {
        t[1..t.len() - 1].to_string()
    } else {
        t.to_string()
    }
}
