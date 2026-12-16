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

/// Returns `true` for any non-globally-routable IPv6 address (shared across SSRF, Bootstrap DNS,
/// and DNS watchdog): loopback, unspecified, multicast, ULA (`fc00::/7`), link-local (`fe80::/10`),
/// site-local (`fec0::/10`), NAT64 (`64:ff9b::/96` & `64:ff9b:1::/48`), IPv4-compat (`::/96`),
/// IPv4-mapped (`::ffff:0:0/96`), IPv4-translated SIIT (`::ffff:0:0:0/96`), 6to4 (`2002::/16`),
/// Teredo (`2001::/32`), Discard (`100::/64`), Benchmark (`2001:2::/48`), Doc (`2001:db8::/32`),
/// and ORCHID (`2001:10::/28` & `2001:20::/28`).
pub const fn is_non_global_ipv6(v6: Ipv6Addr) -> bool {
    let s = v6.segments();
    let zero_hi4 = s[0] == 0 && s[1] == 0 && s[2] == 0 && s[3] == 0;
    let is_ipv4_mapped = zero_hi4 && s[4] == 0 && s[5] == 0xffff;
    let is_ipv4_translated_siit = zero_hi4 && s[4] == 0xffff && s[5] == 0;
    let is_ula = (s[0] & 0xfe00) == 0xfc00;
    let is_link_local = (s[0] & 0xffc0) == 0xfe80;
    let is_site_local = (s[0] & 0xffc0) == 0xfec0;
    let is_6to4 = s[0] == 0x2002;
    let is_teredo = s[0] == 0x2001 && s[1] == 0x0000;
    let is_discard = s[0] == 0x0100 && s[1] == 0 && s[2] == 0 && s[3] == 0;
    let is_benchmark = s[0] == 0x2001 && s[1] == 0x0002 && s[2] == 0x0000;
    let is_doc = s[0] == 0x2001 && s[1] == 0x0db8;
    let is_orchid = s[0] == 0x2001 && ((s[1] & 0xfff0) == 0x0010 || (s[1] & 0xfff0) == 0x0020);
    v6.is_loopback()
        || v6.is_unspecified()
        || v6.is_multicast()
        || is_ula
        || is_link_local
        || is_site_local
        || is_nat64_v6(v6)
        || is_ipv4_compat_v6(v6)
        || is_ipv4_mapped
        || is_ipv4_translated_siit
        || is_6to4
        || is_teredo
        || is_discard
        || is_benchmark
        || is_doc
        || is_orchid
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
        if ipv6.contains('%') || ipv6.ends_with('.') || ipv6.parse::<Ipv6Addr>().is_err() {
            return Err(bad("invalid IPv6 literal or forbidden zone identifier"));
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
