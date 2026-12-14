//! Canonical URL/target host extraction with fail-closed control-character & smuggling defense (L-011 / L-014).

use std::net::IpAddr;

use crate::safety::GuardrailError;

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

/// Canonical URL/target host extractor shared by Anti-Self-Lockout pin checks, `intent.connect`,
/// `diagnose`, and Liquid Mesh routing.
///
/// Rejects `\r`, `\n`, `\0`, all ASCII/Unicode control characters, invisible format chars,
/// and any surrounding/embedded whitespace BEFORE trimming or stripping `userinfo@` (L-011 / L-014).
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

    let after_scheme = raw.split_once("://").map(|(_, rest)| rest).unwrap_or(raw);
    let authority = after_scheme.split(['/', '?', '#']).next().unwrap_or("");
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
            if port_s.parse::<u16>().is_err() {
                return Err(bad("invalid port after IPv6 bracket"));
            }
        } else if !after.is_empty() {
            return Err(bad("invalid suffix after IPv6 bracket"));
        }
        ipv6
    } else if hostport.parse::<IpAddr>().is_ok() {
        hostport
    } else if let Some((h, port_s)) = hostport.rsplit_once(':') {
        if h.contains(':') || port_s.parse::<u16>().is_err() {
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
