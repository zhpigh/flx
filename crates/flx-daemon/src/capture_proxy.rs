//! Real async loopback HTTP/1.1 & HTTPS-CONNECT capture proxy with fail-closed sensitive bypass
//! and zero-mock rewrite/mock execution.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Instant;

use flx_core::{
    BypassReason, CaptureEngine, CaptureRecordInput, HeaderPair, MAX_REPLAY_BODY_BYTES,
    WaterfallTimings, apply_header_mutations, measured_stage_ms,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt, copy_bidirectional};
use tokio::net::{TcpListener, TcpStream, lookup_host};
use tokio::sync::{RwLock, watch};
use tokio::task::JoinHandle;

use crate::capture_http::{
    PROXY_IO_TIMEOUT, build_http_response_bytes, build_origin_http_request,
    parse_proxy_http_target, read_http_head, read_upstream_http_response, split_connect_authority,
    write_mock_response,
};
use crate::handlers_wave8::now_unix_ms;

/// Running local loopback HTTP/HTTPS capture proxy handle.
#[derive(Debug)]
pub struct CaptureProxyHandle {
    pub listen_addr: SocketAddr,
    upstream_overrides: Arc<RwLock<HashMap<String, SocketAddr>>>,
    shutdown_tx: Option<watch::Sender<bool>>,
    join: JoinHandle<()>,
}

impl CaptureProxyHandle {
    /// Start the capture proxy bound strictly to a loopback `bind_addr` (e.g. `127.0.0.1:0`).
    pub async fn start(
        bind_addr: SocketAddr,
        capture: Arc<RwLock<CaptureEngine>>,
    ) -> std::io::Result<Self> {
        if !bind_addr.ip().is_loopback() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                format!("capture proxy refuses non-loopback bind address {bind_addr}"),
            ));
        }
        let listener = TcpListener::bind(bind_addr).await?;
        let listen_addr = listener.local_addr()?;
        let upstream_overrides: Arc<RwLock<HashMap<String, SocketAddr>>> =
            Arc::new(RwLock::new(HashMap::new()));
        let overrides_bg = Arc::clone(&upstream_overrides);
        let (shutdown_tx, mut shutdown_rx) = watch::channel(false);

        let join = flx_core::spawn_boxed(async move {
            loop {
                tokio::select! {
                    biased;
                    _ = shutdown_rx.changed() => {
                        if *shutdown_rx.borrow() {
                            break;
                        }
                    }
                    accepted = listener.accept() => {
                        let Ok((stream, _peer)) = accepted else { continue; };
                        let cap = Arc::clone(&capture);
                        let ov = Arc::clone(&overrides_bg);
                        flx_core::spawn_boxed(async move {
                            let _ = handle_client(stream, cap, ov).await;
                        });
                    }
                }
            }
        });

        Ok(Self {
            listen_addr,
            upstream_overrides,
            shutdown_tx: Some(shutdown_tx),
            join,
        })
    }

    /// Register a test-only TCP dial override for `host` -> local loopback `SocketAddr`.
    /// Never bypasses privacy checks, rewrite fail-closed rules, or SSRF guards.
    pub async fn set_upstream_override(&self, host: impl Into<String>, addr: SocketAddr) {
        let key = host
            .into()
            .trim()
            .trim_end_matches('.')
            .to_ascii_lowercase();
        self.upstream_overrides.write().await.insert(key, addr);
    }

    pub async fn shutdown(mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(true);
        }
        let _ = self.join.await;
    }
}

