//! Zero-friction subscription deep-link unpacker with strict SSRF & redaction guards.
//!
//! Supports direct `http(s)://` URLs plus common client deep-links:
//! - `clash://install-config?url=<percent-encoded-url>` (and `clashx://`, `clash-verge://`)
//! - `shadowrocket://add/sub://<base64-or-url>`
//! - `sub://<base64>`
//!
//! All errors are strictly redacted and NEVER echo raw URLs, query strings, or tokens.

use std::fmt;

use serde::Serialize;

use crate::config::ConfigError;
use crate::config::subscription::MAX_SUBSCRIPTION_URL_LEN;
use crate::config::uri::decode_base64_flexible;
use crate::host::{extract_canonical_host, is_loopback_hostname};
use crate::subscription::guard::{has_control_char, validate_imported_node_host_with_loopback};

const MAX_RAW_DEEPLINK_LEN: usize = 4096;

/// Source deep-link format detected prior to unpacking (RSI #06 Serialize-only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SubscriptionDeepLinkKind {
    Direct,
    Clash,
    ClashX,
    ClashVerge,
    Shadowrocket,
    SubBase64,
}

impl SubscriptionDeepLinkKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Direct => "direct",
            Self::Clash => "clash",
            Self::ClashX => "clashx",
            Self::ClashVerge => "clash_verge",
            Self::Shadowrocket => "shadowrocket",
            Self::SubBase64 => "sub_base64",
        }
    }
}

/// Unpacked subscription URL with redacted `Debug` (never leaks raw URL/tokens into logs).
#[derive(Clone, PartialEq, Eq)]
pub struct UnpackedSubscriptionUrl {
    pub url: String,
    pub kind: SubscriptionDeepLinkKind,
}

impl fmt::Debug for UnpackedSubscriptionUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UnpackedSubscriptionUrl")
            .field("kind", &self.kind)
            .field("url", &"[REDACTED]")
            .finish()
    }
}

/// Unpack a user-pasted subscription URL or client deep-link and enforce strict SSRF protection
/// (rejecting loopback, RFC1918 private, link-local, metadata, CGNAT, Fake-IP, non-global IPv6,
/// and obfuscated numeric IPv4).
pub fn unwrap_subscription_deeplink(raw: &str) -> Result<UnpackedSubscriptionUrl, ConfigError> {
    unwrap_subscription_deeplink_with_loopback(raw, false)
}

/// Unpack a subscription URL or deep-link with optional test-only strict loopback allowance.
pub fn unwrap_subscription_deeplink_with_loopback(
    raw: &str,
    allow_loopback: bool,
) -> Result<UnpackedSubscriptionUrl, ConfigError> {
    let unpacked = unwrap_subscription_deeplink_syntax(raw)?;
    let host = extract_canonical_host(&unpacked.url)
        .map_err(|_| ConfigError::ParseError("invalid subscription target host".to_string()))?;
    if !allow_loopback || !is_loopback_hostname(&host) {
        validate_imported_node_host_with_loopback(&host, true, allow_loopback).map_err(|_| {
            ConfigError::ParseError(
                "SSRF guard rejected non-global or private subscription host".to_string(),
            )
        })?;
    }
    Ok(unpacked)
}

/// Trim surrounding whitespace/BOM and unpack supported deep-links into a clean `http(s)://` URL.
/// Fails closed on malformed deep-links, control chars, or non-HTTP(S) schemes with zero token echo.
#[inline(never)]
pub fn unwrap_subscription_deeplink_syntax(
    raw: &str,
) -> Result<UnpackedSubscriptionUrl, ConfigError> {
    let trimmed = raw.strip_prefix('\u{FEFF}').unwrap_or(raw).trim();
    if trimmed.is_empty() {
        return Err(ConfigError::ParseError(
            "empty subscription URL".to_string(),
        ));
    }
    if trimmed.len() > MAX_RAW_DEEPLINK_LEN {
        return Err(ConfigError::ParseError(
            "subscription URL exceeds maximum length".to_string(),
        ));
    }
    if has_control_char(trimmed) {
        return Err(ConfigError::ParseError(
            "subscription URL contains forbidden control characters".to_string(),
        ));
    }

    let (scheme_raw, rest) = trimmed.split_once("://").ok_or_else(|| {
        ConfigError::ParseError("subscription URL must include a valid scheme".to_string())
    })?;
    let scheme = scheme_raw.to_ascii_lowercase();

    let (kind, candidate) = match scheme.as_str() {
        "http" | "https" => (SubscriptionDeepLinkKind::Direct, trimmed.to_string()),
        "clash" => (SubscriptionDeepLinkKind::Clash, unpack_clash_install(rest)?),
        "clashx" => (
            SubscriptionDeepLinkKind::ClashX,
            unpack_clash_install(rest)?,
        ),
        "clash-verge" => (
            SubscriptionDeepLinkKind::ClashVerge,
            unpack_clash_install(rest)?,
        ),
        "shadowrocket" => (
            SubscriptionDeepLinkKind::Shadowrocket,
            unpack_shadowrocket(rest)?,
        ),
        "sub" => (
            SubscriptionDeepLinkKind::SubBase64,
            unpack_sub_payload(rest, false)?,
        ),
        _ => {
            return Err(ConfigError::ParseError(
                "unsupported subscription URL or deep-link scheme".to_string(),
            ));
        }
    };

    let url = validate_unpacked_http_url(&candidate)?;
    Ok(UnpackedSubscriptionUrl { url, kind })
}

