use std::collections::BTreeMap;

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD};

use crate::config::{
    ConfigError, OutboundNode, OutboundProtocol, strip_reserved_transport_options,
};
use crate::subscription::warnings::synthetic_node_name;

/// Parse a single standard share URI into a strongly typed `OutboundNode`.
/// Supports: `vless://`, `hysteria2://` (`hy2://`), `ss://`, `trojan://`, `socks5://`, `http://` (`https://`).
pub fn parse_share_uri(raw: &str) -> Result<OutboundNode, ConfigError> {
    let trimmed = raw.trim();
    let (scheme_raw, rest) = trimmed
        .split_once("://")
        .ok_or_else(|| ConfigError::ParseError("missing scheme://".to_string()))?;
    let scheme = scheme_raw.to_ascii_lowercase();

    let mut node = match scheme.as_str() {
        "vless" => parse_standard_uri(rest, OutboundProtocol::Vless, 443),
        "hysteria2" | "hy2" => parse_standard_uri(rest, OutboundProtocol::Hysteria2, 443),
        "tuic" => parse_standard_uri(rest, OutboundProtocol::Tuic, 443),
        "trojan" => parse_standard_uri(rest, OutboundProtocol::Trojan, 443),
        "vmess" => parse_vmess_uri(rest),
        "anytls" | "any_tls" | "any-tls" => parse_standard_uri(rest, OutboundProtocol::AnyTls, 443),
        "masque" => parse_standard_uri(rest, OutboundProtocol::Masque, 443),
        "wg" | "wireguard" => parse_standard_uri(rest, OutboundProtocol::WireGuard, 51820),
        "socks5" | "socks" => parse_standard_uri(rest, OutboundProtocol::Socks5, 1080),
        "http" => parse_standard_uri(rest, OutboundProtocol::HttpConnect, 8080),
        "https" => parse_standard_uri(rest, OutboundProtocol::HttpConnect, 443),
        "snell" => parse_standard_uri(rest, OutboundProtocol::Snell, 443),
        "l2tp" | "l2tp-ipsec" => parse_standard_uri(rest, OutboundProtocol::L2tpIpsec, 1701),
        "pptp" => parse_standard_uri(rest, OutboundProtocol::Pptp, 1723),
        "softether" => parse_standard_uri(rest, OutboundProtocol::SoftEther, 443),
        "ss" => parse_shadowsocks_uri(rest),
        other => Err(ConfigError::ParseError(format!(
            "unsupported URI scheme: {other}"
        ))),
    }?;
    if node.port == 0 {
        return Err(ConfigError::ParseError(
            "invalid port 0 in share URI".to_string(),
        ));
    }
    crate::subscription::normalize::normalize_protocol_node(&mut node);
    Ok(node)
}

fn parse_standard_uri(
    rest: &str,
    protocol: OutboundProtocol,
    default_port: u16,
) -> Result<OutboundNode, ConfigError> {
    let (before_frag, fragment) = match rest.split_once('#') {
        Some((a, b)) => (a, Some(percent_decode(b))),
        None => (rest, None),
    };
    let (before_query, query_str) = match before_frag.split_once('?') {
        Some((a, b)) => (a, Some(b)),
        None => (before_frag, None),
    };
    let authority = before_query.split('/').next().unwrap_or("");
    let (userinfo, hostport) = match authority.rsplit_once('@') {
        Some((u, hp)) => (Some(u), hp),
        None => (None, authority),
    };

    let (server, port) = split_host_port(hostport, default_port)?;
    let mut transport_options = parse_query(query_str.unwrap_or(""));
    strip_reserved_transport_options(&mut transport_options);

    if protocol == OutboundProtocol::Vless
        && transport_options
            .get("security")
            .is_some_and(|v| v.eq_ignore_ascii_case("reality"))
    {
        transport_options.insert("reality".to_string(), "true".to_string());
    }
    if protocol.is_legacy_weak_crypto() {
        transport_options.insert("legacy_weak_crypto".to_string(), "true".to_string());
        transport_options.insert(
            "recommended_upgrade".to_string(),
            "wireguard,vless,hysteria2".to_string(),
        );
    }

    let name = fragment
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| synthetic_node_name(protocol.as_str(), &server, port));

    let credential = if protocol.is_legacy_weak_crypto() {
        userinfo
            .filter(|u| !u.is_empty())
            .map(|_| "uri_credential".to_string())
    } else {
        userinfo.filter(|u| !u.is_empty()).map(percent_decode)
    };

    Ok(OutboundNode::new(
        name,
        protocol,
        server,
        port,
        credential,
        transport_options,
    ))
}

