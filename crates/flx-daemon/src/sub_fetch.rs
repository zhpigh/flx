//! Hardened subscription URL fetcher (P0 + P1-1 + P2-1):
//! - Manual hop-by-hop HTTP 3xx redirect handling (max 3 hops, NO `curl -L` / `--max-redirs`)
//! - Strict global-unicast IP check on every hop after `tokio::net::lookup_host`
//! - Pins resolved IP via `curl --resolve <host>:<port>:<validated_ip>` (defeats DNS rebinding)
//! - Streams stdout via `AsyncReadExt::take(MAX + 1)` and kills `curl` immediately on >4 MiB (defeats chunked OOM)

use std::net::IpAddr;
use std::process::Stdio;
use std::time::Duration;

use flx_core::{GuardrailError, SubscriptionUserinfo};
use tokio::io::AsyncReadExt;
use tokio::net::lookup_host;
use tokio::process::Command;

pub(crate) use crate::sub_parse::validate_sub_url;
use crate::sub_parse::{ValidatedSubUrl, is_allowed_subscription_ip, resolve_redirect_url};

const MAX_SUB_BODY_BYTES: usize = 4 * 1024 * 1024;
const MAX_HEADER_BYTES: usize = 64 * 1024;
const MAX_REDIRECT_HOPS: usize = 3;

#[derive(Debug, Clone)]
pub(crate) struct FetchedSubscription {
    #[allow(dead_code)]
    pub initial_host: String,
    pub body: String,
    pub userinfo: Option<SubscriptionUserinfo>,
}

/// Fetch subscription body and `Subscription-Userinfo` header across up to 3 manually-validated
/// HTTP redirects, pinning every hop's resolved IP via `curl --resolve` and enforcing a 4 MiB cap.
pub(crate) async fn fetch_subscription_body(
    initial_url: &str,
    timeout_secs: u64,
    allow_loopback_initial: bool,
) -> Result<FetchedSubscription, GuardrailError> {
    let clamped = timeout_secs.clamp(1, 60);
    let mut current_url = initial_url.to_string();
    let mut initial_host = String::new();

    for hop in 0..=MAX_REDIRECT_HOPS {
        // Redirects (hop > 0) NEVER allow loopback even under test mode, blocking 302 -> 127.0.0.1 SSRF.
        let hop_allow_loopback = allow_loopback_initial && hop == 0;
        let validated = validate_sub_url(&current_url, hop_allow_loopback)?;
        if hop == 0 {
            initial_host = validated.host.clone();
        }
        let pinned_ip = resolve_and_validate_ip(&validated, hop_allow_loopback).await?;
        let raw_response =
            fetch_single_hop_pinned(&current_url, &validated, pinned_ip, clamped).await?;

        let (status, location, userinfo, body_bytes) = parse_http_response(&raw_response)?;
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            if hop >= MAX_REDIRECT_HOPS {
                return Err(GuardrailError::invalid_argument(
                    "url",
                    "subscription fetch exceeded maximum redirect hops (3)",
                ));
            }
            let Some(loc) = location else {
                return Err(GuardrailError::invalid_argument(
                    "url",
                    "redirect response missing Location header",
                ));
            };
            current_url = resolve_redirect_url(&current_url, &validated, &loc)?;
            continue;
        }
        if !(200..=299).contains(&status) {
            return Err(GuardrailError::invalid_argument(
                "url",
                &format!("subscription fetch failed (HTTP {status})"),
            ));
        }
        if body_bytes.len() > MAX_SUB_BODY_BYTES {
            return Err(GuardrailError::invalid_argument(
                "url",
                "subscription payload exceeds 4 MiB cap",
            ));
        }
        let body = String::from_utf8(body_bytes.to_vec()).map_err(|_| {
            GuardrailError::invalid_argument("url", "subscription response is not valid UTF-8")
        })?;
        return Ok(FetchedSubscription {
            initial_host,
            body,
            userinfo,
        });
    }

    Err(GuardrailError::invalid_argument(
        "url",
        "subscription fetch exceeded maximum redirect hops (3)",
    ))
}

async fn resolve_and_validate_ip(
    validated: &ValidatedSubUrl,
    allow_loopback: bool,
) -> Result<IpAddr, GuardrailError> {
    if let Ok(ip) = validated.host.parse::<IpAddr>() {
        if !is_allowed_subscription_ip(ip, allow_loopback) {
            return Err(GuardrailError::invalid_argument(
                "url",
                "SSRF guard blocked non-global subscription IP",
            ));
        }
        return Ok(ip);
    }

    let addrs = tokio::time::timeout(
        Duration::from_secs(5),
        lookup_host((validated.host.as_str(), validated.port)),
    )
    .await
    .map_err(|_| GuardrailError::invalid_argument("url", "DNS resolution timed out"))?
    .map_err(|_| GuardrailError::invalid_argument("url", "DNS resolution failed"))?;

    let mut chosen: Option<IpAddr> = None;
    for sa in addrs {
        if !is_allowed_subscription_ip(sa.ip(), allow_loopback) {
            return Err(GuardrailError::invalid_argument(
                "url",
                "SSRF guard blocked DNS-resolved non-global IP",
            ));
        }
        if chosen.is_none() {
            chosen = Some(sa.ip());
        }
    }
    chosen.ok_or_else(|| GuardrailError::invalid_argument("url", "DNS returned no addresses"))
}

