//! Local + Virtual-LAN Whitelisted HTTP/1.1 MCP server (`flx mcp serve --http`).
//!
//! Endpoints:
//! - `GET  /health` -> JSON server posture, tool count (62), and whitelisted LAN circles
//! - `POST /mcp`    -> JSON-RPC 2.0 MCP over HTTP sharing the exact same 62-tool ACL/policy engine

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use flx_core::cjson as json;
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::watch;

use crate::mcp::{McpServerContext, handle_mcp_jsonrpc};
pub use crate::mcp_http_acl::{
    HttpMcpConfig, IpCidr, LanCircleWhitelist, normalize_ip, parse_lan_circle_whitelist,
};
use crate::mcp_policy::TOOL_CATALOG_META;

/// Hard cap (1 MiB) on incoming HTTP MCP request bodies to prevent memory exhaustion.
pub const MAX_HTTP_MCP_BODY_BYTES: usize = 1024 * 1024;
const MAX_HTTP_HEADER_BYTES: usize = 16 * 1024;

/// Running HTTP MCP server handle with bound local address and graceful shutdown.
#[derive(Debug)]
pub struct HttpMcpHandle {
    local_addr: SocketAddr,
    shutdown_tx: watch::Sender<bool>,
    task: tokio::task::JoinHandle<()>,
}

impl HttpMcpHandle {
    pub const fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    pub async fn shutdown(self) {
        let _ = self.shutdown_tx.send(true);
        let _ = self.task.await;
    }
}

/// Start the HTTP MCP server on `config.bind_addr`.
pub async fn start_mcp_http_server(
    config: HttpMcpConfig,
    ctx: Arc<McpServerContext>,
) -> std::io::Result<HttpMcpHandle> {
    let listener = TcpListener::bind(config.bind_addr).await?;
    let local_addr = listener.local_addr()?;
    let config = Arc::new(config);
    let (shutdown_tx, mut shutdown_rx) = watch::channel(false);

    let task = flx_core::spawn_boxed(async move {
        loop {
            tokio::select! {
                _ = shutdown_rx.changed() => {
                    if *shutdown_rx.borrow() {
                        break;
                    }
                }
                accept_res = listener.accept() => {
                    let Ok((stream, peer_addr)) = accept_res else {
                        break;
                    };
                    let cfg = Arc::clone(&config);
                    let ctx_clone = Arc::clone(&ctx);
                    flx_core::spawn_boxed(async move {
                        let _ = handle_http_connection(stream, peer_addr.ip(), &cfg, &ctx_clone).await;
                    });
                }
            }
        }
        ctx.backend.shutdown().await;
    });

    Ok(HttpMcpHandle {
        local_addr,
        shutdown_tx,
        task,
    })
}

/// Serve a single HTTP/1.1 MCP connection with explicit verified `peer_ip`.
pub async fn handle_http_connection<S>(
    mut stream: S,
    peer_ip: IpAddr,
    config: &HttpMcpConfig,
    ctx: &McpServerContext,
) -> std::io::Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let Some(req) = read_http_request(&mut stream).await? else {
        return Ok(());
    };

    if !config.is_peer_allowed(peer_ip) {
        let body = json!({
            "jsonrpc": "2.0",
            "id": Value::Null,
            "error": json!({
                "code": -32003i32,
                "message": "Forbidden: source IP is not in loopback or whitelisted virtual LAN circles"
            })
        });
        return write_http_json(&mut stream, 403, "Forbidden", &body).await;
    }

    let path = req.path.split('?').next().unwrap_or(&req.path);
    match (req.method.as_str(), path) {
        ("GET", "/health") => {
            let body = json!({
                "ok": true,
                "transport": "http",
                "tools": TOOL_CATALOG_META.len(),
                "allow_loopback": config.allow_loopback,
                "allowed_lan_circles": config.circle_ids(),
                "global_perm": ctx.policy.global_perm.as_str(),
                "timeout_sec": ctx.policy.timeout_sec
            });
            write_http_json(&mut stream, 200, "OK", &body).await
        }
        ("POST", "/mcp") => {
            if req.body_too_large {
                let body = json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": json!({ "code": -32600i32, "message": "Request body exceeds 1 MiB limit" })
                });
                return write_http_json(&mut stream, 413, "Payload Too Large", &body).await;
            }
            let Ok(rpc_req) = flx_core::parse_strict_json_bytes::<Value>(&req.body) else {
                let body = json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": json!({ "code": -32700i32, "message": "Parse error: malformed JSON" })
                });
                return write_http_json(&mut stream, 400, "Bad Request", &body).await;
            };
            match handle_mcp_jsonrpc(ctx, &rpc_req).await {
                Some(reply) => write_http_json(&mut stream, 200, "OK", &reply).await,
                None => write_http_empty(&mut stream, 204, "No Content").await,
            }
        }
        (_, "/mcp") | (_, "/health") => {
            let body = json!({ "ok": false, "error": "Method Not Allowed" });
            write_http_json(&mut stream, 405, "Method Not Allowed", &body).await
        }
        _ => {
            let body = json!({ "ok": false, "error": "Not Found" });
            write_http_json(&mut stream, 404, "Not Found", &body).await
        }
    }
}

struct ParsedHttpRequest {
    method: String,
    path: String,
    body: Vec<u8>,
    body_too_large: bool,
}

async fn read_http_request<S: AsyncRead + Unpin>(
    stream: &mut S,
) -> std::io::Result<Option<ParsedHttpRequest>> {
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 2048];
    let header_end = loop {
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos;
        }
        if buf.len() >= MAX_HTTP_HEADER_BYTES {
            return Ok(None);
        }
        let n = stream.read(&mut chunk).await?;
        if n == 0 {
            return Ok(None);
        }
        buf.extend_from_slice(&chunk[..n]);
    };

    let header_str = String::from_utf8_lossy(&buf[..header_end]);
    let mut lines = header_str.split("\r\n");
    let request_line = lines.next().unwrap_or("");
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let path = parts.next().unwrap_or("").to_string();

    let mut content_length: usize = 0;
    for line in lines {
        if let Some((k, v)) = line.split_once(':')
            && k.trim().eq_ignore_ascii_case("content-length")
            && let Ok(n) = v.trim().parse::<usize>()
        {
            content_length = n;
        }
    }

    if content_length > MAX_HTTP_MCP_BODY_BYTES {
        return Ok(Some(ParsedHttpRequest {
            method,
            path,
            body: Vec::new(),
            body_too_large: true,
        }));
    }

    let mut body = buf[header_end + 4..].to_vec();
    while body.len() < content_length {
        let to_read = (content_length - body.len()).min(chunk.len());
        let n = stream.read(&mut chunk[..to_read]).await?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..n]);
    }
    body.truncate(content_length);

    Ok(Some(ParsedHttpRequest {
        method,
        path,
        body,
        body_too_large: false,
    }))
}

async fn write_http_json<S: AsyncWrite + Unpin>(
    stream: &mut S,
    status: u16,
    reason: &str,
    val: &Value,
) -> std::io::Result<()> {
    let payload = flx_core::to_compact_json_string(val).unwrap_or_else(|_| "{}".to_string());
    let header = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        payload.len()
    );
    stream.write_all(header.as_bytes()).await?;
    stream.write_all(payload.as_bytes()).await?;
    stream.flush().await
}

async fn write_http_empty<S: AsyncWrite + Unpin>(
    stream: &mut S,
    status: u16,
    reason: &str,
) -> std::io::Result<()> {
    let header =
        format!("HTTP/1.1 {status} {reason}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    stream.write_all(header.as_bytes()).await?;
    stream.flush().await
}