async fn handle_client(
    mut client: TcpStream,
    capture: Arc<RwLock<CaptureEngine>>,
    overrides: Arc<RwLock<HashMap<String, SocketAddr>>>,
) -> std::io::Result<()> {
    let started_ms = now_unix_ms();
    let started = Instant::now();
    let Some((raw_head, leftover)) = read_http_head(&mut client).await? else {
        return Ok(());
    };
    let head_str = std::str::from_utf8(&raw_head)
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidData, "non-UTF8 request"))?;
    let mut lines = head_str.split("\r\n");
    let mut parts = lines.next().unwrap_or("").split_whitespace();
    let method = parts.next().unwrap_or("").to_ascii_uppercase();
    let target = parts.next().unwrap_or("");
    if method.is_empty() || target.is_empty() {
        return Ok(());
    }

    let mut headers = Vec::new();
    let mut content_len: usize = 0;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let name = k.trim().to_string();
            let value = v.trim().to_string();
            if name.eq_ignore_ascii_case("content-length") {
                content_len = value.parse::<usize>().unwrap_or(0);
            }
            headers.push(HeaderPair::new(name, value));
        }
    }
    if method == "CONNECT" {
        return handle_connect_tunnel(client, target, started_ms, started, capture, overrides)
            .await;
    }

    let mut req_body = leftover;
    let body_cap = content_len.min(MAX_REPLAY_BODY_BYTES);
    while req_body.len() < body_cap {
        let mut chunk = [0u8; 4096];
        let want = (body_cap - req_body.len()).min(chunk.len());
        let n = tokio::time::timeout(PROXY_IO_TIMEOUT, client.read(&mut chunk[..want]))
            .await
            .map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "body timeout"))??;
        if n == 0 {
            break;
        }
        req_body.extend_from_slice(&chunk[..n]);
    }
    let req_bytes = (raw_head.len() + 4 + req_body.len()) as u64;
    let (full_url, host, port) = parse_proxy_http_target(target, &headers)?;
    let (capture_enabled, outcome) = {
        let eng = capture.read().await;
        (
            eng.capture_enabled(),
            eng.evaluate_request(&host, &method, &full_url, &headers),
        )
    };

    if outcome.bypassed_reason.is_none()
        && let Some(mock) = outcome.mock_response
    {
        let resp_bytes = write_mock_response(&mut client, &mock).await?;
        let elapsed = measured_stage_ms(started.elapsed());
        if capture_enabled {
            capture.write().await.record(CaptureRecordInput {
                started_at_ms: started_ms,
                method,
                raw_url: outcome.url,
                host,
                scheme: "http".to_string(),
                status: Some(mock.status),
                timings: WaterfallTimings {
                    ttfb_ms: Some(elapsed),
                    total_ms: Some(elapsed),
                    ..Default::default()
                },
                request_bytes: req_bytes,
                response_bytes: resp_bytes,
                decrypted: true,
                bypassed_reason: None,
                rewritten: true,
                mocked: true,
                matched_rule_id: outcome.matched_rule_id,
                request_headers: outcome.request_headers,
                response_headers: mock.headers,
                request_body: req_body,
            });
        }
        return Ok(());
    }

    let (dial_addr, dns_ms) = resolve_upstream_addr(&host, port, &overrides).await?;
    let conn_start = Instant::now();
    let mut upstream = tokio::time::timeout(PROXY_IO_TIMEOUT, TcpStream::connect(dial_addr))
        .await
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "upstream connect"))??;
    let connect_ms = measured_stage_ms(conn_start.elapsed());

    let (out_url, out_headers) = if outcome.bypassed_reason.is_some() {
        (full_url, headers)
    } else {
        (outcome.url, outcome.request_headers)
    };
    let ttfb_start = Instant::now();
    let wire_req =
        build_origin_http_request(&method, &out_url, &host, port, &out_headers, &req_body);
    upstream.write_all(&wire_req).await?;
    upstream.flush().await?;

    let (status, mut resp_headers, resp_body, ttfb_ms) =
        read_upstream_http_response(&mut upstream, ttfb_start).await?;
    if outcome.bypassed_reason.is_none()
        && (!outcome.set_response_headers.is_empty() || !outcome.remove_response_headers.is_empty())
    {
        apply_header_mutations(
            &mut resp_headers,
            &outcome.set_response_headers,
            &outcome.remove_response_headers,
        );
    }

    let wire_resp = build_http_response_bytes(status, &resp_headers, &resp_body);
    client.write_all(&wire_resp).await?;
    client.flush().await?;
    let total_ms = measured_stage_ms(started.elapsed());

    if capture_enabled {
        let bypassed = outcome.bypassed_reason;
        capture.write().await.record(CaptureRecordInput {
            started_at_ms: started_ms,
            method,
            raw_url: out_url,
            host,
            scheme: "http".to_string(),
            status: Some(status),
            timings: WaterfallTimings {
                dns_ms,
                connect_ms: Some(connect_ms),
                tls_ms: None,
                ttfb_ms: Some(ttfb_ms),
                total_ms: Some(total_ms),
            },
            request_bytes: req_bytes,
            response_bytes: wire_resp.len() as u64,
            decrypted: bypassed.is_none(),
            bypassed_reason: bypassed,
            rewritten: outcome.applied && bypassed.is_none(),
            mocked: false,
            matched_rule_id: outcome.matched_rule_id,
            request_headers: out_headers,
            response_headers: resp_headers,
            request_body: req_body,
        });
    }
    Ok(())
}

