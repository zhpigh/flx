//! Strict HTTP header, cookie, and URL query/userinfo/fragment redaction (`[REDACTED]`).

use crate::feedback::sanitizer_tokens::{has_secret_token_prefix, is_jwt_token};

/// Canonical placeholder emitted for every redacted secret header, cookie, or query parameter.
pub const CAPTURE_REDACTED: &str = "[REDACTED]";

const SENSITIVE_HEADER_NAMES: &[&str] = &[
    "authorization",
    "proxy-authorization",
    "cookie",
    "set-cookie",
    "x-api-key",
    "api-key",
    "apikey",
    "token",
    "x-token",
    "x-auth-token",
    "x-access-token",
    "x-refresh-token",
    "x-csrf-token",
    "x-xsrf-token",
    "x-session-token",
    "x-secret-key",
    "x-amz-security-token",
    "x-goog-api-key",
    "x-supabase-auth",
    "www-authenticate",
    "proxy-authenticate",
];

const SENSITIVE_HEADER_KEYWORDS: &[&str] = &[
    "auth",
    "cookie",
    "token",
    "secret",
    "api-key",
    "apikey",
    "password",
    "passwd",
    "credential",
    "private-key",
    "session-id",
];

const SENSITIVE_QUERY_KEYS: &[&str] = &[
    "token",
    "access_token",
    "refresh_token",
    "id_token",
    "oauth_token",
    "api_key",
    "apikey",
    "key",
    "secret",
    "client_secret",
    "password",
    "passwd",
    "pwd",
    "auth",
    "authorization",
    "session",
    "session_id",
    "sid",
    "cookie",
    "jwt",
    "bearer",
    "signature",
    "sig",
    "code",
    "x-amz-credential",
    "x-amz-signature",
    "x-amz-security-token",
];

const SENSITIVE_QUERY_KEYWORDS: &[&str] = &[
    "token",
    "secret",
    "password",
    "passwd",
    "apikey",
    "api_key",
    "auth",
    "cookie",
    "credential",
    "session",
];

/// Returns `true` if the HTTP header name carries credentials, cookies, API keys, or session tokens.
pub fn is_sensitive_header_name(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    !lower.is_empty()
        && (SENSITIVE_HEADER_NAMES.contains(&lower.as_str())
            || SENSITIVE_HEADER_KEYWORDS
                .iter()
                .any(|kw| lower.contains(kw)))
}

/// Returns `true` if a URL query/fragment parameter key carries secrets or auth tokens.
pub fn is_sensitive_query_key(key: &str) -> bool {
    let lower = key.trim().to_ascii_lowercase();
    !lower.is_empty()
        && (SENSITIVE_QUERY_KEYS.contains(&lower.as_str())
            || SENSITIVE_QUERY_KEYWORDS.iter().any(|kw| lower.contains(kw)))
}

/// Returns `true` if a header/query value looks like a bearer credential, JWT, or API token.
pub fn looks_like_secret_value(val: &str) -> bool {
    let trimmed = val.trim();
    if trimmed.is_empty() || trimmed == CAPTURE_REDACTED {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with("bearer ")
        || lower.starts_with("basic ")
        || lower.starts_with("digest ")
        || has_secret_token_prefix(trimmed)
        || is_jwt_token(trimmed)
}

/// Redact a single HTTP header value if its name or content is sensitive.
pub fn redact_header_value(name: &str, value: &str) -> String {
    if is_sensitive_header_name(name) || looks_like_secret_value(value) {
        CAPTURE_REDACTED.to_string()
    } else {
        value.to_string()
    }
}

/// Redact userinfo and sensitive query/fragment parameters in a URL to `[REDACTED]`.
pub fn redact_url(raw_url: &str) -> String {
    let (before_frag, frag_opt) = match raw_url.split_once('#') {
        Some((b, f)) => (b, Some(f)),
        None => (raw_url, None),
    };
    let (before_query, query_opt) = match before_frag.split_once('?') {
        Some((b, q)) => (b, Some(q)),
        None => (before_frag, None),
    };

    let mut out = redact_url_userinfo(before_query);
    if let Some(q) = query_opt {
        out.push('?');
        out.push_str(&redact_kv_segment(q));
    }
    if let Some(f) = frag_opt {
        out.push('#');
        if f.contains('=') {
            out.push_str(&redact_kv_segment(f));
        } else if looks_like_secret_value(f) {
            out.push_str(CAPTURE_REDACTED);
        } else {
            out.push_str(f);
        }
    }
    out
}

fn redact_url_userinfo(base: &str) -> String {
    let Some((scheme, after)) = base.split_once("://") else {
        return base.to_string();
    };
    let auth_end = after.find('/').unwrap_or(after.len());
    let authority = &after[..auth_end];
    let path = &after[auth_end..];
    if let Some((_userinfo, hostport)) = authority.rsplit_once('@') {
        format!("{scheme}://{CAPTURE_REDACTED}@{hostport}{path}")
    } else {
        base.to_string()
    }
}

fn redact_kv_segment(seg: &str) -> String {
    seg.split('&')
        .map(|pair| match pair.split_once('=') {
            Some((k, v)) => {
                if is_sensitive_query_key(k) || looks_like_secret_value(v) {
                    format!("{k}={CAPTURE_REDACTED}")
                } else {
                    pair.to_string()
                }
            }
            None if looks_like_secret_value(pair) => CAPTURE_REDACTED.to_string(),
            None => pair.to_string(),
        })
        .collect::<Vec<_>>()
        .join("&")
}
