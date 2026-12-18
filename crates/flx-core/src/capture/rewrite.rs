//! Rewrite & local Mock engine with mandatory fail-closed sensitive-domain bypass.

use crate::capture::privacy::check_sensitive_bypass;
use crate::capture::types::{
    HeaderPair, MAX_HEADER_NAME_LEN, MAX_HEADER_VALUE_LEN, MAX_HEADERS_PER_MESSAGE,
    MAX_MOCK_BODY_BYTES, MAX_REWRITE_RULES, RewriteOutcome, RewriteRule,
};
use crate::host::{contains_forbidden_host_char, extract_canonical_host};
use crate::safety::GuardrailError;
use crate::strict_json::is_valid_identifier_slug;

/// Validate a single header name/value pair against CRLF smuggling and length caps.
pub fn validate_header_pair(h: &HeaderPair, field: &str) -> Result<(), GuardrailError> {
    validate_header_name(&h.name, field)?;
    if h.value.len() > MAX_HEADER_VALUE_LEN
        || h.value.bytes().any(|b| b == b'\r' || b == b'\n' || b == 0)
    {
        return Err(GuardrailError::invalid_argument(
            field,
            "header value exceeds limit or contains forbidden CR/LF/NUL bytes",
        ));
    }
    Ok(())
}

/// Validate a header name as an HTTP token (RFC 9110 tchar subset).
pub fn validate_header_name(name: &str, field: &str) -> Result<(), GuardrailError> {
    if name.is_empty()
        || name.len() > MAX_HEADER_NAME_LEN
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        return Err(GuardrailError::invalid_argument(
            field,
            "invalid HTTP header name",
        ));
    }
    Ok(())
}

/// Validate a full slice of `RewriteRule`s before atomically installing them.
pub fn validate_rewrite_rules(rules: &[RewriteRule]) -> Result<(), GuardrailError> {
    if rules.len() > MAX_REWRITE_RULES {
        return Err(GuardrailError::invalid_argument(
            "rules",
            &format!("at most {MAX_REWRITE_RULES} rewrite rules are allowed"),
        ));
    }
    let mut seen_ids = std::collections::HashSet::with_capacity(rules.len());
    for rule in rules {
        validate_single_rule(rule)?;
        if !seen_ids.insert(rule.id.as_str()) {
            return Err(GuardrailError::invalid_argument(
                "rules",
                &format!("duplicate rewrite rule id '{}'", rule.id),
            ));
        }
    }
    Ok(())
}

fn validate_single_rule(rule: &RewriteRule) -> Result<(), GuardrailError> {
    if !is_valid_identifier_slug(&rule.id) {
        return Err(GuardrailError::invalid_argument(
            "rules.id",
            "rewrite rule id must be a valid slug",
        ));
    }
    let host_pattern = rule.host.trim();
    if host_pattern.is_empty() || contains_forbidden_host_char(host_pattern) {
        return Err(GuardrailError::invalid_argument(
            "rules.host",
            "invalid host pattern",
        ));
    }
    let check_host = host_pattern.strip_prefix("*.").unwrap_or(host_pattern);
    if check_host != "*" {
        let _ = extract_canonical_host(check_host)?;
    }
    if let Some(ref prefix) = rule.path_prefix
        && (!prefix.starts_with('/') || contains_forbidden_host_char(prefix))
    {
        return Err(GuardrailError::invalid_argument(
            "rules.path_prefix",
            "path_prefix must start with '/' and contain no control/whitespace chars",
        ));
    }
    if let Some(ref method) = rule.method
        && (method.is_empty()
            || method.len() > 16
            || !method.bytes().all(|b| b.is_ascii_alphabetic()))
    {
        return Err(GuardrailError::invalid_argument(
            "rules.method",
            "method must be an ASCII HTTP verb",
        ));
    }
    if rule.set_request_headers.len() > MAX_HEADERS_PER_MESSAGE
        || rule.remove_request_headers.len() > MAX_HEADERS_PER_MESSAGE
        || rule.set_response_headers.len() > MAX_HEADERS_PER_MESSAGE
        || rule.remove_response_headers.len() > MAX_HEADERS_PER_MESSAGE
    {
        return Err(GuardrailError::invalid_argument(
            "rules.headers",
            "too many headers in rewrite rule",
        ));
    }
    for h in &rule.set_request_headers {
        validate_header_pair(h, "rules.set_request_headers")?;
    }
    for name in &rule.remove_request_headers {
        validate_header_name(name, "rules.remove_request_headers")?;
    }
    for h in &rule.set_response_headers {
        validate_header_pair(h, "rules.set_response_headers")?;
    }
    for name in &rule.remove_response_headers {
        validate_header_name(name, "rules.remove_response_headers")?;
    }
    if let Some(ref rw_url) = rule.rewrite_url {
        if rw_url.is_empty() || contains_forbidden_host_char(rw_url) || rw_url.contains('\\') {
            return Err(GuardrailError::invalid_argument(
                "rules.rewrite_url",
                "rewrite_url contains forbidden characters",
            ));
        }
        let ok_prefix = rw_url.starts_with("http://")
            || rw_url.starts_with("https://")
            || rw_url.starts_with('/');
        if !ok_prefix {
            return Err(GuardrailError::invalid_argument(
                "rules.rewrite_url",
                "rewrite_url must start with http://, https://, or /",
            ));
        }
    }
    if let Some(ref mock) = rule.mock_response {
        if !(100..=599).contains(&mock.status) {
            return Err(GuardrailError::invalid_argument(
                "rules.mock_response.status",
                "mock status must be in 100..=599",
            ));
        }
        if mock.body.len() > MAX_MOCK_BODY_BYTES {
            return Err(GuardrailError::invalid_argument(
                "rules.mock_response.body",
                "mock response body exceeds 256 KiB cap",
            ));
        }
        if mock.headers.len() > MAX_HEADERS_PER_MESSAGE {
            return Err(GuardrailError::invalid_argument(
                "rules.mock_response.headers",
                "too many headers in mock_response",
            ));
        }
        for h in &mock.headers {
            validate_header_pair(h, "rules.mock_response.headers")?;
        }
    }
    Ok(())
}

