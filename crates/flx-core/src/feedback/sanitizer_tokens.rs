//! Pure-Rust token, IPv4/IPv6/CIDR, host:port, bare hostname, WireGuard key, JWT, and UUID redaction helpers.

use std::net::{Ipv4Addr, Ipv6Addr};

use crate::feedback::schema::RedactionReport;

const SECRET_TOKEN_PREFIXES: &[&str] = &[
    "ghp_",
    "gho_",
    "ghu_",
    "ghs_",
    "github_pat_",
    "sk-",
    "xoxb-",
    "xoxp-",
    "AKIA",
];

const COMMON_TLDS: &[&str] = &[
    "com",
    "net",
    "org",
    "io",
    "co",
    "edu",
    "gov",
    "mil",
    "int",
    "info",
    "biz",
    "name",
    "pro",
    "xyz",
    "top",
    "vip",
    "icu",
    "club",
    "site",
    "online",
    "store",
    "tech",
    "app",
    "dev",
    "cloud",
    "network",
    "systems",
    "services",
    "link",
    "click",
    "one",
    "me",
    "tv",
    "cc",
    "gg",
    "ai",
    "ws",
    "pw",
    "to",
    "in",
    "cn",
    "hk",
    "tw",
    "jp",
    "kr",
    "sg",
    "us",
    "uk",
    "de",
    "fr",
    "nl",
    "ca",
    "au",
    "ru",
    "eu",
    "ch",
    "se",
    "it",
    "es",
    "pl",
    "br",
    "tr",
    "id",
    "vn",
    "th",
    "my",
    "ph",
    "nz",
    "ie",
    "at",
    "be",
    "dk",
    "fi",
    "no",
    "cz",
    "pt",
    "mx",
    "ar",
    "cl",
    "za",
    "il",
    "ae",
    "sa",
    "example",
    "local",
    "localhost",
    "internal",
    "lan",
    "home",
    "corp",
    "intranet",
    "private",
    "arpa",
    "onion",
    "test",
    "invalid",
    "mesh",
];

const SAFE_FILE_EXTS: &[&str] = &[
    "rs", "json", "jsonl", "toml", "yaml", "yml", "txt", "md", "log", "sock", "token", "bak",
    "tmp", "lock", "py", "js", "ts", "swift", "cpp", "java", "css", "html", "xml", "csv", "ini",
    "cfg", "conf", "exe", "dmg", "pkg", "deb", "rpm", "zip", "tar", "gz", "png", "jpg", "svg",
    "pdf", "so", "dylib", "dll",
];

pub(crate) fn is_strict_redacted_placeholder(s: &str) -> bool {
    let Some(inner) = s
        .strip_prefix("[REDACTED_")
        .and_then(|r| r.strip_suffix(']'))
    else {
        return false;
    };
    !inner.is_empty()
        && inner.bytes().any(|b| b.is_ascii_uppercase())
        && inner
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}

pub(crate) fn has_secret_token_prefix(tok: &str) -> bool {
    SECRET_TOKEN_PREFIXES
        .iter()
        .any(|p| tok.starts_with(p) && tok.len() >= p.len() + 6)
}

pub(crate) fn redact_tokens_ips_and_hosts(input: &str, report: &mut RedactionReport) -> String {
    let mut out = String::with_capacity(input.len());
    let mut start = 0usize;
    let mut in_token = false;
    for (idx, ch) in input.char_indices() {
        let is_sep = ch.is_whitespace()
            || !ch.is_ascii()
            || matches!(
                ch,
                '"' | '\'' | ',' | ';' | '&' | '(' | ')' | '{' | '}' | '<' | '>'
            );
        if is_sep {
            if in_token {
                out.push_str(&transform_token(&input[start..idx], report));
                in_token = false;
            }
            out.push(ch);
        } else if !in_token {
            start = idx;
            in_token = true;
        }
    }
    if in_token {
        out.push_str(&transform_token(&input[start..], report));
    }
    out
}

fn transform_token(tok: &str, report: &mut RedactionReport) -> String {
    let mut out = String::with_capacity(tok.len());
    let mut rest = tok;
    loop {
        let trimmed_dot = rest.trim_end_matches('.');
        if is_strict_redacted_placeholder(trimmed_dot) || is_wg_base64_key(trimmed_dot) {
            out.push_str(&transform_atomic_token(rest, report));
            break;
        }
        if let Some((lhs, rhs)) = rest.split_once('=') {
            out.push_str(&transform_atomic_token(lhs, report));
            out.push('=');
            rest = rhs;
        } else {
            out.push_str(&transform_atomic_token(rest, report));
            break;
        }
    }
    out
}

fn transform_atomic_token(tok: &str, report: &mut RedactionReport) -> String {
    let clean_secret = tok.trim_end_matches('.');
    if is_strict_redacted_placeholder(clean_secret) {
        return tok.to_string();
    }
    if has_secret_token_prefix(clean_secret) || is_jwt_token(clean_secret) {
        report.secrets_and_keys_stripped += 1;
        return "[REDACTED_TOKEN]".to_string();
    }
    if is_wg_base64_key(clean_secret) {
        report.secrets_and_keys_stripped += 1;
        return "[REDACTED_WG_KEY]".to_string();
    }
    if is_uuid_token(clean_secret) {
        report.secrets_and_keys_stripped += 1;
        return "[REDACTED_UUID]".to_string();
    }
    if is_non_loopback_ipv4(tok) {
        report.ips_and_hosts_stripped += 1;
        return "[REDACTED_IP]".to_string();
    }
    if is_non_loopback_ipv6(tok) {
        report.ips_and_hosts_stripped += 1;
        return "[REDACTED_IPV6]".to_string();
    }
    if is_non_loopback_host_port(tok) {
        report.ips_and_hosts_stripped += 1;
        return "[REDACTED_HOST_PORT]".to_string();
    }
    if is_bare_non_loopback_hostname(tok) {
        report.ips_and_hosts_stripped += 1;
        return "[REDACTED_HOST]".to_string();
    }
    tok.to_string()
}

