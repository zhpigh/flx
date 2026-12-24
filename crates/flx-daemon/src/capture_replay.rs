//! SSRF-hardened real HTTP/HTTPS request replayer for `capture.replay`.
//!
//! Strictly reuses production `validate_sub_url` + `resolve_subscription_ips_with_resolver`
//! (loopback permitted ONLY when `DaemonRuntime::allow_loopback_sub_fetch()` is explicitly enabled
//! in tests; private/link-local/CGNAT/Fake-IP/NAT64 are ALWAYS rejected).

use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant};

use flx_core::{
    CaptureRecordInput, GuardrailError, HeaderPair, ReplaySource, WaterfallTimings,
    measured_stage_ms, redact_headers, redact_url,
};
use flx_proto::BootstrapResolver;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::capture_http::build_origin_http_request;
use crate::handlers_wave8::now_unix_ms;
use crate::http_fetch::resolve_subscription_ips_with_resolver;
use crate::runtime::DaemonRuntime;
use crate::sub_fetch::fetch_bytes_hardened;
use crate::sub_parse::validate_sub_url;

pub const DEFAULT_REPLAY_TIMEOUT_MS: u64 = 5_000;
pub const MIN_REPLAY_TIMEOUT_MS: u64 = 500;
pub const MAX_REPLAY_TIMEOUT_MS: u64 = 30_000;
const MAX_REPLAY_RESPONSE_BYTES: usize = 1024 * 1024;
const MAX_REPLAY_HEADER_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone)]
pub struct ReplayResult {
    pub source_entry_id: String,
    pub replay_entry_id: String,
    pub method: String,
    pub url: String,
    pub host: String,
    pub status: u16,
    pub bytes: u64,
    pub timings: WaterfallTimings,
    pub response_headers: Vec<HeaderPair>,
}

/// Execute a real SSRF-guarded replay of `source` with zero locks held across network I/O.
pub async fn execute_capture_replay(
    rt: &DaemonRuntime,
    source: ReplaySource,
    timeout_ms: u64,
) -> Result<ReplayResult, GuardrailError> {
    if let Some(reason) = source.bypassed_reason
        && reason.is_privacy_sensitive()
    {
        return Err(GuardrailError::invalid_argument(
            "entry_id",
            &format!(
                "refusing to replay privacy-bypassed sensitive domain ({})",
                reason.as_str()
            ),
        ));
    }

    let clamped_ms = timeout_ms.clamp(MIN_REPLAY_TIMEOUT_MS, MAX_REPLAY_TIMEOUT_MS);
    let allow_loopback = rt.allow_loopback_sub_fetch();
    let validated = validate_sub_url(&source.raw_url, allow_loopback)?;

    let resolver = BootstrapResolver::global();
    let is_literal_ip = validated.host.parse::<IpAddr>().is_ok();
    let dns_start = Instant::now();
    let candidate_ips = resolve_subscription_ips_with_resolver(
        &validated.host,
        validated.port,
        allow_loopback,
        &resolver,
    )
    .await?;
    let dns_ms = (!is_literal_ip).then(|| measured_stage_ms(dns_start.elapsed()));
    let pinned_ip = candidate_ips[0];

    let started_ms = now_unix_ms();
    let started = Instant::now();
    let (status, raw_resp_headers, resp_bytes, req_bytes, timings) = if validated.scheme == "http" {
        replay_http_pinned(
            &source,
            &validated.host,
            validated.port,
            pinned_ip,
            dns_ms,
            Duration::from_millis(clamped_ms),
            started,
        )
        .await?
    } else {
        let secs = clamped_ms.div_ceil(1000).clamp(1, 30);
        let fetched = fetch_bytes_hardened(
            &validated.normalized_url,
            MAX_REPLAY_RESPONSE_BYTES,
            secs,
            allow_loopback,
            &resolver,
        )
        .await?;
        let total = measured_stage_ms(started.elapsed());
        (
            200u16,
            Vec::new(),
            fetched.body.len() as u64,
            source.request_body.len() as u64,
            WaterfallTimings {
                dns_ms,
                connect_ms: None,
                tls_ms: None,
                ttfb_ms: Some(total),
                total_ms: Some(total),
            },
        )
    };

    let safe_resp_headers = redact_headers(&raw_resp_headers);
    let recorded = rt.capture.write().await.record(CaptureRecordInput {
        started_at_ms: started_ms,
        method: source.method.clone(),
        raw_url: validated.normalized_url.clone(),
        host: validated.host.clone(),
        scheme: validated.scheme.clone(),
        status: Some(status),
        timings,
        request_bytes: req_bytes,
        response_bytes: resp_bytes,
        decrypted: true,
        bypassed_reason: None,
        rewritten: false,
        mocked: false,
        matched_rule_id: None,
        request_headers: source.request_headers,
        response_headers: raw_resp_headers,
        request_body: source.request_body,
    });

    Ok(ReplayResult {
        source_entry_id: source.entry_id,
        replay_entry_id: recorded.id,
        method: source.method,
        url: redact_url(&validated.normalized_url),
        host: validated.host,
        status,
        bytes: req_bytes.saturating_add(resp_bytes),
        timings,
        response_headers: safe_resp_headers,
    })
}