/// Evaluate rewrite & mock rules against a request.
///
/// **Fail-closed guarantee**: Sensitive domains (banking/Apple/OAuth/password vaults/loopback/
/// private IPs/custom bypass/invalid host) ALWAYS return `applied: false` with `bypassed_reason`
/// and NEVER rewrite URLs, mutate headers, or serve Mock responses.
pub fn evaluate_request_rewrites(
    host: &str,
    method: &str,
    url: &str,
    headers: &[HeaderPair],
    rules: &[RewriteRule],
    custom_bypass: &[String],
) -> RewriteOutcome {
    if let Some(reason) = check_sensitive_bypass(host, custom_bypass) {
        return RewriteOutcome {
            applied: false,
            bypassed_reason: Some(reason),
            matched_rule_id: None,
            method: method.to_string(),
            url: url.to_string(),
            request_headers: headers.to_vec(),
            mock_response: None,
            set_response_headers: Vec::new(),
            remove_response_headers: Vec::new(),
        };
    }

    let norm_host = extract_canonical_host(host)
        .map(|h| h.to_ascii_lowercase())
        .unwrap_or_default();
    let req_path = extract_url_path(url);

    for rule in rules {
        if !rule.enabled {
            continue;
        }
        if !host_matches_pattern(&norm_host, &rule.host) {
            continue;
        }
        if let Some(ref prefix) = rule.path_prefix
            && !req_path.starts_with(prefix.as_str())
        {
            continue;
        }
        if let Some(ref m) = rule.method
            && !method.eq_ignore_ascii_case(m)
        {
            continue;
        }

        let mut next_headers = headers.to_vec();
        apply_header_mutations(
            &mut next_headers,
            &rule.set_request_headers,
            &rule.remove_request_headers,
        );
        let next_url = match &rule.rewrite_url {
            Some(target) => apply_url_rewrite(url, target),
            None => url.to_string(),
        };

        return RewriteOutcome {
            applied: true,
            bypassed_reason: None,
            matched_rule_id: Some(rule.id.clone()),
            method: method.to_string(),
            url: next_url,
            request_headers: next_headers,
            mock_response: rule.mock_response.clone(),
            set_response_headers: rule.set_response_headers.clone(),
            remove_response_headers: rule.remove_response_headers.clone(),
        };
    }

    RewriteOutcome {
        applied: false,
        bypassed_reason: None,
        matched_rule_id: None,
        method: method.to_string(),
        url: url.to_string(),
        request_headers: headers.to_vec(),
        mock_response: None,
        set_response_headers: Vec::new(),
        remove_response_headers: Vec::new(),
    }
}

/// Apply remove + set header mutations in place (case-insensitive header name matching).
pub fn apply_header_mutations(
    headers: &mut Vec<HeaderPair>,
    set_headers: &[HeaderPair],
    remove_headers: &[String],
) {
    if !remove_headers.is_empty() {
        headers.retain(|h| {
            !remove_headers
                .iter()
                .any(|rm| h.name.eq_ignore_ascii_case(rm))
        });
    }
    for s in set_headers {
        if let Some(existing) = headers
            .iter_mut()
            .find(|h| h.name.eq_ignore_ascii_case(&s.name))
        {
            existing.value.clone_from(&s.value);
        } else {
            headers.push(s.clone());
        }
    }
}

fn host_matches_pattern(norm_host: &str, pattern: &str) -> bool {
    let p = pattern.trim().trim_end_matches('.').to_ascii_lowercase();
    if p == "*" {
        return true;
    }
    if let Some(suffix) = p.strip_prefix("*.") {
        return norm_host == suffix
            || norm_host
                .strip_suffix(suffix)
                .is_some_and(|pre| pre.ends_with('.'));
    }
    norm_host == p
}

fn extract_url_path(url: &str) -> &str {
    let after = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    let path_and_rest = after.find('/').map(|i| &after[i..]).unwrap_or("/");
    path_and_rest.split(['?', '#']).next().unwrap_or("/")
}

fn apply_url_rewrite(original: &str, target: &str) -> String {
    if target.starts_with("http://") || target.starts_with("https://") {
        return target.to_string();
    }
    let Some((scheme, after)) = original.split_once("://") else {
        return target.to_string();
    };
    let auth_end = after.find(['/', '?', '#']).unwrap_or(after.len());
    let authority = &after[..auth_end];
    let query_suffix = if target.contains('?') {
        ""
    } else {
        after[auth_end..]
            .find('?')
            .map(|q| &after[auth_end + q..])
            .unwrap_or("")
    };
    format!("{scheme}://{authority}{target}{query_suffix}")
}