async fn fetch_single_hop_pinned(
    url: &str,
    validated: &ValidatedSubUrl,
    pinned_ip: IpAddr,
    timeout_secs: u64,
) -> Result<Vec<u8>, GuardrailError> {
    let max_time = timeout_secs.to_string();
    let max_size = MAX_SUB_BODY_BYTES.to_string();
    let host_part = if validated.host.contains(':') {
        format!("[{}]", validated.host)
    } else {
        validated.host.clone()
    };
    let ip_part = match pinned_ip {
        IpAddr::V4(v4) => v4.to_string(),
        IpAddr::V6(v6) => format!("[{v6}]"),
    };
    let resolve_pin = format!("{host_part}:{}:{ip_part}", validated.port);

    let mut cmd = Command::new("curl");
    cmd.args([
        "--proto",
        "=http,https",
        "--max-filesize",
        &max_size,
        "--connect-timeout",
        "8",
        "--max-time",
        &max_time,
        "--resolve",
        &resolve_pin,
        "-sS",
        "-i",
        "--",
        url,
    ]);
    cmd.stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);

    let mut child = cmd.spawn().map_err(|e| {
        GuardrailError::invalid_argument("url", &format!("failed to invoke curl: {}", e.kind()))
    })?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| GuardrailError::invalid_argument("url", "failed to capture curl stdout"))?;

    // P2-1: Stream-cap stdout via `take(MAX + 1)` so chunked responses without Content-Length cannot OOM.
    let hard_cap = MAX_SUB_BODY_BYTES + MAX_HEADER_BYTES;
    let mut buf = Vec::new();
    let read_res = tokio::time::timeout(
        Duration::from_secs(timeout_secs.saturating_add(5)),
        stdout.take((hard_cap + 1) as u64).read_to_end(&mut buf),
    )
    .await;

    match read_res {
        Err(_) => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            return Err(GuardrailError::invalid_argument(
                "url",
                "subscription fetch timed out",
            ));
        }
        Ok(Err(_)) => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            return Err(GuardrailError::invalid_argument(
                "url",
                "failed to read subscription stream",
            ));
        }
        Ok(Ok(_)) => {}
    }

    if buf.len() > hard_cap {
        let _ = child.kill().await;
        let _ = child.wait().await;
        return Err(GuardrailError::invalid_argument(
            "url",
            "subscription payload exceeds 4 MiB cap",
        ));
    }

    let status = child.wait().await.map_err(|_| {
        GuardrailError::invalid_argument("url", "failed waiting for curl subprocess")
    })?;
    if !status.success() {
        let code = status.code().unwrap_or(-1);
        return Err(GuardrailError::invalid_argument(
            "url",
            &format!("subscription fetch failed (curl exit code {code})"),
        ));
    }
    Ok(buf)
}

type ParsedHttpResponse<'a> = (u16, Option<String>, Option<SubscriptionUserinfo>, &'a [u8]);

fn parse_http_response(raw: &[u8]) -> Result<ParsedHttpResponse<'_>, GuardrailError> {
    let mut slice = raw;
    loop {
        let Some(pos) = slice.windows(4).position(|w| w == b"\r\n\r\n") else {
            return Err(GuardrailError::invalid_argument(
                "url",
                "malformed HTTP response from subscription server",
            ));
        };
        let header_text = std::str::from_utf8(&slice[..pos]).map_err(|_| {
            GuardrailError::invalid_argument("url", "non-UTF8 HTTP headers from subscription")
        })?;
        let rest = &slice[pos + 4..];
        let mut lines = header_text.split("\r\n");
        let status_line = lines.next().unwrap_or("");
        let status = status_line
            .split_whitespace()
            .nth(1)
            .and_then(|s| s.parse::<u16>().ok())
            .ok_or_else(|| {
                GuardrailError::invalid_argument("url", "invalid HTTP status line in subscription")
            })?;
        if (100..200).contains(&status) {
            slice = rest;
            continue;
        }
        let mut location = None;
        let mut userinfo = None;
        for line in lines {
            if let Some((k, v)) = line.split_once(':') {
                let key = k.trim();
                let val = v.trim();
                if key.eq_ignore_ascii_case("location") && !val.is_empty() {
                    location = Some(val.to_string());
                } else if key.eq_ignore_ascii_case("subscription-userinfo") {
                    userinfo = SubscriptionUserinfo::parse_header(val);
                }
            }
        }
        return Ok((status, location, userinfo, rest));
    }
}
