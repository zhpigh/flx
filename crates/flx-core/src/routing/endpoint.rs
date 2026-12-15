//! Strict, zero-regex O(n) API endpoint & process+target validation and matching helpers.
//!
//! Enforces L-011/L-014/RSI #14 canonical host extraction, control-character/backslash/traversal
//! rejection, and segment-boundary prefix matching with zero regular expressions (ReDoS-proof).

use std::net::IpAddr;

use crate::host::{contains_forbidden_host_char, extract_canonical_host, parse_strict_port};
use crate::safety::GuardrailError;

/// Maximum allowed byte length for an `ApiEndpoint::path_prefix` or query path.
pub const MAX_PATH_PREFIX_LEN: usize = 512;

/// Maximum allowed byte length for a process/bundle identifier.
pub const MAX_PROCESS_NAME_LEN: usize = 256;

/// Canonical breakdown of a URL or `host[:port][/path]` target string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedTargetEndpoint {
    pub host: String,
    pub explicit_port: Option<u16>,
    pub default_scheme_port: Option<u16>,
    pub path: Option<String>,
}

impl ParsedTargetEndpoint {
    /// Effective port for a live or simulated target query (explicit `:port` or scheme default).
    pub const fn effective_port(&self) -> Option<u16> {
        match self.explicit_port {
            Some(p) => Some(p),
            None => self.default_scheme_port,
        }
    }
}

/// Strictly parse a URL or `host[:port][/path]` target into canonical host, optional port, and path.
/// Rejects control chars, whitespace, invisible Unicode, backslashes, multi-`@`, and malformed ports.
pub fn parse_target_endpoint(raw: &str) -> Result<ParsedTargetEndpoint, GuardrailError> {
    if contains_forbidden_host_char(raw) {
        return Err(GuardrailError::invalid_argument(
            "target",
            "target contains forbidden control, whitespace, or invisible Unicode characters",
        ));
    }
    let canonical_host = extract_canonical_host(raw)?.to_ascii_lowercase();
    if canonical_host.len() > 253 {
        return Err(GuardrailError::invalid_argument(
            "target",
            "host exceeds 253 bytes",
        ));
    }

    let (default_scheme_port, after_scheme) = match raw.split_once("://") {
        Some((scheme, rest)) => {
            let def = match scheme.to_ascii_lowercase().as_str() {
                "https" | "wss" => Some(443),
                "http" | "ws" => Some(80),
                _ => None,
            };
            (def, rest)
        }
        None => (None, raw),
    };

    let split_idx = after_scheme.find(['/', '?', '#']);
    let (authority, remainder) = match split_idx {
        Some(idx) => (&after_scheme[..idx], &after_scheme[idx..]),
        None => (after_scheme, ""),
    };
    let hostport = authority
        .rsplit_once('@')
        .map(|(_, hp)| hp)
        .unwrap_or(authority);

    let explicit_port = if let Some(rest) = hostport.strip_prefix('[') {
        rest.split_once(']')
            .and_then(|(_, after)| after.strip_prefix(':'))
            .and_then(parse_strict_port)
    } else if hostport.parse::<IpAddr>().is_ok() {
        None
    } else {
        hostport
            .rsplit_once(':')
            .and_then(|(_, port_s)| parse_strict_port(port_s))
    };

    let path = if remainder.starts_with('/') {
        let path_only = remainder.split(['?', '#']).next().unwrap_or("");
        validate_path_prefix(path_only)?
    } else {
        None
    };

    Ok(ParsedTargetEndpoint {
        host: canonical_host,
        explicit_port,
        default_scheme_port,
        path,
    })
}

/// Strictly validate and normalize an HTTP/API path prefix (O(n), zero-regex, traversal-free).
/// Returns `Ok(None)` when `raw` is empty.
pub fn validate_path_prefix(raw: &str) -> Result<Option<String>, GuardrailError> {
    if raw.is_empty() {
        return Ok(None);
    }
    if contains_forbidden_host_char(raw) {
        return Err(GuardrailError::invalid_argument(
            "path_prefix",
            "path prefix contains forbidden control, whitespace, or invisible Unicode characters",
        ));
    }
    if raw.contains('\\') || raw.contains('?') || raw.contains('#') {
        return Err(GuardrailError::invalid_argument(
            "path_prefix",
            "path prefix must not contain backslash, query '?', or fragment '#'",
        ));
    }
    if raw.len() > MAX_PATH_PREFIX_LEN {
        return Err(GuardrailError::invalid_argument(
            "path_prefix",
            "path prefix exceeds 512 bytes",
        ));
    }
    let normalized = if raw.starts_with('/') {
        raw.to_string()
    } else {
        format!("/{raw}")
    };
    if normalized.len() > MAX_PATH_PREFIX_LEN {
        return Err(GuardrailError::invalid_argument(
            "path_prefix",
            "path prefix exceeds 512 bytes",
        ));
    }
    if normalized.split('/').any(|seg| seg == "..") {
        return Err(GuardrailError::invalid_argument(
            "path_prefix",
            "path prefix must not contain '..' traversal segments",
        ));
    }
    Ok(Some(normalized))
}

