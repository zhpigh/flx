//! Canonical URL/target host extraction with fail-closed control-character & smuggling defense (L-011 / L-014).

use std::net::{IpAddr, Ipv6Addr};

use crate::safety::GuardrailError;

/// Returns `true` if `v6` falls inside RFC 6052 well-known NAT64 (`64:ff9b::/96`)
/// or RFC 8215 local-use NAT64 (`64:ff9b:1::/48`) prefixes (which embed IPv4 targets
/// such as `127.0.0.1` or RFC 1918 addresses and can bypass naive IPv6 SSRF checks).
pub const fn is_nat64_v6(v6: Ipv6Addr) -> bool {
    let s = v6.segments();
    s[0] == 0x0064
        && s[1] == 0xff9b
        && ((s[2] == 0 && s[3] == 0 && s[4] == 0 && s[5] == 0) || s[2] == 0x0001)
}

/// Returns `true` if `v6` falls inside the deprecated IPv4-compatible `::/96` prefix.
pub const fn is_ipv4_compat_v6(v6: Ipv6Addr) -> bool {
    let s = v6.segments();
    s[0] == 0 && s[1] == 0 && s[2] == 0 && s[3] == 0 && s[4] == 0 && s[5] == 0
}

/// Returns `true` for `localhost` or `*.localhost` (including trailing-dot FQDN forms like `localhost.`).
pub fn is_loopback_hostname(host: &str) -> bool {
    let norm = host.trim().trim_end_matches('.').to_ascii_lowercase();
    norm == "localhost" || norm.ends_with(".localhost")
}

/// Returns `true` if `raw` contains any ASCII control byte (`<= 0x1F` or `0x7F`),
/// C1 control (`\u{0080}..=\u{009F}` including `\u{0085}`), whitespace (`' '`, `\t`, `\r`, `\n`,
/// `\u{00A0}`, `\u{2028}`, `\u{2029}`, `\u{3000}`, etc.), or invisible format character
/// (`\u{FEFF}`, zero-width/bidi controls).
pub fn contains_forbidden_host_char(raw: &str) -> bool {
    raw.chars().any(|c| {
        let cp = c as u32;
        cp <= 0x1F
            || cp == 0x7F
            || c.is_control()
            || c.is_whitespace()
            || matches!(
                c,
                '\u{0085}'
                    | '\u{2028}'
                    | '\u{2029}'
                    | '\u{FEFF}'
                    | '\u{200B}'..='\u{200F}'
                    | '\u{202A}'..='\u{202E}'
                    | '\u{2060}'..='\u{206F}'
            )
    })
}

/// Strictly parse a decimal TCP/UDP port in `1..=65535` (RSI #14):
/// rejects empty strings, signs (`+80`, `-80`), leading zeros (`0`, `080`), and non-ASCII digits.
pub fn parse_strict_port(port_s: &str) -> Option<u16> {
    if port_s.is_empty() || port_s.starts_with('0') || !port_s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let port = port_s.parse::<u16>().ok()?;
    (port > 0).then_some(port)
}

/// Canonical URL/target host extractor shared by Anti-Self-Lockout pin checks, `intent.connect`,
/// `diagnose`, and Liquid Mesh routing.
///
/// Rejects `\r`, `\n`, `\0`, all ASCII/Unicode control characters, invisible format chars,
/// any surrounding/embedded whitespace, backslashes (`\`), ambiguous multi-`@` userinfo,
/// and non-canonical ports (`:0`, `:+80`, `:080`, empty `:`) BEFORE stripping `userinfo@` (L-011 / L-014 / RSI #14).
pub fn extract_canonical_host(raw: &str) -> Result<String, GuardrailError> {
    let bad = |msg: &str| GuardrailError::invalid_argument("target", msg);
    if raw.is_empty() {
        return Err(bad("target host cannot be empty"));
    }
    if contains_forbidden_host_char(raw) {
        return Err(bad(
            "target contains forbidden control, whitespace, or invisible Unicode characters",
        ));
    }
    if raw.contains('\\') {
        return Err(bad("target must not contain backslash characters"));
    }

    let after_scheme = raw.split_once("://").map(|(_, rest)| rest).unwrap_or(raw);
    let authority = after_scheme.split(['/', '?', '#']).next().unwrap_or("");
    if authority.matches('@').count() > 1 {
        return Err(bad(
            "target authority must not contain multiple '@' characters",
        ));
    }
    let hostport = authority
        .rsplit_once('@')
        .map(|(_, hp)| hp)
        .unwrap_or(authority);
    if hostport.is_empty() {
        return Err(bad("missing host in target"));
    }

    let host = if let Some(rest) = hostport.strip_prefix('[') {
        let (ipv6, after) = rest
            .split_once(']')
            .ok_or_else(|| bad("unclosed IPv6 bracket"))?;
        if let Some(port_s) = after.strip_prefix(':') {
            if parse_strict_port(port_s).is_none() {
                return Err(bad("invalid port after IPv6 bracket"));
            }
        } else if !after.is_empty() {
            return Err(bad("invalid suffix after IPv6 bracket"));
        }
        if ipv6.ends_with('.') {
            return Err(bad("IPv6 literal must not end with trailing dot"));
        }
        ipv6
    } else if hostport.parse::<IpAddr>().is_ok() {
        hostport
    } else if let Some((h, port_s)) = hostport.rsplit_once(':') {
        if h.contains(':') || parse_strict_port(port_s).is_none() {
            return Err(bad("invalid host:port or unbracketed IPv6 with port"));
        }
        h
    } else {
        hostport
    };

    let canonical = host.trim_end_matches('.');
    if canonical.is_empty() || contains_forbidden_host_char(canonical) {
        return Err(bad("empty or malformed target host"));
    }
    Ok(canonical.to_string())
}
