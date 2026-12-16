//! Hardened SSRF-guarded HTTP/HTTPS POST client for Route 1 (`anonymous-relay`).
//!
//! Enforces `<= 16 KiB` payload cap, trailing-dot host stripping before SSRF validation and
//! `--resolve` binding, trusted relay allowlist, `curl -q -g --noproxy * -K -` stdin config
//! (zero URL/body on argv), `--max-filesize` + hard response-size rejection, and `Expect:` clearing.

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

pub const MAX_RELAY_RESPONSE_BYTES: usize = 16 * 1024;
const MAX_RELAY_HEADER_BYTES: usize = 4 * 1024;
const RELAY_TIMEOUT_SECS: u64 = 12;
const TRUSTED_RELAY_HOST: &str = "feedback.flx.network";
const TRUSTED_RELAY_PATH: &str = "/v1/submit";
const PROXY_ENV_VARS: &[&str] = &[
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "ALL_PROXY",
    "http_proxy",
    "https_proxy",
    "all_proxy",
];

/// Structured outcome returned after a consented anonymous relay POST succeeds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelaySubmitOutcome {
    pub http_status: u16,
    pub tracking_url: Option<String>,
    pub response_id: Option<String>,
}

/// Prepared `curl` CLI arguments and `-K -` stdin config (exposed for zero-mock verification).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CurlRelayInvocation {
    pub args: Vec<String>,
    pub stdin_config: String,
    pub resolve_pin: String,
}

fn bad_url(msg: &str) -> GuardrailError {
    GuardrailError::invalid_argument("relay_url", msg)
}

fn too_large(msg: &str) -> GuardrailError {
    GuardrailError::invalid_argument("relay_response", msg)
}

fn fetch_err(host: &str, msg: &str) -> GuardrailError {
    GuardrailError::sub_fetch_failed(host, msg)
}

/// Submit a verified compact `sovereign.feedback.v1` JSON payload to a trusted anonymous relay.
pub async fn post_anonymous_relay(
    endpoint: &str,
    compact_json: &str,
    allow_loopback: bool,
) -> Result<RelaySubmitOutcome, GuardrailError> {
    if compact_json.len() > MAX_ANONYMOUS_PAYLOAD_BYTES {
        return Err(GuardrailError::invalid_argument(
            "payload",
            "exceeds 16 KiB",
        ));
    }
    let (url, host) = canonicalize_relay_endpoint(endpoint)?;
    let validated = validate_sub_url(&url, allow_loopback)?;
    let pinned_host = validated.host.trim_end_matches('.').to_ascii_lowercase();
    if pinned_host.is_empty() || pinned_host != host {
        return Err(bad_url("canonical host mismatch"));
    }
    if validated.scheme != "https" && !allow_loopback {
        return Err(bad_url("anonymous relay requires https:// scheme"));
    }
    let path = url
        .split_once("://")
        .and_then(|(_, a)| a.find('/').map(|i| a[i..].split('#').next().unwrap_or("/")))
        .unwrap_or("/");
    let is_official = validated.scheme == "https"
        && pinned_host == TRUSTED_RELAY_HOST
        && validated.port == 443
        && path == TRUSTED_RELAY_PATH;
    let is_loopback = pinned_host == "localhost"
        || pinned_host.ends_with(".localhost")
        || pinned_host
            .parse::<IpAddr>()
            .is_ok_and(|ip| ip.is_loopback());
    if !is_official && !(allow_loopback && is_loopback) {
        return Err(bad_url(
            "only trusted official feedback relay endpoints are allowed",
        ));
    }
    let resolver = BootstrapResolver::global();
    let ips = resolve_subscription_ips_with_resolver(
        &pinned_host,
        validated.port,
        allow_loopback,
        &resolver,
    )
    .await?;
    let ip = *ips
        .first()
        .ok_or_else(|| GuardrailError::sub_dns_failed(&pinned_host, "no valid IP resolved"))?;
    if validated.scheme == "http" && allow_loopback && ip.is_loopback() {
        return post_loopback_http(ip, validated.port, &pinned_host, path, compact_json).await;
    }
    post_https_curl(&url, &pinned_host, validated.port, ip, compact_json).await
}

