//! Safe subscription URL validation (SSRF + control-char guard), zero-dep `curl` fetching,
//! and multi-format subscription decoding (Base64 URIs, Clash YAML, Shadowrocket/Surge, wg-quick).

use std::net::IpAddr;
use std::time::Duration;

use flx_core::config::import::import_with_report;
use flx_core::config::uri::{decode_base64_flexible, parse_share_uri};
use flx_core::{GuardrailError, OutboundNode, extract_canonical_host};
use tokio::process::Command;

const MAX_SUB_BODY_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone)]
pub(crate) struct ValidatedSubUrl {
    pub host: String,
}

#[derive(Debug, Clone)]
pub(crate) struct ParsedSubscription {
    pub nodes: Vec<OutboundNode>,
    pub skipped_count: usize,
    pub warnings: Vec<String>,
}

/// Validate subscription URL strictly:
/// - Must use `http://` or `https://`
/// - Rejects control/whitespace/invisible chars via `extract_canonical_host` (L-011/L-014)
/// - Always rejects link-local metadata (`169.254.0.0/16`, `fe80::/10`) and unspecified (`0.0.0.0`, `::`)
/// - Rejects loopback (`127.0.0.0/8`, `::1`, `localhost`) unless `allow_loopback` is enabled in tests
pub(crate) fn validate_sub_url(
    url: &str,
    allow_loopback: bool,
) -> Result<ValidatedSubUrl, GuardrailError> {
    let host = extract_canonical_host(url)?;
    let Some((scheme, _)) = url.split_once("://") else {
        return Err(GuardrailError::invalid_argument(
            "url",
            "subscription URL must specify http:// or https:// scheme",
        ));
    };
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return Err(GuardrailError::invalid_argument(
            "url",
            "only http:// and https:// subscription URLs are allowed",
        ));
    }

    let host_lower = host.to_ascii_lowercase();
    if host_lower == "localhost" || host_lower.ends_with(".localhost") {
        if !allow_loopback {
            return Err(GuardrailError::invalid_argument(
                "url",
                "SSRF guard blocked loopback/localhost subscription host",
            ));
        }
        return Ok(ValidatedSubUrl { host });
    }

    if let Ok(parsed_ip) = host_lower.parse::<IpAddr>() {
        let effective = match parsed_ip {
            IpAddr::V6(v6) => v6.to_ipv4_mapped().map(IpAddr::V4).unwrap_or(parsed_ip),
            other => other,
        };
        if effective.is_unspecified() {
            return Err(GuardrailError::invalid_argument(
                "url",
                "SSRF guard blocked unspecified IP subscription host",
            ));
        }
        let is_link_local = match effective {
            IpAddr::V4(v4) => v4.is_link_local(),
            IpAddr::V6(v6) => (v6.segments()[0] & 0xffc0) == 0xfe80,
        };
        if is_link_local {
            return Err(GuardrailError::invalid_argument(
                "url",
                "SSRF guard blocked link-local/metadata subscription host",
            ));
        }
        if effective.is_loopback() && !allow_loopback {
            return Err(GuardrailError::invalid_argument(
                "url",
                "SSRF guard blocked loopback subscription host",
            ));
        }
    } else if host_lower.parse::<u128>().is_ok()
        || host_lower.starts_with("0x")
        || host_lower.split('.').all(|p| {
            !p.is_empty() && (p.starts_with("0x") || p.bytes().all(|b| b.is_ascii_digit()))
        })
    {
        return Err(GuardrailError::invalid_argument(
            "url",
            "SSRF guard blocked non-canonical numeric IP subscription host",
        ));
    }

    Ok(ValidatedSubUrl { host })
}

