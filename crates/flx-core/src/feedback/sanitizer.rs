//! Fail-closed local feedback sanitizer (zero external regex dependencies).
//!
//! Strips subscription URLs & `?token=`, `clash://` & proxy share URIs (including percent-encoded
//! and comma-separated URLs), node server domains/IPs/CIDRs/bare hostnames, Bearer/Basic tokens,
//! KV secrets (`key=`, `jwt=`, `dst=`, etc.), padded & unpadded WireGuard keys, PEM blocks, JWTs,
//! UUIDs, and case-insensitive macOS/Linux/Windows user paths, followed by fail-closed verification.

use crate::feedback::sanitizer_kv::{
    NODE_HOST_KV_KEYS, SENSITIVE_KV_KEYS, has_unredacted_auth_header, has_unredacted_sensitive_kv,
    redact_auth_headers, redact_sensitive_kv,
};
use crate::feedback::sanitizer_paths::{
    has_unredacted_user_path, redact_paths_and_user, replace_ascii_case_insensitive,
};
use crate::feedback::sanitizer_tokens::{
    has_secret_token_prefix, is_bare_non_loopback_hostname, is_jwt_token,
    is_non_loopback_host_port, is_non_loopback_ipv4, is_non_loopback_ipv6,
    is_strict_redacted_placeholder, is_uuid_token, is_wg_base64_key, redact_tokens_ips_and_hosts,
};
use crate::feedback::sanitizer_uri::{
    percent_decode_bounded, redact_urls_and_proxy_uris, unescape_json_strings,
};
use crate::feedback::schema::RedactionReport;

const MAX_SANITIZE_INPUT_CHARS: usize = 8192;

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
    /// Construct a sanitizer preloaded with known node server domains/IPs, credentials, and sub URLs.
    pub fn new(known_terms: Vec<String>) -> Self {
        let mut terms: Vec<String> = known_terms
            .into_iter()
            .map(|t| t.trim().to_string())
            .filter(|t| t.len() >= 3)
            .collect();
        crate::compact_sort_by_key(&mut terms, |b| std::cmp::Reverse(b.len()));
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
        crate::compact_sort_by_key(&mut self.known_sensitive_terms, |b| {
            std::cmp::Reverse(b.len())
        });
        self.known_sensitive_terms.dedup();
        self
    }

    /// Sanitize `input` deterministically with bounded pre-scan truncation to prevent CPU/RAM DoS.
    pub fn sanitize_text(&self, input: &str, max_chars: usize) -> (String, RedactionReport) {
        let mut report = RedactionReport::default();
        let scan_cap = max_chars
            .saturating_mul(4)
            .clamp(512, MAX_SANITIZE_INPUT_CHARS);
        let mut text = strip_control_chars_bounded(input, scan_cap);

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

    /// Independent fail-closed verification pass over final serialized text/JSON
    /// (unescapes JSON `\\` and percent-encoding before inspecting every surface).
    pub fn verify_clean(&self, serialized: &str) -> Result<(), String> {
        let unescaped = unescape_json_strings(serialized);
        let decoded = percent_decode_bounded(&unescaped, 2);
        self.verify_surface(&unescaped)?;
        if decoded != unescaped {
            self.verify_surface(&decoded)?;
        }
        Ok(())
    }

    fn verify_surface(&self, surface: &str) -> Result<(), String> {
        let lower = surface.to_ascii_lowercase();
        if lower.contains("://") {
            return Err("unredacted URI scheme detected in sanitized payload".to_string());
        }
        if lower.contains("?token=") || lower.contains("&token=") {
            return Err("unredacted query token parameter detected".to_string());
        }
        if lower.contains("-----begin ") {
            return Err("unredacted PEM key block detected".to_string());
        }
        if has_unredacted_auth_header(surface) {
            return Err("unredacted Bearer/Basic authorization token detected".to_string());
        }
        if has_unredacted_sensitive_kv(surface) {
            return Err("unredacted sensitive key-value pair detected".to_string());
        }
        if let Some(ref home) = self.os_home
            && lower.contains(&home.to_ascii_lowercase())
        {
            return Err("unredacted local HOME path detected".to_string());
        }
        if has_unredacted_user_path(surface) {
            return Err("unredacted local user home path detected".to_string());
        }
        for term in &self.known_sensitive_terms {
            if term.len() >= 4 && lower.contains(&term.to_ascii_lowercase()) {
                return Err(
                    "known sensitive host, credential, or subscription term remained in payload"
                        .to_string(),
                );
            }
        }
        for raw_tok in surface.split(|c: char| {
            c.is_whitespace() || !c.is_ascii() || matches!(c, '"' | '\'' | ',' | ';' | '&')
        }) {
            verify_token_chain(raw_tok)?;
        }
        Ok(())
    }
}