/// Strip trailing dots from host and validate control/quote/userinfo safety before SSRF checks.
pub fn canonicalize_relay_endpoint(endpoint: &str) -> Result<(String, String), GuardrailError> {
    let trimmed = endpoint.trim();
    if trimmed.is_empty()
        || trimmed
            .bytes()
            .any(|b| b <= 0x20 || b == 0x7f || matches!(b, b'"' | b'\\'))
    {
        return Err(bad_url("forbidden whitespace, control, or quote character"));
    }
    let (scheme_raw, after) = trimmed
        .split_once("://")
        .ok_or_else(|| bad_url("missing URL scheme"))?;
    let scheme = scheme_raw.to_ascii_lowercase();
    if scheme != "https" && scheme != "http" {
        return Err(bad_url("scheme must be https or http"));
    }
    let idx = after.find(['/', '?', '#']).unwrap_or(after.len());
    let (authority, rest) = (&after[..idx], &after[idx..]);
    if authority.is_empty() || authority.contains('@') {
        return Err(bad_url("invalid authority or userinfo"));
    }
    let (raw_host, port_part, is_ipv6) = if let Some(inner) = authority.strip_prefix('[') {
        let (v6, tail) = inner
            .split_once(']')
            .ok_or_else(|| bad_url("malformed IPv6 authority"))?;
        if !tail.is_empty() && !tail.starts_with(':') {
            return Err(bad_url("malformed IPv6 port"));
        }
        (v6, tail, true)
    } else if let Some((h, p)) = authority.split_once(':') {
        if p.contains(':') {
            return Err(bad_url("ambiguous colon in host"));
        }
        (h, &authority[h.len()..], false)
    } else {
        (authority, "", false)
    };
    let host = if is_ipv6 {
        if raw_host.contains('%')
            || raw_host.ends_with('.')
            || raw_host.parse::<std::net::Ipv6Addr>().is_err()
        {
            return Err(bad_url("invalid IPv6 literal or forbidden zone identifier"));
        }
        raw_host.to_ascii_lowercase()
    } else {
        raw_host.trim_end_matches('.').to_ascii_lowercase()
    };
    if host.is_empty() || host.starts_with('.') || host.contains("..") {
        return Err(bad_url("malformed host after trailing-dot strip"));
    }
    let auth_host = if is_ipv6 {
        format!("[{host}]")
    } else {
        host.clone()
    };
    Ok((format!("{scheme}://{auth_host}{port_part}{rest}"), host))
}

/// Build hardened `curl -q -g --noproxy * -K -` invocation (zero URL/body on argv).
pub fn build_curl_relay_invocation(
    url: &str,
    host: &str,
    port: u16,
    pinned_ip: IpAddr,
    body: &str,
) -> Result<CurlRelayInvocation, GuardrailError> {
    let h = host.trim_end_matches('.');
    let hp = if h.contains(':') {
        format!("[{h}]")
    } else {
        h.to_string()
    };
    let ip_lit = match pinned_ip {
        IpAddr::V4(v4) => v4.to_string(),
        IpAddr::V6(v6) => format!("[{v6}]"),
    };
    let resolve_pin = format!("{hp}:{port}:{ip_lit}");
    let u = escape_curl_config_value(url, "relay_url")?;
    let b = escape_curl_config_value(body, "payload")?;
    let stdin_config = format!("url = \"{u}\"\ndata-raw = \"{b}\"\n");
    let mut args: Vec<String> =
        "-q -g --noproxy * --proto =https --connect-timeout 8 -sS -i -X POST"
            .split(' ')
            .map(String::from)
            .collect();
    for (k, v) in [
        ("--max-filesize", MAX_RELAY_RESPONSE_BYTES.to_string()),
        ("--max-time", RELAY_TIMEOUT_SECS.to_string()),
        ("--resolve", resolve_pin.clone()),
        ("-H", "Content-Type: application/json".into()),
        ("-H", "User-Agent: flx-feedback/1".into()),
        ("-H", "Expect:".into()),
        ("-K", "-".into()),
    ] {
        args.extend([k.to_string(), v]);
    }
    Ok(CurlRelayInvocation {
        args,
        stdin_config,
        resolve_pin,
    })
}

fn escape_curl_config_value(raw: &str, field: &str) -> Result<String, GuardrailError> {
    let mut out = String::with_capacity(raw.len() + 32);
    for ch in raw.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {
                return Err(GuardrailError::invalid_argument(field, "control char"));
            }
            c => out.push(c),
        }
    }
    Ok(out)
}

