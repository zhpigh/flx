//! Hardened subscription URL fetcher (P0 + P1-1 + P2-1 + Wave 15B BootstrapResolver DNS):
//! - Manual hop-by-hop HTTP 3xx redirect handling (max 3 hops, NO `curl -L` / `--max-redirs`)
//! - Anti-pollution direct UDP `BootstrapResolver` (`223.5.5.5`/`119.29.29.29`) before system DNS,
//!   filtering out Fake-IP `198.18.0.0/15`, loopback, and private/non-global IPs
//! - Pins resolved IP via `curl --resolve <host>:<port>:<validated_ip>` (defeats DNS rebinding)
//! - Streams stdout via `AsyncReadExt::take(MAX + 1)` and kills `curl` immediately on >4 MiB (defeats chunked OOM)
//! - Splits DNS, timeout, HTTP status, SSRF, and transport failures into distinct error keys

use std::net::{IpAddr, Ipv4Addr};
use std::process::Stdio;
use std::time::Duration;

use flx_core::{GuardrailError, SubscriptionUserinfo};
use flx_i18n::MessageKey;
use flx_proto::BootstrapResolver;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::lookup_host;
use tokio::process::Command;

pub(crate) use crate::sub_parse::validate_sub_url;
use crate::sub_parse::{
    ValidatedSubUrl, is_allowed_subscription_ip, is_fake_ip, parse_http_response,
    resolve_redirect_url,
};

const MAX_SUB_BODY_BYTES: usize = 4 * 1024 * 1024;
const MAX_HEADER_BYTES: usize = 64 * 1024;
const MAX_REDIRECT_HOPS: usize = 3;
const MAX_SUB_IP_ATTEMPTS: usize = 2;
const SYSTEM_DNS_FALLBACK_TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Debug, Clone)]
pub(crate) struct FetchedSubscription {
    #[allow(dead_code)]
    pub initial_host: String,
    pub body: String,
    pub userinfo: Option<SubscriptionUserinfo>,
}

/// Fetch subscription body and `Subscription-Userinfo` header using `BootstrapResolver::global()`.
pub(crate) async fn fetch_subscription_body(
    initial_url: &str,
    timeout_secs: u64,
    allow_loopback_initial: bool,
) -> Result<FetchedSubscription, GuardrailError> {
    let resolver = BootstrapResolver::global();
    fetch_subscription_body_with_resolver(
        initial_url,
        timeout_secs,
        allow_loopback_initial,
        &resolver,
    )
    .await
}

/// Fetch subscription body using an explicit `BootstrapResolver` (enables zero-mock UDP DNS tests).
pub(crate) async fn fetch_subscription_body_with_resolver(
    initial_url: &str,
    timeout_secs: u64,
    allow_loopback_initial: bool,
    resolver: &BootstrapResolver,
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
        let candidate_ips = resolve_subscription_ips_with_resolver(
            &validated.host,
            validated.port,
            hop_allow_loopback,
            resolver,
        )
        .await?;
        let raw_response =
            fetch_hop_with_failover(&current_url, &validated, &candidate_ips, clamped, resolver)
                .await?;

        let (status, location, userinfo, body_bytes) =
            parse_http_response(&raw_response, &validated.host)?;
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            if hop >= MAX_REDIRECT_HOPS {
                return Err(GuardrailError::sub_fetch_failed(
                    &validated.host,
                    "subscription fetch exceeded maximum redirect hops (3)",
                ));
            }
            let Some(loc) = location else {
                return Err(GuardrailError::sub_fetch_failed(
                    &validated.host,
                    "redirect response missing Location header",
                ));
            };
            current_url = resolve_redirect_url(&current_url, &validated, &loc)?;
            continue;
        }
        if !(200..=299).contains(&status) {
            return Err(GuardrailError::sub_http_error(&validated.host, status));
        }
        if body_bytes.len() > MAX_SUB_BODY_BYTES {
            return Err(GuardrailError::invalid_argument(
                "url",
                "subscription payload exceeds 4 MiB cap",
            ));
        }
        let body = String::from_utf8(body_bytes.to_vec()).map_err(|_| {
            GuardrailError::sub_fetch_failed(
                &validated.host,
                "subscription response is not valid UTF-8",
            )
        })?;
        return Ok(FetchedSubscription {
            initial_host,
            body,
            userinfo,
        });
    }

    Err(GuardrailError::sub_fetch_failed(
        &initial_host,
        "subscription fetch exceeded maximum redirect hops (3)",
    ))
}

