//! Multi-format subscription body parser and strict URL/IP SSRF validator (P0 + P1-1 + P1-2).

use std::net::IpAddr;

use flx_core::config::import::import_with_report;
use flx_core::config::uri::{decode_base64_flexible, parse_share_uri};
use flx_core::config::wg_quick::is_wg_quick_conf;
use flx_core::host::parse_strict_port;
use flx_core::{
    GuardrailError, OutboundNode, SubscriptionUserinfo, contains_forbidden_host_char,
    extract_canonical_host, is_reserved_outbound_name,
};

#[derive(Debug, Clone)]
pub(crate) struct ValidatedSubUrl {
    pub host: String,
    pub scheme: String,
    pub port: u16,
}

#[derive(Debug, Clone)]
pub(crate) struct ParsedSubscription {
    pub nodes: Vec<OutboundNode>,
    pub skipped_count: usize,
    pub warnings: Vec<String>,
}

/// Validate subscription URL syntax, scheme, canonical host, port, and literal IP rules.
pub(crate) fn validate_sub_url(
    url: &str,
    allow_loopback: bool,
) -> Result<ValidatedSubUrl, GuardrailError> {
    if url.contains('\\') {
        return Err(GuardrailError::invalid_argument(
            "url",
            "subscription URL must not contain backslash characters",
        ));
    }
    let Some((scheme_raw, after_scheme)) = url.split_once("://") else {
        return Err(GuardrailError::invalid_argument(
            "url",
            "subscription URL must specify http:// or https:// scheme",
        ));
    };
    let authority = after_scheme.split(['/', '?', '#']).next().unwrap_or("");
    if authority.contains('@') {
        return Err(GuardrailError::invalid_argument(
            "url",
            "subscription URL authority must not contain userinfo '@'",
        ));
    }
    let host = extract_canonical_host(url)?;
    let scheme = scheme_raw.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return Err(GuardrailError::invalid_argument(
            "url",
            "only http:// and https:// subscription URLs are allowed",
        ));
    }

    let default_port = if scheme == "https" { 443 } else { 80 };
    let port = extract_authority_port(after_scheme, default_port)?;
    let host_lower = host.to_ascii_lowercase();

    if host_lower == "localhost" || host_lower.ends_with(".localhost") {
        if !allow_loopback {
            return Err(GuardrailError::sub_ssrf_blocked(
                &host,
                "SSRF guard blocked loopback/localhost subscription host",
            ));
        }
        return Ok(ValidatedSubUrl { host, scheme, port });
    }

    if let Ok(parsed_ip) = host_lower.parse::<IpAddr>() {
        if !is_allowed_subscription_ip(parsed_ip, allow_loopback) {
            return Err(GuardrailError::sub_ssrf_blocked(
                &host,
                "SSRF guard blocked non-global subscription IP",
            ));
        }
    } else if host_lower.parse::<u128>().is_ok()
        || host_lower.starts_with("0x")
        || host_lower.split('.').all(|p| {
            !p.is_empty() && (p.starts_with("0x") || p.bytes().all(|b| b.is_ascii_digit()))
        })
    {
        return Err(GuardrailError::sub_ssrf_blocked(
            &host,
            "SSRF guard blocked non-canonical numeric IP subscription host",
        ));
    }

    Ok(ValidatedSubUrl { host, scheme, port })
}

/// Returns `true` ONLY for globally routable unicast IPs (or loopback when `allow_loopback == true`).
/// Unconditionally rejects RFC1918, CGNAT `100.64/10`, link-local `169.254/16` & `fe80::/10`,
/// IPv6 ULA `fc00::/7`, Fake-IP `198.18/15`, `0.0.0.0/8`, `::`, multicast, broadcast, and reserved ranges.
pub(crate) fn is_allowed_subscription_ip(ip: IpAddr, allow_loopback: bool) -> bool {
    let effective = match ip {
        IpAddr::V6(v6) => {
            if v6.is_loopback() {
                return allow_loopback;
            }
            if v6.is_unspecified() {
                return false;
            }
            if let Some(v4) = v6.to_ipv4_mapped() {
                IpAddr::V4(v4)
            } else {
                IpAddr::V6(v6)
            }
        }
        IpAddr::V4(v4) => IpAddr::V4(v4),
    };

    match effective {
        IpAddr::V4(v4) => {
            if v4.is_loopback() {
                return allow_loopback;
            }
            let oct = v4.octets();
            let is_this_net = oct[0] == 0;
            let is_cgnat = oct[0] == 100 && (oct[1] & 0xc0) == 64;
            let is_benchmark_fakeip = oct[0] == 198 && (oct[1] == 18 || oct[1] == 19);
            let is_reserved = oct[0] >= 240;
            !(is_this_net
                || v4.is_private()
                || is_cgnat
                || v4.is_link_local()
                || is_benchmark_fakeip
                || v4.is_multicast()
                || v4.is_broadcast()
                || is_reserved)
        }
        IpAddr::V6(v6) => {
            let seg0 = v6.segments()[0];
            let is_ula = (seg0 & 0xfe00) == 0xfc00;
            let is_link_local = (seg0 & 0xffc0) == 0xfe80;
            let is_site_local = (seg0 & 0xffc0) == 0xfec0;
            !(v6.is_multicast() || is_ula || is_link_local || is_site_local)
        }
    }
}

