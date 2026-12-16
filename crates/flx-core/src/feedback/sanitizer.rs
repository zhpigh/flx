//! Fail-closed local feedback sanitizer (zero external regex dependencies).
//!
//! Strips subscription URLs & `?token=`, proxy share URIs, node server domains/IPs,
//! Bearer/Basic tokens, passwords, WireGuard private keys, PEM blocks, JWTs, UUIDs,
//! local `/Users/<name>/` paths, and IPv4/IPv6 addresses, followed by independent verification.

use crate::feedback::sanitizer_kv::{
    NODE_HOST_KV_KEYS, SENSITIVE_KV_KEYS, redact_auth_headers, redact_sensitive_kv,
};
use crate::feedback::sanitizer_tokens::{
    has_unredacted_user_path, is_jwt_token, is_non_loopback_ipv4, is_non_loopback_ipv6,
    is_wg_base64_key, redact_paths_and_user, redact_tokens_ips_and_hosts,
    replace_ascii_case_insensitive,
};
use crate::feedback::schema::RedactionReport;

const PROXY_SCHEMES: &[&str] = &[
    "vmess://",
    "vless://",
    "trojan://",
    "ss://",
    "ssr://",
    "hysteria2://",
    "hysteria://",
    "hy2://",
    "tuic://",
    "wireguard://",
    "wg://",
    "socks5://",
    "socks://",
];

/// Deterministic fail-closed local sanitizer with optional runtime host/subscription hints.
#[derive(Debug, Clone)]
pub struct FeedbackSanitizer {
    known_sensitive_terms: Vec<String>,
    os_home: Option<String>,
    os_user: Option<String>,
}

impl Default for FeedbackSanitizer {
    fn default() -> Self {
        Self::new(Vec::new())
    }
}

impl FeedbackSanitizer {
    /// Construct a sanitizer preloaded with known node server domains/IPs and subscription URLs.
    pub fn new(known_terms: Vec<String>) -> Self {
        let mut terms: Vec<String> = known_terms
            .into_iter()
            .map(|t| t.trim().to_string())
            .filter(|t| t.len() >= 3)
            .collect();
        terms.sort_by_key(|b| std::cmp::Reverse(b.len()));
        terms.dedup();
        let os_home = std::env::var("HOME")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| s.len() >= 4);
        let os_user = std::env::var("USER")
            .or_else(|_| std::env::var("LOGNAME"))
            .or_else(|_| std::env::var("USERNAME"))
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| s.len() >= 3);
        Self {
            known_sensitive_terms: terms,
            os_home,
            os_user,
        }
    }

    /// Add extra known sensitive hosts, subscription URLs, or credentials to strip.
    pub fn with_extra_terms(mut self, extra: impl IntoIterator<Item = String>) -> Self {
        self.known_sensitive_terms.extend(
            extra
                .into_iter()
                .map(|s| s.trim().to_string())
                .filter(|s| s.len() >= 3),
        );
        self.known_sensitive_terms
            .sort_by_key(|b| std::cmp::Reverse(b.len()));
        self.known_sensitive_terms.dedup();
        self
    }

    /// Sanitize `input` deterministically, returning `(sanitized_text, RedactionReport)`.
    pub fn sanitize_text(&self, input: &str, max_chars: usize) -> (String, RedactionReport) {
        let mut report = RedactionReport::default();
        let mut text = strip_control_chars(input);

        text = redact_pem_blocks(&text, &mut report);
        text = redact_urls_and_proxy_uris(&text, &mut report);
        text = redact_known_terms(&text, &self.known_sensitive_terms, &mut report);
        text = redact_auth_headers(&text, &mut report);
        text = redact_sensitive_kv(
            &text,
            SENSITIVE_KV_KEYS,
            "[REDACTED_SECRET]",
            true,
            &mut report,
        );
        text = redact_sensitive_kv(
            &text,
            NODE_HOST_KV_KEYS,
            "[REDACTED_NODE_HOST]",
            false,
            &mut report,
        );
        text = redact_paths_and_user(
            &text,
            self.os_home.as_deref(),
            self.os_user.as_deref(),
            &mut report,
        );
        text = redact_tokens_ips_and_hosts(&text, &mut report);

        if text.chars().count() > max_chars {
            text = text.chars().take(max_chars).collect();
        }
        report.total_redactions = report.urls_and_subs_stripped
            + report.secrets_and_keys_stripped
            + report.paths_and_users_stripped
            + report.ips_and_hosts_stripped;
        (text, report)
    }

    /// Independent fail-closed verification pass over final serialized text/JSON.
    pub fn verify_clean(&self, serialized: &str) -> Result<(), String> {
        let lower = serialized.to_ascii_lowercase();
        for scheme in PROXY_SCHEMES {
            if lower.contains(scheme) {
                return Err(format!("unredacted proxy URI scheme detected: {scheme}"));
            }
        }
        if lower.contains("http://") || lower.contains("https://") {
            return Err("unredacted http/https URL detected in sanitized payload".to_string());
        }
        if lower.contains("?token=") || lower.contains("&token=") {
            return Err("unredacted query token parameter detected".to_string());
        }
        if lower.contains("-----begin ") {
            return Err("unredacted PEM key block detected".to_string());
        }
        if lower.contains("bearer ") && !lower.contains("[redacted_auth]") {
            return Err("unredacted Bearer authorization token detected".to_string());
        }
        if let Some(ref home) = self.os_home
            && serialized.contains(home.as_str())
        {
            return Err("unredacted local HOME path detected".to_string());
        }
        if has_unredacted_user_path(serialized) {
            return Err("unredacted local user home path detected".to_string());
        }
        for term in &self.known_sensitive_terms {
            if term.len() >= 4 && lower.contains(&term.to_ascii_lowercase()) {
                return Err(
                    "known sensitive host or subscription term remained in payload".to_string(),
                );
            }
        }
        for raw_tok in
            serialized.split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ',' | ';'))
        {
            let tok = raw_tok.trim_matches(|c: char| {
                matches!(
                    c,
                    '"' | '\'' | ',' | ';' | '(' | ')' | '[' | ']' | '{' | '}' | '<' | '>'
                )
            });
            if tok.is_empty() || tok.starts_with("[REDACTED") {
                continue;
            }
            if is_non_loopback_ipv4(tok) || is_non_loopback_ipv6(tok) {
                return Err("unredacted non-loopback IP address detected".to_string());
            }
            if is_wg_base64_key(tok) || is_jwt_token(tok) {
                return Err("unredacted key or JWT token detected".to_string());
            }
        }
        Ok(())
    }
}