/// Resolve and SSRF-validate public IPs for `host` via clean `BootstrapResolver` first
/// (bypassing local Fake-IP `198.18.0.0/15` and poisoned OS resolvers), falling back to
/// SSRF-filtered system `lookup_host` only if Bootstrap DNS returns no clean addresses.
pub async fn resolve_subscription_ips_with_resolver(
    host: &str,
    port: u16,
    allow_loopback: bool,
    resolver: &BootstrapResolver,
) -> Result<Vec<IpAddr>, GuardrailError> {
    let trimmed = host.trim();
    if let Ok(ip) = trimmed.parse::<IpAddr>() {
        if !is_allowed_subscription_ip(ip, allow_loopback) {
            return Err(GuardrailError::sub_ssrf_blocked(
                trimmed,
                "SSRF guard blocked non-global subscription IP",
            ));
        }
        return Ok(vec![ip]);
    }

    let lower = trimmed.to_ascii_lowercase();
    if lower == "localhost" || lower.ends_with(".localhost") {
        if !allow_loopback {
            return Err(GuardrailError::sub_ssrf_blocked(
                trimmed,
                "SSRF guard blocked loopback/localhost subscription host",
            ));
        }
        return Ok(vec![IpAddr::V4(Ipv4Addr::LOCALHOST)]);
    }

    let mut valid_ips: Vec<IpAddr> = Vec::new();
    let mut saw_non_fakeip_blocked = false;

    if let Some(cached) = resolver.preferred_ip(trimmed)
        && is_allowed_subscription_ip(cached, allow_loopback)
    {
        valid_ips.push(cached);
    }

    // 1. Direct clean UDP Bootstrap DNS (223.5.5.5 / 119.29.29.29) — immune to host Fake-IP.
    for ip in resolver.query_bootstrap(trimmed).await {
        if is_allowed_subscription_ip(ip, allow_loopback) {
            if !valid_ips.contains(&ip) && valid_ips.len() < 4 {
                valid_ips.push(ip);
            }
        } else if !is_fake_ip(ip) {
            saw_non_fakeip_blocked = true;
        }
    }

    // 2. Only fall back to OS lookup_host if Bootstrap DNS returned zero clean public IPs.
    if valid_ips.is_empty()
        && let Ok(Ok(addrs)) =
            tokio::time::timeout(SYSTEM_DNS_FALLBACK_TIMEOUT, lookup_host((trimmed, port))).await
    {
        for sa in addrs {
            let ip = sa.ip();
            if is_allowed_subscription_ip(ip, allow_loopback) {
                if !valid_ips.contains(&ip) && valid_ips.len() < 4 {
                    valid_ips.push(ip);
                }
            } else if !is_fake_ip(ip) {
                saw_non_fakeip_blocked = true;
            }
        }
    }

    if !valid_ips.is_empty() {
        return Ok(valid_ips);
    }
    if saw_non_fakeip_blocked {
        return Err(GuardrailError::sub_ssrf_blocked(
            trimmed,
            "SSRF guard blocked DNS-resolved non-global IP",
        ));
    }
    Err(GuardrailError::sub_dns_failed(
        trimmed,
        "DNS resolution failed or returned no routable public IP",
    ))
}