/// Validate and canonicalize an `ApiEndpoint { host, port, path_prefix }` condition.
pub fn validate_api_endpoint(
    raw_host: &str,
    explicit_port: Option<u16>,
    explicit_path: Option<&str>,
) -> Result<(String, Option<u16>, Option<String>), GuardrailError> {
    if raw_host.is_empty() {
        return Err(GuardrailError::invalid_argument(
            "condition.host",
            "api_endpoint host cannot be empty",
        ));
    }
    let parsed = parse_target_endpoint(raw_host)?;
    let port = match (explicit_port, parsed.explicit_port) {
        (Some(0), _) => {
            return Err(GuardrailError::invalid_argument(
                "condition.port",
                "port must be in 1..=65535",
            ));
        }
        (Some(a), Some(b)) if a != b => {
            return Err(GuardrailError::invalid_argument(
                "condition.port",
                "explicit port conflicts with port embedded in host",
            ));
        }
        (Some(p), _) => Some(p),
        (None, parsed_p) => parsed_p,
    };
    let path_prefix = match explicit_path {
        Some(p) => validate_path_prefix(p)?,
        None => parsed.path,
    };
    Ok((parsed.host, port, path_prefix))
}

/// Strictly validate a process or macOS bundle name for `AppProcess` / `ProcessAndTarget`.
pub fn validate_process_name(raw: &str) -> Result<String, GuardrailError> {
    if raw.chars().any(char::is_control) {
        return Err(GuardrailError::invalid_argument(
            "condition.process",
            "process name must not contain control characters",
        ));
    }
    let trimmed = raw.trim().to_string();
    if trimmed.is_empty() || trimmed.len() > MAX_PROCESS_NAME_LEN {
        return Err(GuardrailError::invalid_argument(
            "condition.process",
            "process name must be a non-empty printable string (<= 256 bytes)",
        ));
    }
    Ok(trimmed)
}

/// Strictly validate a canonical target host (domain or IP literal) for `ProcessAndTarget`.
pub fn validate_target_host(raw: &str) -> Result<String, GuardrailError> {
    if raw.is_empty() {
        return Err(GuardrailError::invalid_argument(
            "condition.target_host",
            "target_host cannot be empty",
        ));
    }
    if contains_forbidden_host_char(raw) {
        return Err(GuardrailError::invalid_argument(
            "condition.target_host",
            "target_host contains forbidden control, whitespace, or invisible Unicode characters",
        ));
    }
    let cleaned = raw.trim_start_matches("*.").trim_start_matches('.');
    let host = extract_canonical_host(cleaned)?.to_ascii_lowercase();
    if host.len() > 253 {
        return Err(GuardrailError::invalid_argument(
            "condition.target_host",
            "target_host exceeds 253 bytes",
        ));
    }
    Ok(host)
}

/// Pure O(n) segment-boundary path prefix match (e.g. `/v1` matches `/v1` and `/v1/chat`, not `/v10`).
pub fn path_prefix_matches(prefix: &str, query_path: &str) -> bool {
    let qpath = query_path.split(['?', '#']).next().unwrap_or("");
    if !qpath.starts_with('/') {
        return false;
    }
    if prefix == "/" {
        return true;
    }
    if prefix.ends_with('/') {
        return qpath.starts_with(prefix);
    }
    qpath == prefix
        || (qpath.starts_with(prefix) && qpath.as_bytes().get(prefix.len()) == Some(&b'/'))
}

/// Exact case-insensitive host match supporting both domain names and IP literals.
pub fn host_matches_exact(
    expected_host: &str,
    query_domain: Option<&str>,
    query_ip: Option<IpAddr>,
) -> bool {
    if let Ok(expected_ip) = expected_host.parse::<IpAddr>() {
        if query_ip == Some(expected_ip) {
            return true;
        }
        return query_domain
            .and_then(|d| d.trim().parse::<IpAddr>().ok())
            .is_some_and(|ip| ip == expected_ip);
    }
    query_domain.is_some_and(|d| {
        d.trim()
            .trim_matches('.')
            .eq_ignore_ascii_case(expected_host)
    })
}

/// Format a human-readable canonical summary for `ApiEndpoint` (e.g. `api.openai.com:443/v1`).
pub fn format_api_endpoint_summary(
    host: &str,
    port: Option<u16>,
    path_prefix: Option<&str>,
) -> String {
    let mut out = if host.contains(':') && port.is_some() {
        format!("[{host}]")
    } else {
        host.to_string()
    };
    if let Some(p) = port {
        out.push(':');
        out.push_str(&p.to_string());
    }
    if let Some(pfx) = path_prefix {
        out.push_str(pfx);
    }
    out
}
