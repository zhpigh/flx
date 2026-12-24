//! Fail-closed feedback sanitization combining `sovereign_proto::Redactor`,
//! `sovereign_proto::FeedbackSanitizer`, home-path `~/` normalization, email/IP/token/header
//! scrubbing, and post-redaction leak verification.

use crate::error::FeedbackError;
use sovereign_proto::{FeedbackSanitizer, Redactor};

/// Result of sanitizing a piece of text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SanitizeOutcome {
    pub text: String,
    pub redacted_count: usize,
}

/// Sanitizes arbitrary text with fail-closed redaction:
/// - Strips `/Users/<name>/`, `/home/<name>/`, and `C:\Users\<name>\` to `~/`
/// - Scrubs PEM private keys, `Bearer` / `Authorization` / `Cookie` / `X-Api-Key` headers
/// - Scrubs API keys & prefixed tokens (`sk-`, `ghp_`, `github_pat_`, `AIza`, `xoxb-`, `AKIA`, `glpat-`, `npm_`, `mgo_bot_`, etc.)
/// - Scrubs `password=`, `secret=`, `api_key=`, `token=`, etc.
/// - Scrubs emails, IPv4/IPv6 addresses, proxy/credential URIs, UUIDs, WireGuard keys, and caller-supplied terms
/// - Enforces final pass through `sovereign_proto::FeedbackSanitizer` + `sovereign_proto::Redactor`
pub fn sanitize_text(input: &str, known_terms: &[String], max_chars: usize) -> SanitizeOutcome {
    let mut count = 0usize;

    // 1. Scrub control characters (preserve `\n` and `\t`).
    let cleaned: String = input
        .chars()
        .map(|c| {
            if c == '\0' || (c.is_control() && c != '\n' && c != '\t') {
                ' '
            } else {
                c
            }
        })
        .collect();

    // 2. Strip user home paths (`/Users/<name>/`, `/home/<name>/`, `C:\Users\<name>\`) to `~/`.
    let s = strip_home_paths_to_tilde(&cleaned, &mut count);

    // 3. Scrub sensitive HTTP/auth headers (`Authorization:`, `Cookie:`, `X-Api-Key:`, etc.).
    let s = redact_sensitive_headers(&s, &mut count);

    // 4. Scrub extended token prefixes and key=value token pairs not yet covered by FeedbackSanitizer.
    let s = redact_extended_tokens(&s, &mut count);
    let s = redact_extended_kv_secrets(&s, &mut count);

    // 5. Scrub email addresses (`user@example.com` -> `[REDACTED_EMAIL]`).
    let s = redact_emails(&s, &mut count);

    // 6. Scrub IPv6 addresses without corrupting HH:MM:SS timestamps.
    let s = redact_ipv6(&s, &mut count);

    // 7. Run canonical `sovereign_proto::FeedbackSanitizer` (PEM, proxy/sub URIs, Bearer, kv,
    //    prefixed tokens, UUIDs, WireGuard keys, known terms, IPv4, host:port, truncation).
    let proto_sanitizer = FeedbackSanitizer::new(known_terms.to_vec());
    let (s, proto_report) = proto_sanitizer.sanitize_text(&s, max_chars);
    count = count.saturating_add(proto_report.redactions_applied);

    // 8. Final belt-and-suspenders pass through `sovereign_proto::Redactor`.
    let redactor = Redactor::new();
    let final_text = redactor.redact_str(&s);
    if final_text != s {
        let extra = final_text
            .matches("[REDACTED]")
            .count()
            .saturating_sub(s.matches("[REDACTED]").count())
            .max(1);
        count = count.saturating_add(extra);
    }

    SanitizeOutcome {
        text: final_text,
        redacted_count: count,
    }
}

