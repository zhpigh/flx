//! Subscription fetch route (`auto` | `direct` | `proxy`) & custom User-Agent execution helpers.

use std::net::SocketAddr;
use std::process::Stdio;
use std::time::Duration;

use flx_core::{GuardrailError, SubFetchVia, resolve_sub_user_agent_header};
use flx_i18n::MessageKey;
use flx_proto::BootstrapResolver;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;

use crate::sub_fetch::{
    FetchedHttpBytes, FetchedSubscription, fetch_bytes_hardened_impl, fetch_bytes_hardened_with_ua,
    validate_sub_url,
};
use crate::sub_parse::{parse_http_response, resolve_redirect_url};

const MAX_SUB_BODY_BYTES: usize = 4 * 1024 * 1024;
const MAX_HEADER_BYTES: usize = 64 * 1024;
const MAX_REDIRECT_HOPS: usize = 3;

fn has_host_proxy_env() -> bool {
    [
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
        "ALL_PROXY",
        "all_proxy",
    ]
    .iter()
    .any(|k| std::env::var(k).is_ok_and(|v| !v.trim().is_empty()))
}

/// Per-request subscription fetch routing & User-Agent options.
#[derive(Debug, Clone)]
pub(crate) struct SubFetchOptions {
    pub fetch_via: SubFetchVia,
    pub user_agent: String,
    pub proxy_addr: Option<SocketAddr>,
}

impl Default for SubFetchOptions {
    fn default() -> Self {
        Self {
            fetch_via: SubFetchVia::Auto,
            user_agent: "flx".to_string(),
            proxy_addr: None,
        }
    }
}

/// Fetch subscription body honoring `fetch_via` (`auto` | `direct` | `proxy`) and `user_agent`.
pub(crate) async fn fetch_subscription_body_with_opts(
    initial_url: &str,
    timeout_secs: u64,
    allow_loopback_initial: bool,
    opts: &SubFetchOptions,
) -> Result<FetchedSubscription, GuardrailError> {
    let resolver = BootstrapResolver::global();
    let ua_header = resolve_sub_user_agent_header(&opts.user_agent);
    let fetched = match opts.fetch_via {
        SubFetchVia::Direct => {
            fetch_bytes_hardened_with_ua(
                initial_url,
                MAX_SUB_BODY_BYTES,
                timeout_secs,
                allow_loopback_initial,
                &resolver,
                Some(&ua_header),
            )
            .await?
        }
        SubFetchVia::Proxy => {
            let proxy = opts.proxy_addr.ok_or_else(|| {
                GuardrailError::sub_fetch_failed(
                    "proxy",
                    "fetch_via=proxy requires an active local mixed proxy port",
                )
            })?;
            fetch_bytes_via_local_proxy(
                initial_url,
                MAX_SUB_BODY_BYTES,
                timeout_secs,
                allow_loopback_initial,
                proxy,
                &ua_header,
            )
            .await?
        }
        SubFetchVia::Auto => {
            match fetch_bytes_hardened_with_ua(
                initial_url,
                MAX_SUB_BODY_BYTES,
                timeout_secs,
                allow_loopback_initial,
                &resolver,
                Some(&ua_header),
            )
            .await
            {
                Ok(v) => v,
                Err(direct_err) => {
                    let can_fallback = matches!(
                        direct_err.message_key,
                        MessageKey::ErrSubFetchTimeout
                            | MessageKey::ErrSubDnsFailed
                            | MessageKey::ErrSubFetchFailed
                    );
                    if can_fallback {
                        if let Some(proxy) = opts.proxy_addr
                            && let Ok(ok) = fetch_bytes_via_local_proxy(
                                initial_url,
                                MAX_SUB_BODY_BYTES,
                                timeout_secs,
                                allow_loopback_initial,
                                proxy,
                                &ua_header,
                            )
                            .await
                        {
                            ok
                        } else if has_host_proxy_env() {
                            fetch_bytes_hardened_impl(
                                initial_url,
                                MAX_SUB_BODY_BYTES,
                                timeout_secs,
                                allow_loopback_initial,
                                &resolver,
                                Some(&ua_header),
                                true,
                            )
                            .await
                            .map_err(|_| direct_err)?
                        } else {
                            return Err(direct_err);
                        }
                    } else {
                        return Err(direct_err);
                    }
                }
            }
        }
    };

    let body = String::from_utf8(fetched.body).map_err(|_| {
        GuardrailError::sub_fetch_failed(
            &fetched.initial_host,
            "subscription response is not valid UTF-8",
        )
    })?;
    Ok(FetchedSubscription {
        initial_host: fetched.initial_host,
        body,
        userinfo: fetched.userinfo,
    })
}

async fn fetch_bytes_via_local_proxy(
    initial_url: &str,
    max_body_bytes: usize,
    timeout_secs: u64,
    allow_loopback_initial: bool,
    proxy_addr: SocketAddr,
    ua_header: &str,
) -> Result<FetchedHttpBytes, GuardrailError> {
    if !proxy_addr.ip().is_loopback() {
        return Err(GuardrailError::invalid_argument(
            "proxy_addr",
            "local proxy fetch address must be strictly loopback",
        ));
    }
    let clamped = timeout_secs.clamp(1, 60);
    let mut current_url = initial_url.to_string();
    let mut initial_host = String::new();
    let proxy_url = format!("http://{proxy_addr}");

    for hop in 0..=MAX_REDIRECT_HOPS {
        let hop_allow_loopback = allow_loopback_initial && hop == 0;
        let validated = validate_sub_url(&current_url, hop_allow_loopback)?;
        if hop == 0 {
            initial_host = validated.host.clone();
        }
        let raw_response = fetch_single_hop_via_proxy(
            &validated.normalized_url,
            &validated.host,
            &proxy_url,
            max_body_bytes,
            clamped,
            ua_header,
        )
        .await?;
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

async fn fetch_single_hop_via_proxy(
    url: &str,
    host: &str,
    proxy_url: &str,
    max_body_bytes: usize,
    timeout_secs: u64,
    ua_header: &str,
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
    let mut cmd = Command::new("curl");
    cmd.args([
        "-q",
        "-g",
        "--proxy",
        proxy_url,
        "--proto",
        "=http,https",
        "--max-filesize",
        &max_size,
        "--connect-timeout",
        "8",
        "--max-time",
        &max_time,
        "-A",
        ua_header,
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
        GuardrailError::sub_fetch_failed(host, &format!("failed to invoke curl: {}", e.kind()))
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
                host,
                "failed to pass URL config to curl stdin",
            ));
        }
    }
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| GuardrailError::sub_fetch_failed(host, "failed to capture curl stdout"))?;
    let hard_cap = max_body_bytes.saturating_add(MAX_HEADER_BYTES);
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
                host,
                "HTTP proxy fetch timed out",
            ));
        }
        Ok(Err(_)) => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            return Err(GuardrailError::sub_fetch_failed(
                host,
                "failed to read HTTP proxy response stream",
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
    let status = child
        .wait()
        .await
        .map_err(|_| GuardrailError::sub_fetch_failed(host, "failed waiting for curl"))?;
    if !status.success() {
        let code = status.code().unwrap_or(-1);
        return Err(match code {
            28 => GuardrailError::sub_fetch_timeout(host, "HTTP proxy fetch timed out (code 28)"),
            6 => GuardrailError::sub_dns_failed(host, "proxy DNS failed (code 6)"),
            _ => {
                GuardrailError::sub_fetch_failed(host, &format!("proxy fetch failed (code {code})"))
            }
        });
    }
    Ok(buf)
}