pub(crate) fn is_non_loopback_ipv4(tok: &str) -> bool {
    let base = if let Some((addr, mask)) = tok.split_once('/') {
        let Ok(prefix) = mask.trim_end_matches('.').parse::<u8>() else {
            return false;
        };
        if prefix > 32 {
            return false;
        }
        addr
    } else {
        tok.split(':').next().unwrap_or(tok)
    };
    let host = base.trim_end_matches('.');
    host.parse::<Ipv4Addr>()
        .is_ok_and(|ip| !ip.is_loopback() && !ip.is_unspecified())
}

pub(crate) fn is_non_loopback_ipv6(tok: &str) -> bool {
    let mut candidate = if let Some(inner) = tok.strip_prefix('[') {
        inner.split(']').next().unwrap_or("")
    } else if let Some((addr, mask)) = tok.split_once('/') {
        let Ok(prefix) = mask.trim_end_matches('.').parse::<u8>() else {
            return false;
        };
        if prefix > 128 {
            return false;
        }
        addr
    } else {
        tok
    };
    if let Some((addr, _zone)) = candidate.split_once('%') {
        candidate = addr;
    }
    candidate = candidate.trim_end_matches('.');
    candidate.contains(':')
        && candidate
            .parse::<Ipv6Addr>()
            .is_ok_and(|ip| !ip.is_loopback() && !ip.is_unspecified())
}

pub(crate) fn is_non_loopback_host_port(tok: &str) -> bool {
    let Some((raw_host, port_str)) = tok.rsplit_once(':') else {
        return false;
    };
    let Ok(port) = port_str.trim_end_matches('.').parse::<u16>() else {
        return false;
    };
    let host = raw_host.trim_end_matches('.');
    if port == 0 || host.is_empty() || host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1"
    {
        return false;
    }
    let tld = host.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    if SAFE_FILE_EXTS.contains(&tld.as_str()) {
        return false;
    }
    is_valid_hostname_labels(host)
}

pub(crate) fn is_bare_non_loopback_hostname(tok: &str) -> bool {
    let host = tok.trim_end_matches('.');
    if host.len() < 4 || host.len() > 253 || host.eq_ignore_ascii_case("localhost") {
        return false;
    }
    if !is_valid_hostname_labels(host) {
        return false;
    }
    let labels: Vec<&str> = host.split('.').collect();
    let tld = labels.last().copied().unwrap_or("").to_ascii_lowercase();
    if SAFE_FILE_EXTS.contains(&tld.as_str()) {
        return false;
    }
    if COMMON_TLDS.contains(&tld.as_str()) {
        return true;
    }
    labels.len() >= 3
        && (2..=12).contains(&tld.len())
        && tld.bytes().all(|b| b.is_ascii_alphabetic())
}

fn is_valid_hostname_labels(host: &str) -> bool {
    if !host.contains('.') || !host.bytes().any(|b| b.is_ascii_alphabetic()) {
        return false;
    }
    let mut label_count = 0usize;
    let mut last_label = "";
    for label in host.split('.') {
        if label.is_empty() || label.len() > 63 {
            return false;
        }
        let b = label.as_bytes();
        if !b[0].is_ascii_alphanumeric() || !b[b.len() - 1].is_ascii_alphanumeric() {
            return false;
        }
        if !b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'-') {
            return false;
        }
        label_count += 1;
        last_label = label;
    }
    label_count >= 2 && last_label.len() >= 2 && last_label.bytes().all(|b| b.is_ascii_alphabetic())
}

pub(crate) fn is_wg_base64_key(tok: &str) -> bool {
    let b = tok.as_bytes();
    if b.len() == 44 && b[43] == b'=' {
        return b[..43]
            .iter()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'/' | b'-' | b'_'));
    }
    if b.len() == 43
        && b.iter()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'/' | b'-' | b'_'))
    {
        let has_dash_or_under = b.iter().any(|c| matches!(c, b'-' | b'_'));
        if !has_dash_or_under {
            return true;
        }
        let has_upper = b.iter().any(u8::is_ascii_uppercase);
        let has_lower = b.iter().any(u8::is_ascii_lowercase);
        return has_upper && has_lower;
    }
    false
}

pub(crate) fn is_jwt_token(tok: &str) -> bool {
    if !tok.starts_with("eyJ") || tok.len() < 30 {
        return false;
    }
    let mut parts = tok.split('.');
    matches!(
        (parts.next(), parts.next(), parts.next(), parts.next()),
        (Some(a), Some(b), Some(c), None) if a.len() >= 10 && b.len() >= 10 && c.len() >= 6
    )
}

pub(crate) fn is_uuid_token(tok: &str) -> bool {
    let b = tok.as_bytes();
    b.len() == 36
        && b[8] == b'-'
        && b[13] == b'-'
        && b[18] == b'-'
        && b[23] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| matches!(i, 8 | 13 | 18 | 23) || c.is_ascii_hexdigit())
}