async fn handle_connect_tunnel(
    mut client: TcpStream,
    target: &str,
    started_ms: u64,
    started: Instant,
    capture: Arc<RwLock<CaptureEngine>>,
    overrides: Arc<RwLock<HashMap<String, SocketAddr>>>,
) -> std::io::Result<()> {
    let (host, port) = split_connect_authority(target)?;
    let (capture_enabled, bypass_reason) = {
        let eng = capture.read().await;
        let reason = eng
            .check_bypass(&host, true)
            .or(Some(BypassReason::DecryptionDisabled));
        (eng.capture_enabled(), reason)
    };
    let (dial_addr, dns_ms) = resolve_upstream_addr(&host, port, &overrides).await?;
    let conn_start = Instant::now();
    let mut upstream = tokio::time::timeout(PROXY_IO_TIMEOUT, TcpStream::connect(dial_addr))
        .await
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "connect tunnel"))??;
    let connect_ms = measured_stage_ms(conn_start.elapsed());

    client
        .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
        .await?;
    client.flush().await?;
    let (up_bytes, down_bytes) = copy_bidirectional(&mut client, &mut upstream)
        .await
        .unwrap_or((0, 0));
    let total_ms = measured_stage_ms(started.elapsed());

    if capture_enabled {
        capture.write().await.record(CaptureRecordInput {
            started_at_ms: started_ms,
            method: "CONNECT".to_string(),
            raw_url: format!("https://{host}:{port}"),
            host,
            scheme: "https".to_string(),
            status: Some(200),
            timings: WaterfallTimings {
                dns_ms,
                connect_ms: Some(connect_ms),
                tls_ms: None,
                ttfb_ms: None,
                total_ms: Some(total_ms),
            },
            request_bytes: up_bytes,
            response_bytes: down_bytes,
            decrypted: false,
            bypassed_reason: bypass_reason,
            rewritten: false,
            mocked: false,
            matched_rule_id: None,
            request_headers: Vec::new(),
            response_headers: Vec::new(),
            request_body: Vec::new(),
        });
    }
    Ok(())
}

async fn resolve_upstream_addr(
    host: &str,
    port: u16,
    overrides: &Arc<RwLock<HashMap<String, SocketAddr>>>,
) -> std::io::Result<(SocketAddr, Option<u64>)> {
    let key = host.trim().trim_end_matches('.').to_ascii_lowercase();
    if let Some(&addr) = overrides.read().await.get(&key) {
        return Ok((addr, None));
    }
    if let Ok(ip) = key.parse::<std::net::IpAddr>() {
        return Ok((SocketAddr::new(ip, port), None));
    }
    let dns_start = Instant::now();
    let mut addrs = tokio::time::timeout(PROXY_IO_TIMEOUT, lookup_host((host, port)))
        .await
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "dns timeout"))??;
    let addr = addrs
        .next()
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "no resolved address"))?;
    Ok((addr, Some(measured_stage_ms(dns_start.elapsed()))))
}
