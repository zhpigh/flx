//! Hardened SSRF-guarded HTTP/HTTPS POST client for Route 1 (`anonymous-relay`).
//!
//! Enforces compact payload size cap (`<= 16 KiB`), HTTPS-only in production, `BootstrapResolver`
//! DNS pinning, zero cookies/auth headers, and direct loopback `TcpStream` POST for zero-mock tests.

use std::net::{IpAddr, SocketAddr};
use std::process::Stdio;
use std::time::Duration;

use flx_core::{GuardrailError, MAX_ANONYMOUS_PAYLOAD_BYTES};
use flx_proto::BootstrapResolver;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::process::Command;

use crate::http_fetch::resolve_subscription_ips_with_resolver;
use crate::sub_parse::validate_sub_url;

const MAX_RELAY_RESPONSE_BYTES: usize = 16 * 1024;
const RELAY_TIMEOUT_SECS: u64 = 12;

/// Structured outcome returned after a consented anonymous relay POST succeeds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelaySubmitOutcome {
    pub http_status: u16,
    pub tracking_url: Option<String>,
    pub response_id: Option<String>,
}

/// Submit a verified compact `sovereign.feedback.v1` JSON payload to an anonymous relay endpoint.
pub(crate) async fn post_anonymous_relay(
    endpoint: &str,
    compact_json: &str,
    allow_loopback: bool,
) -> Result<RelaySubmitOutcome, GuardrailError> {
    if compact_json.len() > MAX_ANONYMOUS_PAYLOAD_BYTES {
        return Err(GuardrailError::invalid_argument(
            "payload",
            "sanitized feedback payload exceeds 16 KiB anonymous relay limit",
        ));
    }
    let validated = validate_sub_url(endpoint, allow_loopback)?;
    if validated.scheme != "https" && !allow_loopback {
        return Err(GuardrailError::invalid_argument(
            "relay_url",
            "anonymous relay requires https:// scheme",
        ));
    }
    let resolver = BootstrapResolver::global();
    let ips = resolve_subscription_ips_with_resolver(
        &validated.host,
        validated.port,
        allow_loopback,
        &resolver,
    )
    .await?;
    let pinned_ip = *ips.first().ok_or_else(|| {
        GuardrailError::sub_dns_failed(&validated.host, "no valid IP resolved for feedback relay")
    })?;

    if validated.scheme == "http" && allow_loopback && pinned_ip.is_loopback() {
        let path_and_query = extract_path_and_query(endpoint);
        return post_loopback_http(
            pinned_ip,
            validated.port,
            &validated.host,
            path_and_query,
            compact_json,
        )
        .await;
    }

    post_https_curl(
        endpoint,
        &validated.host,
        validated.port,
        pinned_ip,
        compact_json,
    )
    .await
}

fn extract_path_and_query(url: &str) -> &str {
    let Some((_, after_scheme)) = url.split_once("://") else {
        return "/";
    };
    match after_scheme.find('/') {
        Some(idx) => {
            let tail = &after_scheme[idx..];
            tail.split('#').next().unwrap_or("/")
        }
        None => "/",
    }
}

async fn post_loopback_http(
    ip: IpAddr,
    port: u16,
    host: &str,
    path_and_query: &str,
    body: &str,
) -> Result<RelaySubmitOutcome, GuardrailError> {
    let addr = SocketAddr::new(ip, port);
    let mut stream = tokio::time::timeout(Duration::from_secs(5), TcpStream::connect(addr))
        .await
        .map_err(|_| GuardrailError::sub_fetch_timeout(host, "feedback relay connect timed out"))?
        .map_err(|e| {
            GuardrailError::sub_fetch_failed(host, &format!("feedback relay connect failed: {e}"))
        })?;

    let req = format!(
        "POST {path_and_query} HTTP/1.1\r\n\
         Host: {host}:{port}\r\n\
         User-Agent: flx-feedback/1\r\n\
         Content-Type: application/json\r\n\
         Content-Length: {}\r\n\
         Connection: close\r\n\r\n\
         {body}",
        body.len()
    );
    tokio::time::timeout(Duration::from_secs(5), stream.write_all(req.as_bytes()))
        .await
        .map_err(|_| GuardrailError::sub_fetch_timeout(host, "feedback relay write timed out"))?
        .map_err(|e| {
            GuardrailError::sub_fetch_failed(host, &format!("feedback relay write failed: {e}"))
        })?;

    let mut raw = Vec::new();
    tokio::time::timeout(
        Duration::from_secs(RELAY_TIMEOUT_SECS),
        stream
            .take((MAX_RELAY_RESPONSE_BYTES + 1) as u64)
            .read_to_end(&mut raw),
    )
    .await
    .map_err(|_| GuardrailError::sub_fetch_timeout(host, "feedback relay read timed out"))?
    .map_err(|e| {
        GuardrailError::sub_fetch_failed(host, &format!("feedback relay read failed: {e}"))
    })?;

    parse_relay_http_response(host, &raw)
}