fn unpack_clash_install(rest: &str) -> Result<String, ConfigError> {
    let (path, query) = rest.split_once('?').ok_or_else(|| {
        ConfigError::ParseError("malformed clash deep-link: missing query".to_string())
    })?;
    let clean_path = path.trim_end_matches('/');
    if !clean_path.eq_ignore_ascii_case("install-config") {
        return Err(ConfigError::ParseError(
            "malformed clash deep-link: expected install-config".to_string(),
        ));
    }
    let query_no_frag = query.split('#').next().unwrap_or("");
    for pair in query_no_frag.split('&') {
        if let Some((k, v)) = pair.split_once('=')
            && k.eq_ignore_ascii_case("url")
        {
            if v.is_empty() {
                return Err(ConfigError::ParseError(
                    "malformed clash deep-link: empty url parameter".to_string(),
                ));
            }
            return percent_decode_strict(v);
        }
    }
    Err(ConfigError::ParseError(
        "malformed clash deep-link: missing url parameter".to_string(),
    ))
}

fn parse_err(msg: &str) -> ConfigError {
    ConfigError::ParseError(msg.to_string())
}

fn unpack_shadowrocket(rest: &str) -> Result<String, ConfigError> {
    let (prefix, after_add) = rest
        .split_once('/')
        .ok_or_else(|| parse_err("malformed shadowrocket deep-link: expected add/sub://"))?;
    if !prefix.eq_ignore_ascii_case("add") {
        return Err(parse_err(
            "malformed shadowrocket deep-link: expected add/sub://",
        ));
    }
    let (inner_scheme, payload) = after_add
        .split_once("://")
        .ok_or_else(|| parse_err("malformed shadowrocket deep-link: missing sub:// payload"))?;
    if !inner_scheme.eq_ignore_ascii_case("sub") {
        return Err(parse_err(
            "malformed shadowrocket deep-link: expected sub:// payload",
        ));
    }
    unpack_sub_payload(payload, true)
}

fn unpack_sub_payload(payload: &str, allow_plain_url: bool) -> Result<String, ConfigError> {
    let trimmed = payload.trim();
    if trimmed.is_empty() {
        return Err(parse_err("malformed sub:// deep-link: empty payload"));
    }
    if allow_plain_url
        && (trimmed.len() >= 7 && trimmed[..7].eq_ignore_ascii_case("http://")
            || trimmed.len() >= 8 && trimmed[..8].eq_ignore_ascii_case("https://"))
    {
        return Ok(trimmed.to_string());
    }
    let b64_part = trimmed.split(['#', '?']).next().unwrap_or("");
    if b64_part.is_empty() || b64_part.chars().any(char::is_whitespace) {
        return Err(parse_err(
            "malformed sub:// deep-link: invalid base64 payload",
        ));
    }
    decode_base64_flexible(b64_part)
        .ok_or_else(|| parse_err("malformed sub:// deep-link: invalid base64 encoding"))
}

fn percent_decode_strict(input: &str) -> Result<String, ConfigError> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let (Some(&h), Some(&l)) = (bytes.get(i + 1), bytes.get(i + 2)) else {
                return Err(parse_err("malformed percent-encoding in deep-link"));
            };
            let (Some(hi), Some(lo)) = (hex_val(h), hex_val(l)) else {
                return Err(parse_err("malformed percent-encoding in deep-link"));
            };
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|_| parse_err("deep-link URL is not valid UTF-8"))
}

const fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn validate_unpacked_http_url(candidate: &str) -> Result<String, ConfigError> {
    let url = candidate.trim();
    if url.is_empty() || url.len() > MAX_SUBSCRIPTION_URL_LEN {
        return Err(parse_err(
            "unpacked subscription URL length is out of bounds",
        ));
    }
    if has_control_char(url) || url.contains('\\') || url.chars().any(char::is_whitespace) {
        return Err(parse_err(
            "unpacked subscription URL contains forbidden characters",
        ));
    }
    let (scheme_raw, after_scheme) = url
        .split_once("://")
        .ok_or_else(|| parse_err("unpacked subscription URL must use http:// or https://"))?;
    if !scheme_raw.eq_ignore_ascii_case("http") && !scheme_raw.eq_ignore_ascii_case("https") {
        return Err(parse_err(
            "only http:// and https:// subscription URLs are allowed",
        ));
    }
    let authority = after_scheme.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return Err(parse_err("unpacked subscription URL has invalid authority"));
    }
    Ok(url.to_string())
}

