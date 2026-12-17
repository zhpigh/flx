//! Multi-format subscription body parser and strict URL/IP SSRF validator (P0 + P1-1 + P1-2).

#[path = "sub_parse_body.rs"]
mod body;

use std::net::IpAddr;

use flx_core::host::parse_strict_port;
use flx_core::{
    GuardrailError, SubscriptionUserinfo, contains_forbidden_host_char, extract_canonical_host,
};

pub(crate) use self::body::{parse_subscription_body, parse_subscription_body_with_opts};
use crate::http_fetch::is_allowed_subscription_ip;

#[derive(Debug, Clone)]
pub(crate) struct ValidatedSubUrl {
    pub host: String,
    pub scheme: String,
    pub port: u16,
    pub normalized_url: String,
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
    if !host.contains(':') && host.contains("..") {
        return Err(GuardrailError::invalid_argument(
            "url",
            "subscription URL host contains empty DNS label",
        ));
    }
    let scheme = scheme_raw.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return Err(GuardrailError::invalid_argument(
            "url",
            "only http:// and https:// subscription URLs are allowed",
        ));
    }

    let default_port = if scheme == "https" { 443 } else { 80 };
    let port = extract_authority_port(after_scheme, default_port)?;
    let suffix = &after_scheme[authority.len()..];
    let host_part = if host.contains(':') {
        format!("[{host}]")
    } else {
        host.clone()
    };
    let explicit_port = authority.strip_prefix('[').map_or_else(
        || authority.parse::<IpAddr>().is_err() && authority.contains(':'),
        |r| r.split_once(']').is_some_and(|(_, a)| a.starts_with(':')),
    );
    let normalized_url = if explicit_port || port != default_port {
        format!("{scheme}://{host_part}:{port}{suffix}")
    } else {
        format!("{scheme}://{host_part}{suffix}")
    };
    let host_lower = host.to_ascii_lowercase();

    if flx_core::host::is_loopback_hostname(&host) {
        if !allow_loopback {
            return Err(GuardrailError::sub_ssrf_blocked(
                &host,
                "SSRF guard blocked loopback/localhost subscription host",
            ));
        }
        return Ok(ValidatedSubUrl {
            host,
            scheme,
            port,
            normalized_url,
        });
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

    Ok(ValidatedSubUrl {
        host,
        scheme,
        port,
        normalized_url,
    })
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