async fn post_https_curl(
    url: &str,
    host: &str,
    port: u16,
    pinned_ip: IpAddr,
    body: &str,
) -> Result<RelaySubmitOutcome, GuardrailError> {
    if url
        .bytes()
        .any(|b| b < 0x20 || b == 0x7f || matches!(b, b'"' | b'\\'))
    {
        return Err(GuardrailError::invalid_argument(
            "relay_url",
            "relay URL contains forbidden control or quote characters",
        ));
    }
    let ip_lit = match pinned_ip {
        IpAddr::V4(v4) => v4.to_string(),
        IpAddr::V6(v6) => format!("[{v6}]"),
    };
    let resolve_pin = format!("{host}:{port}:{ip_lit}");
    let max_time = RELAY_TIMEOUT_SECS.to_string();

    let mut cmd = Command::new("curl");
    cmd.args([
        "-q",
        "-g",
        "--noproxy",
        "*",
        "--proto",
        "=https",
        "--connect-timeout",
        "8",
        "--max-time",
        &max_time,
        "--resolve",
        &resolve_pin,
        "-sS",
        "-i",
        "-X",
        "POST",
        "-H",
        "Content-Type: application/json",
        "-H",
        "User-Agent: flx-feedback/1",
        "--data-binary",
        "@-",
        url,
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
        let write_res = tokio::time::timeout(Duration::from_secs(3), async {
            stdin.write_all(body.as_bytes()).await?;
            stdin.shutdown().await
        })
        .await;
        if !matches!(write_res, Ok(Ok(()))) {
            let _ = child.kill().await;
            let _ = child.wait().await;
            return Err(GuardrailError::sub_fetch_failed(
                host,
                "failed to stream sanitized payload to curl",
            ));
        }
    }
    let stdout = child.stdout.take().ok_or_else(|| {
        GuardrailError::sub_fetch_failed(host, "failed to capture feedback relay response")
    })?;
    let mut buf = Vec::new();
    let read_res = tokio::time::timeout(
        Duration::from_secs(RELAY_TIMEOUT_SECS + 3),
        stdout
            .take((MAX_RELAY_RESPONSE_BYTES + 1) as u64)
            .read_to_end(&mut buf),
    )
    .await;
    match read_res {
        Ok(Ok(_)) => {
            let _ = child.wait().await;
            parse_relay_http_response(host, &buf)
        }
        Err(_) => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            Err(GuardrailError::sub_fetch_timeout(
                host,
                "feedback relay timed out",
            ))
        }
        Ok(Err(_)) => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            Err(GuardrailError::sub_fetch_failed(
                host,
                "failed to read feedback relay response",
            ))
        }
    }
}

fn parse_relay_http_response(host: &str, raw: &[u8]) -> Result<RelaySubmitOutcome, GuardrailError> {
    let text = String::from_utf8_lossy(raw);
    let (head, body) = text
        .split_once("\r\n\r\n")
        .or_else(|| text.split_once("\n\n"))
        .ok_or_else(|| {
            GuardrailError::sub_fetch_failed(host, "malformed HTTP response from feedback relay")
        })?;
    let status_line = head.lines().next().unwrap_or("");
    let http_status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| {
            GuardrailError::sub_fetch_failed(host, "missing HTTP status from feedback relay")
        })?;
    if !(200..300).contains(&http_status) {
        return Err(GuardrailError::sub_fetch_failed(
            host,
            &format!("feedback relay returned HTTP {http_status}"),
        ));
    }
    let parsed: Option<Value> = flx_core::parse_strict_json_str(body.trim()).ok();
    let tracking_url = parsed
        .as_ref()
        .and_then(|v| v.get("tracking_url").or_else(|| v.get("url")))
        .and_then(Value::as_str)
        .map(String::from);
    let response_id = parsed
        .as_ref()
        .and_then(|v| v.get("id"))
        .and_then(Value::as_str)
        .map(String::from);
    Ok(RelaySubmitOutcome {
        http_status,
        tracking_url,
        response_id,
    })
}