async fn fetch_hop_with_failover(
    url: &str,
    validated: &ValidatedSubUrl,
    candidate_ips: &[IpAddr],
    timeout_secs: u64,
    resolver: &BootstrapResolver,
) -> Result<Vec<u8>, GuardrailError> {
    let mut last_err: Option<GuardrailError> = None;
    for &pinned_ip in candidate_ips.iter().take(MAX_SUB_IP_ATTEMPTS) {
        match fetch_single_hop_pinned(url, validated, pinned_ip, timeout_secs).await {
            Ok(bytes) => {
                if validated.host.parse::<IpAddr>().is_err() {
                    resolver.record_success(&validated.host, pinned_ip);
                }
                return Ok(bytes);
            }
            Err(err) => {
                resolver.invalidate_if_matches(&validated.host, pinned_ip);
                let retry_next_ip = matches!(
                    err.message_key,
                    MessageKey::ErrSubFetchTimeout | MessageKey::ErrSubFetchFailed
                );
                last_err = Some(err);
                if !retry_next_ip {
                    break;
                }
            }
        }
    }
    Err(last_err.unwrap_or_else(|| {
        GuardrailError::sub_dns_failed(&validated.host, "no candidate IPs available")
    }))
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

    if url
        .bytes()
        .any(|b| b < 0x20 || b == 0x7f || matches!(b, b'"' | b'\\'))
    {
        return Err(GuardrailError::invalid_argument(
            "url",
            "subscription URL contains forbidden characters for curl config",
        ));
    }

    let mut cmd = Command::new("curl");
    // RSI #19 / P1-1 / P2-1: `-q` disables ~/.curlrc, `-g` disables URL globbing, `-K -` passes URL via stdin.
    cmd.args([
        "-q",
        "-g",
        "--noproxy",
        "*",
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
        "-K",
        "-",
    ]);
    for var in [
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "ALL_PROXY",
        "http_proxy",
        "https_proxy",
        "all_proxy",
    ] {
        cmd.env_remove(var);
    }
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);

    let mut child = cmd.spawn().map_err(|e| {
        GuardrailError::sub_fetch_failed(
            &validated.host,
            &format!("failed to invoke curl: {}", e.kind()),
        )
    })?;
    if let Some(mut stdin) = child.stdin.take() {
        let cfg_line = format!("url = \"{url}\"\n");
        let write_res = tokio::time::timeout(Duration::from_secs(2), async {
            stdin.write_all(cfg_line.as_bytes()).await?;
            stdin.shutdown().await
        })
        .await;
        if !matches!(write_res, Ok(Ok(()))) {
            let _ = child.kill().await;
            let _ = child.wait().await;
            return Err(GuardrailError::sub_fetch_failed(
                &validated.host,
                "failed to pass subscription URL config to curl stdin",
            ));
        }
    }
    let stdout = child.stdout.take().ok_or_else(|| {
        GuardrailError::sub_fetch_failed(&validated.host, "failed to capture curl stdout")
    })?;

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
            return Err(GuardrailError::sub_fetch_timeout(
                &validated.host,
                "subscription fetch timed out",
            ));
        }
        Ok(Err(_)) => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            return Err(GuardrailError::sub_fetch_failed(
                &validated.host,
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
        GuardrailError::sub_fetch_failed(&validated.host, "failed waiting for curl subprocess")
    })?;
    if !status.success() {
        let code = status.code().unwrap_or(-1);
        return Err(match code {
            28 => GuardrailError::sub_fetch_timeout(
                &validated.host,
                "subscription fetch timed out (curl exit code 28)",
            ),
            6 => GuardrailError::sub_dns_failed(
                &validated.host,
                "could not resolve subscription host (curl exit code 6)",
            ),
            63 => GuardrailError::invalid_argument("url", "subscription payload exceeds 4 MiB cap"),
            _ => GuardrailError::sub_fetch_failed(
                &validated.host,
                &format!("subscription fetch failed (curl exit code {code})"),
            ),
        });
    }
    Ok(buf)
}
