//! Key-value secret, node-host, and Authorization header redactors for `FeedbackSanitizer`.

use crate::feedback::schema::RedactionReport;

pub(crate) const SENSITIVE_KV_KEYS: &[&str] = &[
    "private_key",
    "privatekey",
    "preshared_key",
    "presharedkey",
    "access_token",
    "refresh_token",
    "auth_token",
    "api_key",
    "apikey",
    "x-api-key",
    "authorization",
    "password",
    "passwd",
    "secret",
    "token",
    "cookie",
    "set-cookie",
    "uuid",
];

pub(crate) const NODE_HOST_KV_KEYS: &[&str] =
    &["server", "sni", "peer_host", "endpoint", "proxy_host"];

pub(crate) fn redact_auth_headers(input: &str, report: &mut RedactionReport) -> String {
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    while i < input.len() {
        let slice = &input[i..];
        let head: String = slice
            .chars()
            .take(8)
            .collect::<String>()
            .to_ascii_lowercase();
        let plen = if head.starts_with("bearer ") {
            Some(7)
        } else if head.starts_with("basic ") {
            Some(6)
        } else {
            None
        };
        if let Some(p) = plen {
            let end = scan_value_end(slice, p);
            if end > p {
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
        let prev_is_ident = i > 0
            && input[..i]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
        if !prev_is_ident && let Some((klen, sep_end)) = match_kv_prefix(slice, keys) {
            let val_end = scan_kv_value_end(slice, sep_end);
            let val_raw = slice[sep_end..val_end].trim();
            if !val_raw.is_empty() && !val_raw.starts_with("[REDACTED") {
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

fn match_kv_prefix(slice: &str, keys: &[&str]) -> Option<(usize, usize)> {
    let head: String = slice
        .chars()
        .take(24)
        .collect::<String>()
        .to_ascii_lowercase();
    for key in keys {
        if head.starts_with(key) {
            let after = &slice[key.len()..];
            let trimmed_q = after.strip_prefix('"').unwrap_or(after);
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
    scan_value_end(slice, start)
}

fn scan_value_end(slice: &str, start: usize) -> usize {
    let mut end = start;
    for (off, ch) in slice[start..].char_indices() {
        if ch.is_whitespace() || matches!(ch, ',' | ';' | '&' | '"' | '\'' | ')' | ']' | '}') {
            break;
        }
        end = start + off + ch.len_utf8();
    }
    end
}