/// Fail-closed post-redaction leak detector: rejects any residual home path, private key,
/// bearer token, API key prefix, email address, or unredacted IPv4.
pub fn verify_sanitized_clean(text: &str, known_terms: &[String]) -> Result<(), FeedbackError> {
    let proto_sanitizer = FeedbackSanitizer::new(known_terms.to_vec());
    proto_sanitizer
        .verify_clean(text)
        .map_err(FeedbackError::RedactionFailed)?;

    let lower = text.to_ascii_lowercase();
    for marker in [
        "/users/",
        "/home/",
        "c:\\users\\",
        "c:\\\\users\\\\",
        "%2fusers%2f",
        "%2fhome%2f",
    ] {
        if lower.contains(marker) {
            return Err(FeedbackError::RedactionFailed(format!(
                "residual unredacted home path marker `{marker}`"
            )));
        }
    }

    for token_pfx in [
        "sk-",
        "sk_live_",
        "sk_test_",
        "ghp_",
        "gho_",
        "ghu_",
        "ghs_",
        "ghr_",
        "github_pat_",
        "aizasy",
        "xoxb-",
        "xoxp-",
        "akia",
        "glpat-",
        "npm_",
        "mgo_bot_",
    ] {
        if lower.contains(token_pfx) {
            return Err(FeedbackError::RedactionFailed(format!(
                "residual token prefix `{token_pfx}`"
            )));
        }
    }

    if has_unredacted_bearer(text) {
        return Err(FeedbackError::RedactionFailed(
            "residual Bearer token".to_string(),
        ));
    }

    if has_unredacted_email(text) {
        return Err(FeedbackError::RedactionFailed(
            "residual email address".to_string(),
        ));
    }

    if has_unredacted_ipv4(text) {
        return Err(FeedbackError::RedactionFailed(
            "residual IPv4 address".to_string(),
        ));
    }

    Ok(())
}

fn is_word_before(bytes: &[u8], i: usize) -> bool {
    i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_')
}