fn parse_vmess_uri(rest: &str) -> Result<OutboundNode, ConfigError> {
    if !rest.contains('@')
        && let Some(decoded) = decode_base64_flexible(rest)
        && decoded.trim_start().starts_with('{')
    {
        // P2-3: Strict JSON failure on `{...}` vmess payloads MUST fail closed (no standard-URI fallback).
        let val = crate::parse_strict_json_str::<serde_json::Value>(&decoded)
            .map_err(|e| ConfigError::ParseError(format!("invalid vmess JSON: {e}")))?;
        let obj = val
            .as_object()
            .ok_or_else(|| ConfigError::ParseError("vmess JSON must be an object".into()))?;
        let server = obj
            .get("add")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let port = obj
            .get("port")
            .and_then(|v| {
                v.as_u64()
                    .and_then(|n| u16::try_from(n).ok())
                    .or_else(|| v.as_str().and_then(|s| s.trim().parse::<u16>().ok()))
            })
            .ok_or_else(|| ConfigError::ParseError("missing valid port in vmess JSON".into()))?;
        if server.is_empty() {
            return Err(ConfigError::ParseError("empty host in vmess JSON".into()));
        }
        let name = obj
            .get("ps")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .unwrap_or_else(|| synthetic_node_name("vmess", &server, port));
        let mut opts = BTreeMap::new();
        for (k, dst) in [
            ("net", "type"),
            ("sni", "sni"),
            ("tls", "security"),
            ("host", "host"),
            ("path", "path"),
            ("scy", "cipher"),
            ("fp", "fp"),
        ] {
            if let Some(s) = obj
                .get(k)
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                opts.insert(dst.to_string(), s.to_string());
            }
        }
        let cred = obj
            .get("id")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .or_else(|| Some("uri_credential".to_string()));
        return Ok(OutboundNode::new(
            name,
            OutboundProtocol::Vmess,
            server,
            port,
            cred,
            opts,
        ));
    }
    parse_standard_uri(rest, OutboundProtocol::Vmess, 443)
}

fn parse_shadowsocks_uri(rest: &str) -> Result<OutboundNode, ConfigError> {
    let (before_frag, fragment) = match rest.split_once('#') {
        Some((a, b)) => (a, Some(percent_decode(b))),
        None => (rest, None),
    };
    let (before_query, query_str) = match before_frag.split_once('?') {
        Some((a, b)) => (a, Some(b)),
        None => (before_frag, None),
    };

    let mut transport_options = parse_query(query_str.unwrap_or(""));
    strip_reserved_transport_options(&mut transport_options);
    let (method, pass, server, port) =
        if let Some((userinfo_raw, hostport)) = before_query.rsplit_once('@') {
            // SIP002: ss://BASE64(method:password)@host:port
            let decoded = decode_base64_flexible(userinfo_raw)
                .unwrap_or_else(|| percent_decode(userinfo_raw));
            let (method, pass) = decoded
                .split_once(':')
                .ok_or_else(|| ConfigError::ParseError("invalid ss SIP002 userinfo".to_string()))?;
            let (server, port) = split_host_port(hostport, 8388)?;
            (method.to_string(), pass.to_string(), server, port)
        } else {
            // Legacy full-base64: ss://BASE64(method:password@host:port)
            let decoded = decode_base64_flexible(before_query)
                .ok_or_else(|| ConfigError::ParseError("invalid ss base64 payload".to_string()))?;
            let (cred, hostport) = decoded.rsplit_once('@').ok_or_else(|| {
                ConfigError::ParseError("missing @ in decoded ss URI".to_string())
            })?;
            let (method, pass) = cred.split_once(':').ok_or_else(|| {
                ConfigError::ParseError("missing method:pass in ss URI".to_string())
            })?;
            let (server, port) = split_host_port(hostport, 8388)?;
            (method.to_string(), pass.to_string(), server, port)
        };

    let protocol = if method.starts_with("2022-") {
        OutboundProtocol::Shadowsocks2022
    } else {
        OutboundProtocol::Shadowsocks
    };
    transport_options.insert("cipher".to_string(), method);

    let name = fragment
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| synthetic_node_name("ss", &server, port));

    Ok(OutboundNode::new(
        name,
        protocol,
        server,
        port,
        (!pass.is_empty()).then_some(pass),
        transport_options,
    ))
}

pub fn split_host_port(input: &str, default_port: u16) -> Result<(String, u16), ConfigError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(ConfigError::ParseError("empty host".to_string()));
    }
    if let Some(rest) = trimmed.strip_prefix('[') {
        let (host, after) = rest
            .split_once(']')
            .ok_or_else(|| ConfigError::ParseError("unclosed IPv6 bracket".to_string()))?;
        let port = if let Some(p_str) = after.strip_prefix(':') {
            p_str
                .parse::<u16>()
                .map_err(|_| ConfigError::ParseError("invalid port".to_string()))?
        } else if after.is_empty() {
            default_port
        } else {
            return Err(ConfigError::ParseError(
                "invalid IPv6 host:port".to_string(),
            ));
        };
        return Ok((host.to_string(), port));
    }

    if let Some((host, p_str)) = trimmed.rsplit_once(':')
        && !host.is_empty()
        && !p_str.is_empty()
        && p_str.bytes().all(|b| b.is_ascii_digit())
    {
        let port = p_str
            .parse::<u16>()
            .map_err(|_| ConfigError::ParseError("invalid port".to_string()))?;
        return Ok((host.to_string(), port));
    }

    Ok((trimmed.to_string(), default_port))
}

fn parse_query(q: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for pair in q.split('&') {
        if pair.is_empty() {
            continue;
        }
        if let Some((k, v)) = pair.split_once('=') {
            map.insert(percent_decode(k), percent_decode(v));
        } else {
            map.insert(percent_decode(pair), String::new());
        }
    }
    map
}

pub fn decode_base64_flexible(input: &str) -> Option<String> {
    let cleaned: String = input.chars().filter(|c| !c.is_whitespace()).collect();
    for engine in [&STANDARD, &STANDARD_NO_PAD, &URL_SAFE, &URL_SAFE_NO_PAD] {
        if let Ok(bytes) = engine.decode(&cleaned)
            && let Ok(text) = String::from_utf8(bytes)
        {
            return Some(text);
        }
    }
    None
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(hex_str) = std::str::from_utf8(&bytes[i + 1..i + 3])
            && let Ok(val) = u8::from_str_radix(hex_str, 16)
        {
            out.push(val);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}
