//! Key-value secret, node-host, and Authorization header redactors & verifiers for `FeedbackSanitizer`.

use crate::feedback::sanitizer_tokens::is_strict_redacted_placeholder;
use crate::feedback::schema::RedactionReport;

pub(crate) const SENSITIVE_KV_KEYS: &[&str] = &[
    "encryption_key",
    "preshared_key",
    "shared_secret",
    "client_secret",
    "session_token",
    "refresh_token",
    "presharedkey",
    "access_token",
    "signing_key",
    "private_key",
    "credentials",
    "authorization",
    "privatekey",
    "secret_key",
    "access_key",
    "credential",
    "auth_token",
    "set-cookie",
    "x-api-key",
    "id_token",
    "password",
    "api_key",
    "apikey",
    "passwd",
    "secret",
    "cookie",
    "token",
    "uuid",
    "pass",
    "auth",
    "pwd",
    "psk",
    "jwt",
    "key",
];

pub(crate) const NODE_HOST_KV_KEYS: &[&str] = &[
    "destination",
    "proxy_host",
    "server_name",
    "peer_host",
    "hostname",
    "endpoint",
    "upstream",
    "address",
    "server",
    "remote",
    "target",
    "dest",
    "host",
    "peer",
    "addr",
    "sni",
    "dst",
];

pub(crate) fn redact_auth_headers(input: &str, report: &mut RedactionReport) -> String {
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    while i < input.len() {
        let slice = &input[i..];
        let prev_is_ident = prev_char_is_ident(input, i);
        if !prev_is_ident && let Some(val_start) = match_auth_prefix(slice) {
            let end = scan_value_end(slice, val_start);
            let val = &slice[val_start..end];
            if !val.is_empty() && !is_strict_redacted_placeholder(val) {
                out.push_str("[REDACTED_AUTH]");
                report.secrets_and_keys_stripped += 1;
                i += end;
                continue;
            }
        }
        let ch = slice.chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

pub(crate) fn has_unredacted_auth_header(input: &str) -> bool {
    let mut i = 0usize;
    while i < input.len() {
        let slice = &input[i..];
        if !prev_char_is_ident(input, i)
            && let Some(val_start) = match_auth_prefix(slice)
        {
            let end = scan_value_end(slice, val_start);
            let val = &slice[val_start..end];
            if !val.is_empty() && !is_strict_redacted_placeholder(val) {
                return true;
            }
        }
        let ch = slice.chars().next().unwrap();
        i += ch.len_utf8();
    }
    false
}

pub(crate) fn redact_sensitive_kv(
    input: &str,
    keys: &[&str],
    tag: &str,
    is_secret: bool,
    report: &mut RedactionReport,
) -> String {
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    while i < input.len() {
        let slice = &input[i..];
        if !prev_char_is_ident(input, i)
            && let Some((klen, sep_end)) = match_kv_prefix(slice, keys)
        {
            let val_end = scan_kv_value_end(slice, sep_end);
            let val_raw = slice[sep_end..val_end].trim().trim_matches(['"', '\'']);
            if !val_raw.is_empty() && !is_strict_redacted_placeholder(val_raw) {
                out.push_str(&slice[..klen]);
                out.push('=');
                out.push_str(tag);
                if is_secret {
                    report.secrets_and_keys_stripped += 1;
                } else {
                    report.ips_and_hosts_stripped += 1;
                }
                i += val_end;
                continue;
            }
        }
        let ch = slice.chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

pub(crate) fn has_unredacted_sensitive_kv(input: &str) -> bool {
    for keys in [SENSITIVE_KV_KEYS, NODE_HOST_KV_KEYS] {
        let mut i = 0usize;
        while i < input.len() {
            let slice = &input[i..];
            if !prev_char_is_ident(input, i)
                && let Some((_, sep_end)) = match_kv_prefix(slice, keys)
            {
                let val_end = scan_kv_value_end(slice, sep_end);
                let val_raw = slice[sep_end..val_end].trim().trim_matches(['"', '\'']);
                if !val_raw.is_empty() && !is_strict_redacted_placeholder(val_raw) {
                    return true;
                }
            }
            let ch = slice.chars().next().unwrap();
            i += ch.len_utf8();
        }
    }
    false
}

fn prev_char_is_ident(input: &str, idx: usize) -> bool {
    idx > 0
        && input[..idx]
            .chars()
            .next_back()
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn match_auth_prefix(slice: &str) -> Option<usize> {
    let bytes = slice.as_bytes();
    let base_len = if bytes
        .get(..6)
        .is_some_and(|b| b.eq_ignore_ascii_case(b"bearer"))
    {
        6
    } else if bytes
        .get(..5)
        .is_some_and(|b| b.eq_ignore_ascii_case(b"basic"))
    {
        5
    } else {
        return None;
    };
    let after = &slice[base_len..];
    let ws_len = after.len() - after.trim_start_matches([' ', '\t']).len();
    if ws_len == 0 {
        return None;
    }
    Some(base_len + ws_len)
}

fn match_kv_prefix(slice: &str, keys: &[&str]) -> Option<(usize, usize)> {
    let bytes = slice.as_bytes();
    for key in keys {
        if bytes
            .get(..key.len())
            .is_some_and(|b| b.eq_ignore_ascii_case(key.as_bytes()))
        {
            let after = &slice[key.len()..];
            let trimmed_q = after
                .strip_prefix('"')
                .or_else(|| after.strip_prefix('\''))
                .unwrap_or(after);
            let q_skip = after.len() - trimmed_q.len();
            let ws1 = trimmed_q.len() - trimmed_q.trim_start_matches([' ', '\t']).len();
            let sep_slice = &trimmed_q[ws1..];
            if sep_slice.starts_with('=') || sep_slice.starts_with(':') {
                let after_sep = &sep_slice[1..];
                let ws2 = after_sep.len() - after_sep.trim_start_matches([' ', '\t']).len();
                return Some((key.len(), key.len() + q_skip + ws1 + 1 + ws2));
            }
        }
    }
    None
}

fn scan_kv_value_end(slice: &str, start: usize) -> usize {
    let rest = &slice[start..];
    if let Some(after_q) = rest.strip_prefix('"') {
        return after_q.find('"').map_or(slice.len(), |c| start + 1 + c + 1);
    }
    if let Some(after_q) = rest.strip_prefix('\'') {
        return after_q
            .find('\'')
            .map_or(slice.len(), |c| start + 1 + c + 1);
    }
    scan_value_end(slice, start)
}

fn scan_value_end(slice: &str, start: usize) -> usize {
    let mut end = start;
    let mut bracket_depth = 0usize;
    for (off, ch) in slice[start..].char_indices() {
        if ch == '[' {
            bracket_depth += 1;
        } else if ch == ']' {
            if bracket_depth == 0 {
                break;
            }
            bracket_depth -= 1;
        } else if ch.is_whitespace() || matches!(ch, ',' | ';' | '&' | '"' | '\'' | ')' | '}') {
            break;
        }
        end = start + off + ch.len_utf8();
    }
    end
}