pub(crate) fn resolve_redirect_url(
    current_url: &str,
    validated: &ValidatedSubUrl,
    location: &str,
) -> Result<String, GuardrailError> {
    if location.contains('\\') || contains_forbidden_host_char(location) {
        return Err(GuardrailError::invalid_argument(
            "url",
            "redirect Location contains forbidden characters",
        ));
    }
    if location.contains("://") {
        return Ok(location.to_string());
    }
    if let Some(rest) = location.strip_prefix("//") {
        return Ok(format!("{}://{rest}", validated.scheme));
    }
    let origin = current_url
        .split_once("://")
        .map(|(sc, rest)| {
            let auth = rest.split(['/', '?', '#']).next().unwrap_or("");
            format!("{sc}://{auth}")
        })
        .ok_or_else(|| GuardrailError::invalid_argument("url", "invalid base redirect URL"))?;
    if location.starts_with('/') {
        Ok(format!("{origin}{location}"))
    } else {
        Ok(format!("{origin}/{location}"))
    }
}

fn extract_authority_port(after_scheme: &str, default_port: u16) -> Result<u16, GuardrailError> {
    let authority = after_scheme.split(['/', '?', '#']).next().unwrap_or("");
    if authority.contains('@') || authority.contains('\\') {
        return Err(GuardrailError::invalid_argument(
            "url",
            "subscription URL authority contains forbidden '@' or '\\'",
        ));
    }
    let hostport = authority;
    if let Some(rest) = hostport.strip_prefix('[') {
        let (_, after) = rest
            .split_once(']')
            .ok_or_else(|| GuardrailError::invalid_argument("url", "unclosed IPv6 bracket"))?;
        if let Some(p_str) = after.strip_prefix(':') {
            return parse_strict_port(p_str)
                .ok_or_else(|| GuardrailError::invalid_argument("url", "invalid port"));
        }
        if !after.is_empty() {
            return Err(GuardrailError::invalid_argument(
                "url",
                "invalid suffix after IPv6 bracket",
            ));
        }
        return Ok(default_port);
    }
    if hostport.parse::<IpAddr>().is_ok() {
        return Ok(default_port);
    }
    if let Some((h, p_str)) = hostport.rsplit_once(':') {
        if h.contains(':') {
            return Err(GuardrailError::invalid_argument(
                "url",
                "unbracketed IPv6 literal with port",
            ));
        }
        return parse_strict_port(p_str)
            .ok_or_else(|| GuardrailError::invalid_argument("url", "invalid port"));
    }
    Ok(default_port)
}

