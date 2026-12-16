//! Pure-Rust token, IPv4/IPv6, host:port, WireGuard key, JWT, UUID, and path redaction helpers.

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

pub(crate) fn redact_paths_and_user(
    input: &str,
    os_home: Option<&str>,
    os_user: Option<&str>,
    report: &mut RedactionReport,
) -> String {
    let mut text = input.to_string();
    if let Some(home) = os_home {
        let (next, hits) = replace_exact(&text, home, "[REDACTED_HOME]");
        report.paths_and_users_stripped += hits;
        text = next;
    }
    for prefix in ["/Users/", "/home/", "C:\\Users\\", "C:/Users/"] {
        text = redact_user_dir_prefix(&text, prefix, report);
    }
    if let Some(user) = os_user
        && user.len() >= 3
    {
        let (next, hits) = redact_standalone_user(&text, user);
        report.paths_and_users_stripped += hits;
        text = next;
    }
    text
}

fn redact_user_dir_prefix(input: &str, prefix: &str, report: &mut RedactionReport) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(idx) = rest.find(prefix) {
        out.push_str(&rest[..idx]);
        let after = &rest[idx + prefix.len()..];
        if let Some(stripped) = after.strip_prefix("[REDACTED_USER]") {
            out.push_str(prefix);
            out.push_str("[REDACTED_USER]");
            rest = stripped;
            continue;
        }
        let user_end = after
            .find(|c: char| {
                c.is_whitespace()
                    || matches!(c, '/' | '\\' | '"' | '\'' | ',' | ';' | ')' | ']' | '}')
            })
            .unwrap_or(after.len());
        if user_end > 0 {
            out.push_str(prefix);
            out.push_str("[REDACTED_USER]");
            report.paths_and_users_stripped += 1;
            rest = &after[user_end..];
        } else {
            out.push_str(prefix);
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

fn redact_standalone_user(input: &str, user: &str) -> (String, usize) {
    let mut out = String::with_capacity(input.len());
    let mut hits = 0usize;
    let mut i = 0usize;
    while i < input.len() {
        if input[i..].starts_with(user) {
            let left_ok = i == 0
                || !input[..i]
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
            let right_idx = i + user.len();
            let right_ok = right_idx == input.len()
                || !input[right_idx..]
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
            if left_ok && right_ok {
                out.push_str("[REDACTED_USER]");
                hits += 1;
                i = right_idx;
                continue;
            }
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    (out, hits)
}

pub(crate) fn redact_tokens_ips_and_hosts(input: &str, report: &mut RedactionReport) -> String {
    let mut out = String::with_capacity(input.len());
    let mut start = 0usize;
    let mut in_token = false;
    for (idx, ch) in input.char_indices() {
        let is_sep = ch.is_whitespace()
            || matches!(
                ch,
                '"' | '\'' | ',' | ';' | '(' | ')' | '{' | '}' | '<' | '>'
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
    if tok.starts_with("[REDACTED") {
        return tok.to_string();
    }
    if SECRET_TOKEN_PREFIXES
        .iter()
        .any(|p| tok.starts_with(p) && tok.len() >= p.len() + 6)
        || is_jwt_token(tok)
    {
        report.secrets_and_keys_stripped += 1;
        return "[REDACTED_TOKEN]".to_string();
    }
    if is_wg_base64_key(tok) {
        report.secrets_and_keys_stripped += 1;
        return "[REDACTED_WG_KEY]".to_string();
    }
    if is_uuid_token(tok) {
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
    tok.to_string()
}

pub(crate) fn is_non_loopback_ipv4(tok: &str) -> bool {
    let host = tok.split(':').next().unwrap_or(tok);
    host.parse::<Ipv4Addr>()
        .is_ok_and(|ip| !ip.is_loopback() && !ip.is_unspecified())
}

pub(crate) fn is_non_loopback_ipv6(tok: &str) -> bool {
    let candidate = if let Some(inner) = tok.strip_prefix('[') {
        inner.split(']').next().unwrap_or("")
    } else {
        tok
    };
    candidate.contains(':')
        && candidate
            .parse::<Ipv6Addr>()
            .is_ok_and(|ip| !ip.is_loopback() && !ip.is_unspecified())
}

fn is_non_loopback_host_port(tok: &str) -> bool {
    let Some((host, port_str)) = tok.rsplit_once(':') else {
        return false;
    };
    let Ok(port) = port_str.parse::<u16>() else {
        return false;
    };
    if port == 0 || host.is_empty() || host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1"
    {
        return false;
    }
    host.contains('.')
        && host.len() >= 4
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
        && host
            .rsplit('.')
            .next()
            .is_some_and(|tld| tld.len() >= 2 && tld.bytes().all(|b| b.is_ascii_alphabetic()))
}

pub(crate) fn is_wg_base64_key(tok: &str) -> bool {
    tok.len() == 44
        && tok.ends_with('=')
        && tok[..43]
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'-' | b'_'))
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

fn is_uuid_token(tok: &str) -> bool {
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

pub(crate) fn has_unredacted_user_path(s: &str) -> bool {
    for prefix in ["/Users/", "/home/", "C:\\Users\\", "C:/Users/"] {
        let mut rest = s;
        while let Some(idx) = rest.find(prefix) {
            let after = &rest[idx + prefix.len()..];
            let Some(stripped) = after.strip_prefix("[REDACTED_USER]") else {
                return true;
            };
            rest = stripped;
        }
    }
    false
}

pub(crate) fn replace_exact(input: &str, needle: &str, replacement: &str) -> (String, usize) {
    let hits = input.matches(needle).count();
    if hits == 0 {
        return (input.to_string(), 0);
    }
    (input.replace(needle, replacement), hits)
}

pub(crate) fn replace_ascii_case_insensitive(
    input: &str,
    needle: &str,
    replacement: &str,
) -> (String, usize) {
    if needle.is_empty() {
        return (input.to_string(), 0);
    }
    let lower_in = input.to_ascii_lowercase();
    let lower_needle = needle.to_ascii_lowercase();
    if lower_in.len() != input.len() {
        return replace_exact(input, needle, replacement);
    }
    let mut out = String::with_capacity(input.len());
    let mut hits = 0usize;
    let mut pos = 0usize;
    while let Some(rel) = lower_in[pos..].find(&lower_needle) {
        out.push_str(&input[pos..pos + rel]);
        out.push_str(replacement);
        hits += 1;
        pos += rel + lower_needle.len();
    }
    out.push_str(&input[pos..]);
    (out, hits)
}