#[cfg(test)]
mod tests {
    use base64::Engine;
    use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};

    use super::*;

    const SECRET: &str = "tok_live_secret_987654321";

    #[test]
    fn unpacks_clash_variants_shadowrocket_and_sub_base64_with_trimming() {
        let target = "https://sub.example.com/api/v1/client?token=abc123&flag=clash";
        let enc =
            "https%3A%2F%2Fsub.example.com%2Fapi%2Fv1%2Fclient%3Ftoken%3Dabc123%26flag%3Dclash";
        for (prefix, kind) in [
            (
                "clash://install-config?url=",
                SubscriptionDeepLinkKind::Clash,
            ),
            (
                "clashx://install-config?url=",
                SubscriptionDeepLinkKind::ClashX,
            ),
            (
                "clash-verge://install-config/?name=D&url=",
                SubscriptionDeepLinkKind::ClashVerge,
            ),
        ] {
            let res =
                unwrap_subscription_deeplink(&format!(" \r\n {prefix}{enc}&name=T \n\t ")).unwrap();
            assert_eq!((res.kind, res.url.as_str()), (kind, target));
            assert!(!format!("{res:?}").contains("abc123"));
        }
        let b64 = STANDARD.encode(target);
        for (raw, kind) in [
            (
                format!("\n shadowrocket://add/sub://{b64}?remark=D \n"),
                SubscriptionDeepLinkKind::Shadowrocket,
            ),
            (
                format!(" shadowrocket://add/sub://{target} \r\n"),
                SubscriptionDeepLinkKind::Shadowrocket,
            ),
            (
                format!(" sub://{}#MyNodes \n", URL_SAFE_NO_PAD.encode(target)),
                SubscriptionDeepLinkKind::SubBase64,
            ),
            (format!("\n {target} \n"), SubscriptionDeepLinkKind::Direct),
        ] {
            let res = unwrap_subscription_deeplink(&raw).unwrap();
            assert_eq!((res.kind, res.url.as_str()), (kind, target));
        }
    }

    #[test]
    fn malformed_deeplinks_fail_closed_with_zero_token_leakage() {
        for raw in [
            "".into(),
            " \r\n ".into(),
            format!("clash://install-config?name={SECRET}"),
            format!("clash://evil?url=https%3A%2F%2Fexample.com%2F{SECRET}"),
            format!("clash://install-config?url=https%ZZexample.com/{SECRET}"),
            format!("clash://install-config?url=file%3A%2F%2F%2Fetc%2Fpasswd%3F{SECRET}"),
            format!("clash://install-config?url=clash%3A%2F%2Finstall-config%3Furl%3D{SECRET}"),
            format!("shadowrocket://add/http://example.com/{SECRET}"),
            format!("shadowrocket://other/sub://{SECRET}"),
            format!("sub://!!!not-valid-base64-{SECRET}!!!"),
            format!(
                "sub://{}",
                STANDARD.encode(format!("gopher://example.com/{SECRET}"))
            ),
            format!("https://user:{SECRET}@example.com/sub"),
            format!("https://example.com/sub?t={SECRET}\nX-Inject: 1"),
            format!("ftp://example.com/sub?t={SECRET}"),
        ] {
            let msg = unwrap_subscription_deeplink(&raw).unwrap_err().to_string();
            assert!(
                !msg.contains(SECRET) && !msg.contains("passwd"),
                "leaked: {msg}"
            );
        }
    }

    #[test]
    fn ssrf_internal_targets_inside_deeplinks_are_rejected_and_redacted() {
        for host in [
            "127.0.0.1:8080",
            "localhost:8080",
            "10.0.0.1",
            "172.16.0.5",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "198.18.0.1",
            "[::1]",
            "[::ffff:127.0.0.1]",
            "[fe80::1]",
            "2130706433",
            "0x7f000001",
        ] {
            let target = format!("http://{host}/latest/meta-data?t={SECRET}");
            let b64 = STANDARD.encode(&target);
            for w in [
                format!("sub://{b64}"),
                format!("shadowrocket://add/sub://{b64}"),
                format!("shadowrocket://add/sub://{target}"),
            ] {
                let msg = unwrap_subscription_deeplink(&w).unwrap_err().to_string();
                assert!(
                    !msg.contains(SECRET) && !msg.contains("meta-data"),
                    "leaked: {msg}"
                );
            }
        }
        let lb = format!("sub://{}", STANDARD.encode("http://127.0.0.1:9090/sub"));
        assert!(unwrap_subscription_deeplink_with_loopback(&lb, true).is_ok());
        let meta = format!("sub://{}", STANDARD.encode("http://169.254.169.254/latest"));
        assert!(unwrap_subscription_deeplink_with_loopback(&meta, true).is_err());
    }
}