fn verify_token_chain(raw_tok: &str) -> Result<(), String> {
    let mut rest = raw_tok.trim_matches(|c: char| {
        matches!(
            c,
            '"' | '\'' | ',' | ';' | '(' | ')' | '{' | '}' | '<' | '>'
        )
    });
    loop {
        if rest.is_empty() {
            return Ok(());
        }
        let trimmed_dot = rest.trim_end_matches('.');
        if is_strict_redacted_placeholder(trimmed_dot) {
            return Ok(());
        }
        if is_wg_base64_key(trimmed_dot) {
            return Err("unredacted key or JWT token detected".to_string());
        }
        if let Some((lhs, rhs)) = rest.split_once('=') {
            verify_atomic_token(lhs)?;
            rest = rhs;
        } else {
            return verify_atomic_token(rest);
        }
    }
}

fn verify_atomic_token(raw_seg: &str) -> Result<(), String> {
    let seg = raw_seg.trim_matches(|c: char| {
        matches!(
            c,
            '"' | '\'' | ',' | ';' | '(' | ')' | '{' | '}' | '<' | '>'
        )
    });
    if seg.is_empty() || is_strict_redacted_placeholder(seg.trim_end_matches('.')) {
        return Ok(());
    }
    // If someone glues a secret onto a closed placeholder like `[REDACTED_SECRET]evil.com`,
    // strip the closed placeholder prefix and inspect the trailing remainder.
    let seg = if seg.starts_with("[REDACTED_")
        && let Some(close) = seg.find(']')
        && is_strict_redacted_placeholder(&seg[..=close])
    {
        &seg[close + 1..]
    } else {
        seg
    };
    if seg.is_empty() {
        return Ok(());
    }
    if is_non_loopback_ipv6(seg) {
        return Err("unredacted non-loopback IP or CIDR detected".to_string());
    }
    let tok = seg.trim_matches(|c: char| matches!(c, '[' | ']'));
    if tok.is_empty() {
        return Ok(());
    }
    let clean_secret = tok.trim_end_matches('.');
    if is_non_loopback_ipv4(tok) || is_non_loopback_ipv6(tok) {
        return Err("unredacted non-loopback IP or CIDR detected".to_string());
    }
    if is_non_loopback_host_port(tok) || is_bare_non_loopback_hostname(tok) {
        return Err("unredacted non-loopback hostname detected".to_string());
    }
    if has_secret_token_prefix(clean_secret)
        || is_wg_base64_key(clean_secret)
        || is_jwt_token(clean_secret)
        || is_uuid_token(clean_secret)
    {
        return Err("unredacted key, UUID, or secret token detected".to_string());
    }
    Ok(())
}

fn strip_control_chars_bounded(s: &str, max_output_chars: usize) -> String {
    s.chars()
        .take(max_output_chars.saturating_mul(2))
        .filter(|&c| c == '\n' || c == '\t' || !c.is_control())
        .take(max_output_chars)
        .collect()
}

fn find_ascii_case_insensitive(haystack: &str, needle: &str) -> Option<usize> {
    let hb = haystack.as_bytes();
    let nb = needle.as_bytes();
    if nb.is_empty() || hb.len() < nb.len() {
        return None;
    }
    hb.windows(nb.len())
        .position(|w| w.eq_ignore_ascii_case(nb))
}

fn redact_pem_blocks(input: &str, report: &mut RedactionReport) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = find_ascii_case_insensitive(rest, "-----begin ") {
        out.push_str(&rest[..start]);
        let after_start = &rest[start..];
        if let Some(end_marker) = find_ascii_case_insensitive(after_start, "-----end ") {
            let tail = &after_start[end_marker + 9..];
            let block_end = tail
                .find("-----\n")
                .map(|i| end_marker + 9 + i + 6)
                .or_else(|| tail.find("-----").map(|i| end_marker + 9 + i + 5))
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