/// Fetch subscription body using OS `curl` via strict argv array (zero shell, zero new crates).
pub(crate) async fn fetch_subscription_body(
    url: &str,
    timeout_secs: u64,
) -> Result<String, GuardrailError> {
    let clamped = timeout_secs.clamp(1, 60);
    let max_time = clamped.to_string();
    let max_size = MAX_SUB_BODY_BYTES.to_string();

    let mut cmd = Command::new("curl");
    cmd.args([
        "--proto",
        "=http,https",
        "--max-redirs",
        "3",
        "--max-filesize",
        &max_size,
        "--connect-timeout",
        "8",
        "--max-time",
        &max_time,
        "-fsSL",
        "--",
        url,
    ]);
    cmd.kill_on_drop(true);

    let fut = cmd.output();
    let output = tokio::time::timeout(Duration::from_secs(clamped.saturating_add(5)), fut)
        .await
        .map_err(|_| GuardrailError::invalid_argument("url", "subscription fetch timed out"))?
        .map_err(|e| {
            GuardrailError::invalid_argument("url", &format!("failed to invoke curl: {}", e.kind()))
        })?;

    if !output.status.success() {
        let code = output.status.code().unwrap_or(-1);
        return Err(GuardrailError::invalid_argument(
            "url",
            &format!("subscription fetch failed (curl exit code {code})"),
        ));
    }
    if output.stdout.len() > MAX_SUB_BODY_BYTES {
        return Err(GuardrailError::invalid_argument(
            "url",
            "subscription payload exceeds 4 MiB cap",
        ));
    }

    String::from_utf8(output.stdout).map_err(|_| {
        GuardrailError::invalid_argument("url", "subscription response is not valid UTF-8")
    })
}

/// Parse a fetched subscription body (Base64 URI bundle, raw URI lines, Clash YAML,
/// Shadowrocket/Surge `.conf`, Sing-box JSON, or `wg-quick`) and stamp `group` on every node.
pub(crate) fn parse_subscription_body(
    raw: &str,
    group: &str,
) -> Result<ParsedSubscription, GuardrailError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(GuardrailError::invalid_argument(
            "url",
            "subscription response is empty",
        ));
    }

    let is_structured = trimmed.contains("proxies:")
        || trimmed.starts_with('{')
        || trimmed.starts_with('[')
        || trimmed.contains("[Proxy]")
        || trimmed.contains("[Interface]");

    let mut parsed = if !is_structured && trimmed.contains("://") {
        parse_uri_lines_tolerant(trimmed)
    } else if !is_structured && let Some(decoded) = decode_base64_flexible(trimmed) {
        if decoded.contains("://") {
            parse_uri_lines_tolerant(&decoded)
        } else {
            parse_via_universal_importer(&decoded)?
        }
    } else {
        parse_via_universal_importer(trimmed)?
    };

    if parsed.nodes.is_empty() {
        return Err(GuardrailError::invalid_argument(
            "url",
            "no valid proxy nodes parsed from subscription",
        ));
    }

    for node in &mut parsed.nodes {
        node.group = Some(group.to_string());
        node.last_rtt_ms = None;
    }

    Ok(parsed)
}

fn parse_uri_lines_tolerant(text: &str) -> ParsedSubscription {
    let mut nodes = Vec::new();
    let mut skipped_count = 0usize;
    let mut warnings = Vec::new();

    for (idx, line) in text.lines().enumerate() {
        let l = line.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        match parse_share_uri(l) {
            Ok(node) => nodes.push(node),
            Err(err) => {
                skipped_count += 1;
                if warnings.len() < 16 {
                    // Never echo raw URI line (may contain credentials); report line number & parser error only.
                    warnings.push(format!("line {}: skipped ({err})", idx + 1));
                }
            }
        }
    }

    ParsedSubscription {
        nodes,
        skipped_count,
        warnings,
    }
}

fn parse_via_universal_importer(text: &str) -> Result<ParsedSubscription, GuardrailError> {
    let report = import_with_report(text)
        .map_err(|e| GuardrailError::invalid_argument("url", &e.to_string()))?;
    let warnings: Vec<String> = report
        .legacy_warnings
        .iter()
        .map(|w| format!("{}: {}", w.node_name, w.code))
        .collect();
    Ok(ParsedSubscription {
        nodes: report.nodes,
        skipped_count: 0,
        warnings,
    })
}