/// Parse a fetched subscription body and stamp `group` on every accepted node.
/// Any node attempting to reuse reserved built-in names (`"direct"` / `"reject"`) is skipped.
pub(crate) fn parse_subscription_body(
    raw: &str,
    group: &str,
) -> Result<ParsedSubscription, GuardrailError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(GuardrailError::invalid_argument(
            "url",
            "subscription response is empty",
        ));
    }

    let is_structured = trimmed.contains("proxies:")
        || trimmed.starts_with('{')
        || trimmed.starts_with('[')
        || trimmed.contains("[Proxy]")
        || is_wg_quick_conf(trimmed);

    let mut parsed = if !is_structured && trimmed.contains("://") {
        parse_uri_lines_tolerant(trimmed)
    } else if !is_structured && let Some(decoded) = decode_base64_flexible(trimmed) {
        if decoded.contains("://") {
            parse_uri_lines_tolerant(&decoded)
        } else {
            parse_via_universal_importer(&decoded)?
        }
    } else {
        parse_via_universal_importer(trimmed)?
    };

    // P1-2: Never allow imported/subscription nodes to overwrite built-in `direct` / `reject`.
    let mut accepted = Vec::with_capacity(parsed.nodes.len());
    for mut node in parsed.nodes {
        if is_reserved_outbound_name(&node.name) {
            parsed.skipped_count += 1;
            if parsed.warnings.len() < 16 {
                parsed.warnings.push(format!(
                    "skipped reserved built-in outbound name '{}'",
                    node.name
                ));
            }
            continue;
        }
        node.group = Some(group.to_string());
        node.last_rtt_ms = None;
        accepted.push(node);
    }
    parsed.nodes = accepted;

    if parsed.nodes.is_empty() {
        return Err(GuardrailError::invalid_argument(
            "url",
            "no valid proxy nodes parsed from subscription",
        ));
    }

    Ok(parsed)
}

fn parse_uri_lines_tolerant(text: &str) -> ParsedSubscription {
    let mut nodes = Vec::new();
    let mut skipped_count = 0usize;
    let mut warnings = Vec::new();

    for (idx, line) in text.lines().enumerate() {
        let l = line.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        match parse_share_uri(l) {
            Ok(node) => nodes.push(node),
            Err(err) => {
                skipped_count += 1;
                if warnings.len() < 16 {
                    // Never echo raw URI line (may contain credentials); report line number & error only.
                    warnings.push(format!("line {}: skipped ({err})", idx + 1));
                }
            }
        }
    }

    ParsedSubscription {
        nodes,
        skipped_count,
        warnings,
    }
}

fn parse_via_universal_importer(text: &str) -> Result<ParsedSubscription, GuardrailError> {
    let report = import_with_report(text)
        .map_err(|e| GuardrailError::invalid_argument("url", &e.to_string()))?;
    let warnings: Vec<String> = report
        .legacy_warnings
        .iter()
        .map(|w| format!("{}: {}", w.node_name, w.code))
        .collect();
    Ok(ParsedSubscription {
        nodes: report.nodes,
        skipped_count: 0,
        warnings,
    })
}

pub(crate) fn is_fake_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let oct = v4.octets();
            oct[0] == 198 && (oct[1] == 18 || oct[1] == 19)
        }
        IpAddr::V6(v6) => v6.to_ipv4_mapped().is_some_and(|v4| {
            let oct = v4.octets();
            oct[0] == 198 && (oct[1] == 18 || oct[1] == 19)
        }),
    }
}

pub(crate) type ParsedHttpResponse<'a> =
    (u16, Option<String>, Option<SubscriptionUserinfo>, &'a [u8]);

pub(crate) fn parse_http_response<'a>(
    raw: &'a [u8],
    host: &str,
) -> Result<ParsedHttpResponse<'a>, GuardrailError> {
    let mut slice = raw;
    loop {
        let Some(pos) = slice.windows(4).position(|w| w == b"\r\n\r\n") else {
            return Err(GuardrailError::sub_fetch_failed(
                host,
                "malformed HTTP response from subscription server",
            ));
        };
        let header_text = std::str::from_utf8(&slice[..pos]).map_err(|_| {
            GuardrailError::sub_fetch_failed(host, "non-UTF8 HTTP headers from subscription")
        })?;
        let rest = &slice[pos + 4..];
        let mut lines = header_text.split("\r\n");
        let status_line = lines.next().unwrap_or("");
        let status = status_line
            .split_whitespace()
            .nth(1)
            .and_then(|s| s.parse::<u16>().ok())
            .ok_or_else(|| {
                GuardrailError::sub_fetch_failed(host, "invalid HTTP status line in subscription")
            })?;
        if (100..200).contains(&status) {
            slice = rest;
            continue;
        }
        let mut location = None;
        let mut userinfo = None;
        for line in lines {
            if let Some((k, v)) = line.split_once(':') {
                let key = k.trim();
                let val = v.trim();
                if key.eq_ignore_ascii_case("location") && !val.is_empty() {
                    location = Some(val.to_string());
                } else if key.eq_ignore_ascii_case("subscription-userinfo") {
                    userinfo = SubscriptionUserinfo::parse_header(val);
                }
            }
        }
        return Ok((status, location, userinfo, rest));
    }
}
