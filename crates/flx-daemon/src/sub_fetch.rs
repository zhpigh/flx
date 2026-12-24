//! Hardened HTTP/HTTPS & subscription URL fetcher (`curl -q -g --noproxy * -K -` +
//! `BootstrapResolver` DNS pinning + manual 3-hop SSRF-guarded redirects + streaming OOM cap).
//!
//! Shared by subscription fetching, GeoIP/GeoSite auto-bootstrap/hot-reload, and Clash
//! `proxy-providers` / `rule-providers` controlled fetches.

use std::net::IpAddr;
use std::process::Stdio;
use std::time::Duration;

use flx_core::{GuardrailError, SubscriptionUserinfo};
use flx_i18n::MessageKey;
use flx_proto::BootstrapResolver;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;

pub use crate::http_fetch::resolve_subscription_ips_with_resolver;
use crate::http_fetch::{SubDnsOutcome, resolve_subscription_endpoint};
pub(crate) use crate::sub_parse::validate_sub_url;
use crate::sub_parse::{ValidatedSubUrl, parse_http_response, resolve_redirect_url};

const MAX_HEADER_BYTES: usize = 64 * 1024;
const MAX_REDIRECT_HOPS: usize = 3;
const MAX_SUB_IP_ATTEMPTS: usize = 2;

/// Raw HTTP response bytes returned by `fetch_bytes_hardened`.
#[derive(Debug, Clone)]
pub struct FetchedHttpBytes {
    pub initial_host: String,
    pub body: Vec<u8>,
    pub userinfo: Option<SubscriptionUserinfo>,
}

#[derive(Debug, Clone)]
pub(crate) struct FetchedSubscription {
    #[allow(dead_code)]
    pub initial_host: String,
    pub body: String,
    pub userinfo: Option<SubscriptionUserinfo>,
}

/// Hardened HTTP/HTTPS byte fetcher using `curl -q -g --noproxy * -K -` stdin URL config,
/// `BootstrapResolver` IP pinning, manual 3-hop SSRF-guarded redirects, and streaming OOM cap.
pub async fn fetch_bytes_hardened(
    initial_url: &str,
    max_body_bytes: usize,
    timeout_secs: u64,
    allow_loopback_initial: bool,
    resolver: &BootstrapResolver,
) -> Result<FetchedHttpBytes, GuardrailError> {
    fetch_bytes_hardened_with_ua(
        initial_url,
        max_body_bytes,
        timeout_secs,
        allow_loopback_initial,
        resolver,
        None,
    )
    .await
}

/// Hardened HTTP/HTTPS byte fetcher with optional custom `User-Agent` header.
pub async fn fetch_bytes_hardened_with_ua(
    initial_url: &str,
    max_body_bytes: usize,
    timeout_secs: u64,
    allow_loopback_initial: bool,
    resolver: &BootstrapResolver,
    user_agent: Option<&str>,
) -> Result<FetchedHttpBytes, GuardrailError> {
    fetch_bytes_hardened_impl(
        initial_url,
        max_body_bytes,
        timeout_secs,
        allow_loopback_initial,
        resolver,
        user_agent,
        false,
    )
    .await
}

/// Internal hardened fetcher allowing host proxy environment fallback when `allow_host_proxy_env`
/// is enabled (used exclusively for `fetch_via = "auto"` retry when Fake-IP/local proxy is active).
pub(crate) async fn fetch_bytes_hardened_impl(
    initial_url: &str,
    max_body_bytes: usize,
    timeout_secs: u64,
    allow_loopback_initial: bool,
    resolver: &BootstrapResolver,
    user_agent: Option<&str>,
    allow_host_proxy_env: bool,
) -> Result<FetchedHttpBytes, GuardrailError> {
    let clamped = timeout_secs.clamp(1, 60);
    let mut current_url = initial_url.to_string();
    let mut initial_host = String::new();

    for hop in 0..=MAX_REDIRECT_HOPS {
        let hop_allow_loopback = allow_loopback_initial && hop == 0;
        let validated = validate_sub_url(&current_url, hop_allow_loopback)?;
        if hop == 0 {
            initial_host = validated.host.clone();
        }
        let raw_response = if allow_host_proxy_env {
            fetch_single_hop_curl(
                &validated.normalized_url,
                &validated,
                None,
                max_body_bytes,
                clamped,
                user_agent,
                true,
            )
            .await?
        } else {
            match resolve_subscription_endpoint(
                &validated.host,
                validated.port,
                hop_allow_loopback,
                resolver,
            )
            .await?
            {
                SubDnsOutcome::PinnedIps(candidate_ips) => {
                    fetch_hop_with_failover(
                        &validated.normalized_url,
                        &validated,
                        &candidate_ips,
                        max_body_bytes,
                        clamped,
                        resolver,
                        user_agent,
                    )
                    .await?
                }
                SubDnsOutcome::FakeIpTransparent(_) => {
                    // Transparent local Fake-IP TUN active: fetch via validated external hostname with TLS SNI/cert checks.
                    fetch_single_hop_curl(
                        &validated.normalized_url,
                        &validated,
                        None,
                        max_body_bytes,
                        clamped,
                        user_agent,
                        false,
                    )
                    .await?
                }
            }
        };

        let (status, location, userinfo, body_bytes) =
            parse_http_response(&raw_response, &validated.host)?;
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            if hop >= MAX_REDIRECT_HOPS {
                return Err(GuardrailError::sub_fetch_failed(
                    &validated.host,
                    "HTTP fetch exceeded maximum redirect hops (3)",
                ));
            }
            let Some(loc) = location else {
                return Err(GuardrailError::sub_fetch_failed(
                    &validated.host,
                    "redirect response missing Location header",
                ));
            };
            current_url = resolve_redirect_url(&validated.normalized_url, &validated, &loc)?;
            continue;
        }
        if !(200..=299).contains(&status) {
            return Err(GuardrailError::sub_http_error(&validated.host, status));
        }
        if body_bytes.len() > max_body_bytes {
            return Err(GuardrailError::invalid_argument(
                "url",
                &format!("payload exceeds {max_body_bytes}-byte OOM cap"),
            ));
        }
        return Ok(FetchedHttpBytes {
            initial_host,
            body: body_bytes.to_vec(),
            userinfo,
        });
    }

    Err(GuardrailError::sub_fetch_failed(
        &initial_host,
        "HTTP fetch exceeded maximum redirect hops (3)",
    ))
}