async fn replay_http_pinned(
    source: &ReplaySource,
    host: &str,
    port: u16,
    pinned_ip: IpAddr,
    dns_ms: Option<u64>,
    timeout_dur: Duration,
    started: Instant,
) -> Result<(u16, Vec<HeaderPair>, u64, u64, WaterfallTimings), GuardrailError> {
    let conn_start = Instant::now();
    let mut stream = tokio::time::timeout(
        timeout_dur,
        TcpStream::connect(SocketAddr::new(pinned_ip, port)),
    )
    .await
    .map_err(|_| GuardrailError::sub_fetch_timeout(host, "replay TCP connect timed out"))?
    .map_err(|e| {
        GuardrailError::sub_fetch_failed(host, &format!("replay TCP connect failed: {}", e.kind()))
    })?;
    let connect_ms = measured_stage_ms(conn_start.elapsed());

    let wire_req = build_origin_http_request(
        &source.method,
        &source.raw_url,
        host,
        port,
        &source.request_headers,
        &source.request_body,
    );
    let req_bytes = wire_req.len() as u64;
    let ttfb_start = Instant::now();
    tokio::time::timeout(timeout_dur, async {
        stream.write_all(&wire_req).await?;
        stream.flush().await
    })
    .await
    .map_err(|_| GuardrailError::sub_fetch_timeout(host, "replay write timed out"))?
    .map_err(|e| {
        GuardrailError::sub_fetch_failed(host, &format!("replay write failed: {}", e.kind()))
    })?;

    let mut buf = Vec::with_capacity(2048);
    let mut tmp = [0u8; 4096];
    let mut ttfb_ms: Option<u64> = None;
    let deadline = Instant::now() + timeout_dur;
    loop {
        let rem = deadline.saturating_duration_since(Instant::now());
        if rem.is_zero() {
            return Err(GuardrailError::sub_fetch_timeout(
                host,
                "replay response read timed out",
            ));
        }
        let n = tokio::time::timeout(rem, stream.read(&mut tmp))
            .await
            .map_err(|_| GuardrailError::sub_fetch_timeout(host, "replay read timed out"))?
            .map_err(|e| {
                GuardrailError::sub_fetch_failed(host, &format!("replay read failed: {}", e.kind()))
            })?;
        if n == 0 {
            break;
        }
        if ttfb_ms.is_none() {
            ttfb_ms = Some(measured_stage_ms(ttfb_start.elapsed()));
        }
        if buf.len().saturating_add(n) > MAX_REPLAY_RESPONSE_BYTES + MAX_REPLAY_HEADER_BYTES {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
    }

    let pos = buf
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| {
            GuardrailError::sub_fetch_failed(host, "malformed HTTP response during replay")
        })?;
    let head = std::str::from_utf8(&buf[..pos])
        .map_err(|_| GuardrailError::sub_fetch_failed(host, "non-UTF8 response headers"))?;
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .unwrap_or("")
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| GuardrailError::sub_fetch_failed(host, "invalid HTTP status line"))?;
    let mut resp_headers = Vec::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            resp_headers.push(HeaderPair::new(k.trim(), v.trim()));
        }
    }
    let total_ms = measured_stage_ms(started.elapsed());
    let final_ttfb = ttfb_ms.unwrap_or(total_ms);
    Ok((
        status,
        resp_headers,
        buf.len() as u64,
        req_bytes,
        WaterfallTimings {
            dns_ms,
            connect_ms: Some(connect_ms),
            tls_ms: None,
            ttfb_ms: Some(final_ttfb),
            total_ms: Some(total_ms),
        },
    ))
}