fn strip_home_paths_to_tilde(input: &str, count: &mut usize) -> String {
    const PREFIXES: &[(&str, u8)] = &[
        ("/Users/", b'/'),
        ("/users/", b'/'),
        ("/home/", b'/'),
        ("C:\\Users\\", b'\\'),
        ("c:\\Users\\", b'\\'),
        ("C:\\users\\", b'\\'),
        ("c:\\users\\", b'\\'),
    ];
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;

    while i < bytes.len() {
        let mut matched = false;
        for &(prefix, sep) in PREFIXES {
            if input[i..].starts_with(prefix) {
                let user_start = i + prefix.len();
                let mut j = user_start;
                while j < bytes.len()
                    && bytes[j] != sep
                    && !bytes[j].is_ascii_whitespace()
                    && !matches!(
                        bytes[j],
                        b'"' | b'\'' | b',' | b';' | b')' | b']' | b'}' | b'>'
                    )
                    && bytes[j].is_ascii()
                {
                    j += 1;
                }
                if j > user_start {
                    if j < bytes.len() && bytes[j] == sep {
                        out.push_str("~/");
                        j += 1;
                    } else {
                        out.push('~');
                    }
                    *count += 1;
                    i = j;
                    matched = true;
                    break;
                }
            }
        }
        if !matched {
            let ch = input[i..].chars().next().expect("valid utf8");
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn redact_sensitive_headers(input: &str, count: &mut usize) -> String {
    const HEADERS: &[&str] = &[
        "proxy-authorization:",
        "authorization:",
        "set-cookie:",
        "cookie:",
        "x-api-key:",
        "x-auth-token:",
    ];
    let mut lines_out = Vec::new();
    for line in input.split('\n') {
        let lower = line.to_ascii_lowercase();
        let mut replaced = None;
        for &hdr in HEADERS {
            if let Some(pos) = lower.find(hdr) {
                let prefix_end = pos + hdr.len();
                let value_part = line[prefix_end..].trim();
                if !value_part.is_empty() && value_part != "[REDACTED_AUTH]" {
                    replaced = Some(format!("{} [REDACTED_AUTH]", &line[..prefix_end]));
                    *count += 1;
                    break;
                }
            }
        }
        match replaced {
            Some(r) => lines_out.push(r),
            None => lines_out.push(line.to_string()),
        }
    }
    lines_out.join("\n")
}

fn redact_extended_tokens(input: &str, count: &mut usize) -> String {
    const PREFIXES: &[(&str, usize)] = &[
        ("github_pat_", 10),
        ("mgo_bot_", 8),
        ("sk_live_", 8),
        ("sk_test_", 8),
        ("xoxb-", 8),
        ("xoxp-", 8),
        ("xoxa-", 8),
        ("glpat-", 8),
        ("AKIA", 12),
        ("ASIA", 12),
        ("npm_", 10),
    ];
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;

    while i < bytes.len() {
        let mut matched = false;
        if is_word_before(bytes, i) {
            for &(prefix, min_suffix) in PREFIXES {
                if input[i..].starts_with(prefix) {
                    let mut j = i + prefix.len();
                    while j < bytes.len()
                        && (bytes[j].is_ascii_alphanumeric() || matches!(bytes[j], b'_' | b'-'))
                    {
                        j += 1;
                    }
                    if j - (i + prefix.len()) >= min_suffix {
                        out.push_str("[REDACTED_TOKEN]");
                        *count += 1;
                        i = j;
                        matched = true;
                        break;
                    }
                }
            }
        }
        if !matched {
            let ch = input[i..].chars().next().expect("valid utf8");
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn redact_extended_kv_secrets(input: &str, count: &mut usize) -> String {
    const KEYS: &[&str] = &[
        "access_token",
        "refresh_token",
        "bearer_token",
        "client_secret",
        "private_key",
        "session_key",
        "token",
    ];
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;

    while i < bytes.len() {
        let mut matched = false;
        if is_word_before(bytes, i) {
            for &key in KEYS {
                let klen = key.len();
                if i + klen < bytes.len()
                    && bytes[i..i + klen].eq_ignore_ascii_case(key.as_bytes())
                    && (bytes[i + klen] == b'=' || bytes[i + klen] == b':')
                {
                    let sep = bytes[i + klen] as char;
                    out.push_str(&input[i..i + klen]);
                    out.push(sep);
                    let mut j = i + klen + 1;
                    while j < bytes.len() && (bytes[j] == b' ' || bytes[j] == b'\t') {
                        out.push(bytes[j] as char);
                        j += 1;
                    }
                    let val_start = j;
                    if j < bytes.len() && (bytes[j] == b'"' || bytes[j] == b'\'') {
                        let q = bytes[j];
                        out.push(q as char);
                        j += 1;
                        let inner_start = j;
                        while j < bytes.len() && bytes[j] != q {
                            j += 1;
                        }
                        if j > inner_start && &input[inner_start..j] != "[REDACTED_SECRET]" {
                            out.push_str("[REDACTED_SECRET]");
                            *count += 1;
                        } else {
                            out.push_str(&input[inner_start..j]);
                        }
                        if j < bytes.len() && bytes[j] == q {
                            out.push(q as char);
                            j += 1;
                        }
                    } else {
                        while j < bytes.len()
                            && !bytes[j].is_ascii_whitespace()
                            && !matches!(bytes[j], b';' | b',' | b'&' | b'"' | b'\'' | b')' | b'}')
                        {
                            j += 1;
                        }
                        if j > val_start && &input[val_start..j] != "[REDACTED_SECRET]" {
                            out.push_str("[REDACTED_SECRET]");
                            *count += 1;
                        } else {
                            out.push_str(&input[val_start..j]);
                        }
                    }
                    i = j;
                    matched = true;
                    break;
                }
            }
        }
        if !matched {
            let ch = input[i..].chars().next().expect("valid utf8");
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn is_email_local_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'%' | b'+' | b'-')
}

fn is_email_domain_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-')
}

fn parse_email_at(bytes: &[u8], start: usize) -> Option<usize> {
    if start > 0 && is_email_local_char(bytes[start - 1]) {
        return None;
    }
    let mut i = start;
    while i < bytes.len() && is_email_local_char(bytes[i]) {
        i += 1;
    }
    if i == start || i >= bytes.len() || bytes[i] != b'@' {
        return None;
    }
    let domain_start = i + 1;
    let mut j = domain_start;
    while j < bytes.len() && is_email_domain_char(bytes[j]) {
        j += 1;
    }
    // Trim trailing dot(s) (sentence punctuation).
    while j > domain_start && bytes[j - 1] == b'.' {
        j -= 1;
    }
    let domain = std::str::from_utf8(&bytes[domain_start..j]).ok()?;
    let dot_pos = domain.rfind('.')?;
    if dot_pos == 0 {
        return None;
    }
    let tld = &domain[dot_pos + 1..];
    if tld.len() < 2 || !tld.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    Some(j)
}

fn redact_emails(input: &str, count: &mut usize) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;

    while i < bytes.len() {
        if is_email_local_char(bytes[i]) {
            if let Some(end) = parse_email_at(bytes, i) {
                out.push_str("[REDACTED_EMAIL]");
                *count += 1;
                i = end;
                continue;
            }
        }
        let ch = input[i..].chars().next().expect("valid utf8");
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn parse_ipv6_at(bytes: &[u8], start: usize) -> Option<usize> {
    if start > 0 && (bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b':') {
        return None;
    }
    let mut i = start;
    let mut colons = 0usize;
    let mut has_double_colon = false;
    let mut hex_digits = 0usize;

    while i < bytes.len() && (bytes[i].is_ascii_hexdigit() || matches!(bytes[i], b':' | b'.')) {
        if bytes[i] == b':' {
            colons += 1;
            if i + 1 < bytes.len() && bytes[i + 1] == b':' {
                has_double_colon = true;
            }
        } else if bytes[i].is_ascii_hexdigit() {
            hex_digits += 1;
        }
        i += 1;
    }

    // Trim trailing punctuation colon/dot.
    while i > start && (bytes[i - 1] == b'.' || (bytes[i - 1] == b':' && !has_double_colon)) {
        if bytes[i - 1] == b':' {
            colons = colons.saturating_sub(1);
        }
        i -= 1;
    }

    // Distinguish real IPv6 from HH:MM:SS timestamps (which have colons == 2 and no `::`).
    if !(has_double_colon && colons >= 2 && hex_digits >= 1) && !(colons >= 3 && hex_digits >= 4) {
        return None;
    }
    let candidate = std::str::from_utf8(&bytes[start..i]).ok()?;
    if candidate.parse::<std::net::Ipv6Addr>().is_ok() {
        Some(i)
    } else {
        None
    }
}

fn redact_ipv6(input: &str, count: &mut usize) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i].is_ascii_hexdigit() || bytes[i] == b':' {
            if let Some(end) = parse_ipv6_at(bytes, i) {
                out.push_str("[REDACTED_IP]");
                *count += 1;
                i = end;
                continue;
            }
        }
        let ch = input[i..].chars().next().expect("valid utf8");
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn has_unredacted_bearer(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    let mut cursor = 0;
    while let Some(rel) = lower[cursor..].find("bearer ") {
        let after = text[cursor + rel + 7..].trim_start();
        if !after.is_empty() && !after.starts_with("[REDACTED") {
            return true;
        }
        cursor += rel + 7;
    }
    false
}

fn has_unredacted_email(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if is_email_local_char(bytes[i]) && parse_email_at(bytes, i).is_some() {
            return true;
        }
        let ch = text[i..].chars().next().expect("valid utf8");
        i += ch.len_utf8();
    }
    false
}

fn has_unredacted_ipv4(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            let mut pos = i;
            let mut valid = true;
            if i > 0 && (bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'.') {
                valid = false;
            }
            if valid {
                for octet in 0..4 {
                    let s = pos;
                    let mut val: u16 = 0;
                    while pos < bytes.len() && bytes[pos].is_ascii_digit() && (pos - s) < 3 {
                        val = val * 10 + u16::from(bytes[pos] - b'0');
                        pos += 1;
                    }
                    if pos == s || val > 255 || (pos < bytes.len() && bytes[pos].is_ascii_digit()) {
                        valid = false;
                        break;
                    }
                    if octet < 3 {
                        if pos >= bytes.len() || bytes[pos] != b'.' {
                            valid = false;
                            break;
                        }
                        pos += 1;
                    }
                }
            }
            if valid
                && (pos >= bytes.len()
                    || !(bytes[pos].is_ascii_alphanumeric() || bytes[pos] == b'.'))
            {
                return true;
            }
        }
        let ch = text[i..].chars().next().expect("valid utf8");
        i += ch.len_utf8();
    }
    false
}