async fn post_loopback_http(
    ip: IpAddr,
    port: u16,
    host: &str,
    path_and_query: &str,
    body: &str,
) -> Result<RelaySubmitOutcome, GuardrailError> {
    let mut stream = tokio::time::timeout(
        Duration::from_secs(5),
        TcpStream::connect(SocketAddr::new(ip, port)),
    )
    .await
    .map_err(|_| GuardrailError::sub_fetch_timeout(host, "relay connect timed out"))?
    .map_err(|e| fetch_err(host, &format!("connect failed: {e}")))?;
    let host_header = if host.contains(':') {
        format!("[{host}]")
    } else {
        host.to_string()
    };
    let req = format!(
        "POST {path_and_query} HTTP/1.1\r\nHost: {host_header}:{port}\r\nUser-Agent: flx-feedback/1\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    tokio::time::timeout(Duration::from_secs(5), stream.write_all(req.as_bytes()))
        .await
        .map_err(|_| GuardrailError::sub_fetch_timeout(host, "relay write timed out"))?
        .map_err(|e| fetch_err(host, &format!("write failed: {e}")))?;

    let hard_cap = MAX_RELAY_RESPONSE_BYTES + MAX_RELAY_HEADER_BYTES;
    let mut raw = Vec::new();
    tokio::time::timeout(
        Duration::from_secs(RELAY_TIMEOUT_SECS),
        stream.take((hard_cap + 1) as u64).read_to_end(&mut raw),
    )
    .await
    .map_err(|_| GuardrailError::sub_fetch_timeout(host, "relay read timed out"))?
    .map_err(|e| fetch_err(host, &format!("read failed: {e}")))?;
    if raw.len() > hard_cap {
        return Err(too_large("response exceeds hard cap"));
    }
    parse_relay_http_response(host, &raw)
}

async fn post_https_curl(
    url: &str,
    host: &str,
    port: u16,
    pinned_ip: IpAddr,
    body: &str,
) -> Result<RelaySubmitOutcome, GuardrailError> {
    let inv = build_curl_relay_invocation(url, host, port, pinned_ip, body)?;
    let mut cmd = Command::new("curl");
    cmd.args(&inv.args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    for var in PROXY_ENV_VARS {
        cmd.env_remove(var);
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| fetch_err(host, &format!("curl: {}", e.kind())))?;
    if let Some(mut stdin) = child.stdin.take() {
        let ok = tokio::time::timeout(Duration::from_secs(3), async {
            stdin.write_all(inv.stdin_config.as_bytes()).await?;
            stdin.shutdown().await
        })
        .await;
        if !matches!(ok, Ok(Ok(()))) {
            let _ = child.kill().await;
            let _ = child.wait().await;
            return Err(fetch_err(host, "curl stdin write failed"));
        }
    }
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| fetch_err(host, "missing curl stdout"))?;
    let hard_cap = MAX_RELAY_RESPONSE_BYTES + MAX_RELAY_HEADER_BYTES;
    let mut buf = Vec::new();
    let res = tokio::time::timeout(
        Duration::from_secs(RELAY_TIMEOUT_SECS + 3),
        stdout.take((hard_cap + 1) as u64).read_to_end(&mut buf),
    )
    .await;
    if !matches!(res, Ok(Ok(_))) || buf.len() > hard_cap {
        let _ = child.kill().await;
        let _ = child.wait().await;
        return Err(if res.is_err() {
            GuardrailError::sub_fetch_timeout(host, "feedback relay timed out")
        } else if buf.len() > hard_cap {
            too_large("response exceeds hard cap")
        } else {
            fetch_err(host, "feedback relay read failed")
        });
    }
    let status = child
        .wait()
        .await
        .map_err(|_| fetch_err(host, "curl wait failed"))?;
    if !status.success() {
        let code = status.code().unwrap_or(-1);
        return Err(match code {
            28 => GuardrailError::sub_fetch_timeout(host, "relay timed out (28)"),
            6 => GuardrailError::sub_dns_failed(host, "relay DNS failed (6)"),
            63 => too_large("exceeded --max-filesize"),
            _ => fetch_err(host, &format!("curl exit {code}")),
        });
    }
    parse_relay_http_response(host, &buf)
}

fn parse_relay_http_response(host: &str, raw: &[u8]) -> Result<RelaySubmitOutcome, GuardrailError> {
    let text = String::from_utf8_lossy(raw);
    let (head, body) = text
        .split_once("\r\n\r\n")
        .or_else(|| text.split_once("\n\n"))
        .ok_or_else(|| fetch_err(host, "malformed HTTP relay response"))?;
    if body.len() > MAX_RELAY_RESPONSE_BYTES {
        return Err(too_large("response body exceeds 16 KiB hard limit"));
    }
    let http_status = head
        .lines()
        .next()
        .unwrap_or("")
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| fetch_err(host, "missing HTTP status"))?;
    if !(200..300).contains(&http_status) {
        return Err(fetch_err(host, &format!("HTTP {http_status}")));
    }
    let parsed: Option<Value> = flx_core::parse_strict_json_str(body.trim()).ok();
    let get_str = |k: &str| {
        parsed
            .as_ref()
            .and_then(|v| v.get(k))
            .and_then(Value::as_str)
            .map(String::from)
    };
    Ok(RelaySubmitOutcome {
        http_status,
        tracking_url: get_str("tracking_url").or_else(|| get_str("url")),
        response_id: get_str("id"),
    })
}