fn strip_control_chars(s: &str) -> String {
    s.chars()
        .filter(|&c| c == '\n' || c == '\t' || !c.is_control())
        .collect()
}

fn redact_pem_blocks(input: &str, report: &mut RedactionReport) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find("-----BEGIN ") {
        out.push_str(&rest[..start]);
        let after_start = &rest[start..];
        if let Some(end_marker) = after_start.find("-----END ") {
            let tail = &after_start[end_marker..];
            let block_end = tail
                .find("-----\n")
                .map(|i| end_marker + i + 6)
                .or_else(|| tail.find("-----").map(|i| end_marker + i + 5))
                .unwrap_or(after_start.len());
            out.push_str("[REDACTED_PRIVATE_KEY]");
            report.secrets_and_keys_stripped += 1;
            rest = &after_start[block_end..];
        } else {
            out.push_str("[REDACTED_PRIVATE_KEY]");
            report.secrets_and_keys_stripped += 1;
            rest = "";
        }
    }
    out.push_str(rest);
    out
}

fn redact_known_terms(input: &str, terms: &[String], report: &mut RedactionReport) -> String {
    let mut current = input.to_string();
    for term in terms {
        if term.len() < 3 {
            continue;
        }
        let replacement = if term.contains("://") {
            "[REDACTED_SUB_URL]"
        } else {
            "[REDACTED_NODE_HOST]"
        };
        let (next, hits) = replace_ascii_case_insensitive(&current, term, replacement);
        if hits > 0 {
            if term.contains("://") {
                report.urls_and_subs_stripped += hits;
            } else {
                report.ips_and_hosts_stripped += hits;
            }
            current = next;
        }
    }
    current
}

fn redact_urls_and_proxy_uris(input: &str, report: &mut RedactionReport) -> String {
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    while i < input.len() {
        let slice = &input[i..];
        if let Some(scheme_len) = match_uri_scheme(slice) {
            let end = scan_uri_end(slice, scheme_len);
            let lower = slice[..end].to_ascii_lowercase();
            let tag = if PROXY_SCHEMES.iter().any(|s| lower.starts_with(s)) {
                "[REDACTED_PROXY_URI]"
            } else if lower.contains("token=")
                || lower.contains("secret=")
                || lower.contains("subscribe")
                || lower.contains("/sub")
                || lower.contains('@')
            {
                "[REDACTED_SUB_URL]"
            } else {
                "[REDACTED_URL]"
            };
            out.push_str(tag);
            report.urls_and_subs_stripped += 1;
            i += end;
        } else if let Some(ch) = slice.chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

fn match_uri_scheme(slice: &str) -> Option<usize> {
    let head: String = slice
        .chars()
        .take(14)
        .collect::<String>()
        .to_ascii_lowercase();
    if head.starts_with("https://") {
        return Some(8);
    }
    if head.starts_with("http://") {
        return Some(7);
    }
    PROXY_SCHEMES
        .iter()
        .find(|s| head.starts_with(**s))
        .map(|s| s.len())
}

fn scan_uri_end(slice: &str, start: usize) -> usize {
    let mut end = start;
    for (off, ch) in slice[start..].char_indices() {
        if ch.is_whitespace() || matches!(ch, '"' | '\'' | '<' | '>' | ')' | ']' | '}' | ',') {
            break;
        }
        end = start + off + ch.len_utf8();
    }
    end
}