async fn fetch_hop_with_failover(
    url: &str,
    validated: &ValidatedSubUrl,
    candidate_ips: &[IpAddr],
    max_body_bytes: usize,
    timeout_secs: u64,
    resolver: &BootstrapResolver,
    user_agent: Option<&str>,
) -> Result<Vec<u8>, GuardrailError> {
    let mut last_err: Option<GuardrailError> = None;
    for &pinned_ip in candidate_ips.iter().take(MAX_SUB_IP_ATTEMPTS) {
        match fetch_single_hop_curl(
            url,
            validated,
            Some(pinned_ip),
            max_body_bytes,
            timeout_secs,
            user_agent,
            false,
        )
        .await
        {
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

async fn fetch_single_hop_curl(
    url: &str,
    validated: &ValidatedSubUrl,
    pinned_ip: Option<IpAddr>,
    max_body_bytes: usize,
    timeout_secs: u64,
    user_agent: Option<&str>,
    allow_host_proxy_env: bool,
) -> Result<Vec<u8>, GuardrailError> {
    if url
        .bytes()
        .any(|b| b < 0x20 || b == 0x7f || matches!(b, b'"' | b'\\'))
    {
        return Err(GuardrailError::invalid_argument(
            "url",
            "URL contains forbidden characters for curl config",
        ));
    }
    let max_time = timeout_secs.to_string();
    let max_size = max_body_bytes.to_string();
    let resolve_pin = pinned_ip.map(|ip| {
        let host_part = if validated.host.contains(':') {
            format!("[{}]", validated.host)
        } else {
            validated.host.clone()
        };
        let ip_part = match ip {
            IpAddr::V4(v4) => v4.to_string(),
            IpAddr::V6(v6) => format!("[{v6}]"),
        };
        format!("{host_part}:{}:{ip_part}", validated.port)
    });

    let mut cmd = Command::new("curl");
    // RSI #19 / P1-1 / P2-1: `-q` disables ~/.curlrc, `-g` disables URL globbing, `-K -` passes URL via stdin.
    cmd.args(["-q", "-g"]);
    if !allow_host_proxy_env {
        cmd.args(["--noproxy", "*"]);
    }
    cmd.args([
        "--proto",
        "=http,https",
        "--max-filesize",
        &max_size,
        "--connect-timeout",
        "8",
        "--max-time",
        &max_time,
    ]);
    if let Some(ref pin) = resolve_pin {
        cmd.args(["--resolve", pin]);
    }
    cmd.args(["-sS", "-i", "-K", "-"]);
    if let Some(ua) = user_agent.filter(|s| !s.is_empty()) {
        cmd.args(["-A", ua]);
    }
    if !allow_host_proxy_env {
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
                "failed to pass URL config to curl stdin",
            ));
        }
    }
    let stdout = child.stdout.take().ok_or_else(|| {
        GuardrailError::sub_fetch_failed(&validated.host, "failed to capture curl stdout")
    })?;
    let hard_cap = max_body_bytes.saturating_add(MAX_HEADER_BYTES);
    let mut buf = Vec::new();
    match tokio::time::timeout(
        Duration::from_secs(timeout_secs.saturating_add(5)),
        stdout.take((hard_cap + 1) as u64).read_to_end(&mut buf),
    )
    .await
    {
        Err(_) => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            return Err(GuardrailError::sub_fetch_timeout(
                &validated.host,
                "HTTP fetch timed out",
            ));
        }
        Ok(Err(_)) => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            return Err(GuardrailError::sub_fetch_failed(
                &validated.host,
                "failed to read HTTP response stream",
            ));
        }
        Ok(Ok(_)) => {}
    }
    if buf.len() > hard_cap {
        let _ = child.kill().await;
        let _ = child.wait().await;
        return Err(GuardrailError::invalid_argument(
            "url",
            &format!("payload exceeds {max_body_bytes}-byte OOM cap"),
        ));
    }
    let status = child.wait().await.map_err(|_| {
        GuardrailError::sub_fetch_failed(&validated.host, "failed waiting for curl subprocess")
    })?;
    if !status.success() {
        let code = status.code().unwrap_or(-1);
        return Err(match code {
            28 => GuardrailError::sub_fetch_timeout(&validated.host, "HTTP fetch timed out (28)"),
            6 => GuardrailError::sub_dns_failed(&validated.host, "could not resolve host (6)"),
            63 => GuardrailError::invalid_argument("url", "payload exceeds OOM cap"),
            _ => GuardrailError::sub_fetch_failed(
                &validated.host,
                &format!("HTTP fetch failed (curl exit code {code})"),
            ),
        });
    }
    Ok(buf)
}
