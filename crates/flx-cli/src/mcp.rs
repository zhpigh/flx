//! Native MCP JSON-RPC 2.0 server shared across stdio (`flx mcp`) and HTTP (`flx mcp serve --http`).
//! Enforces 62-capability ACLs, risk ceilings, per-call timeouts, kernel guardrails, and secret redaction.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use flx_core::cjson as json;
use flx_core::{ControlPlane, Profile};
use flx_daemon::{DaemonClient, DaemonRuntime, RpcRequest, dispatch_rpc_with_runtime};
use flx_i18n::{EnvelopeInput, LocaleCatalog, MessageKey, ResponseCode, ResponseEnvelope, params};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::time::timeout;

use crate::mcp_dispatch::execute_canonical_tool;
use crate::mcp_policy::{McpPolicy, redact_sensitive_json};
use crate::mcp_schema::mcp_tool_definitions;

/// Backend target for `flx mcp`: either a live UDS daemon or an embedded `DaemonRuntime`.
#[derive(Debug)]
pub enum McpBackend {
    Daemon(DaemonClient),
    Embedded(Box<DaemonRuntime>),
}

impl McpBackend {
    pub fn open(
        socket_path: &str,
        token: Option<String>,
        locale_override: Option<String>,
        confirm_ms: u64,
    ) -> Self {
        let socket_ready = Path::new(socket_path).exists()
            || (cfg!(windows) && flx_daemon::is_windows_named_pipe_path(Path::new(socket_path)));
        if socket_ready && let Some(tok) = token {
            Self::Daemon(DaemonClient::new(socket_path, tok, locale_override))
        } else {
            let cp = ControlPlane::new(Profile::default(), Duration::from_millis(confirm_ms));
            Self::Embedded(Box::new(DaemonRuntime::new(cp)))
        }
    }

    pub fn embedded_default(confirm_ms: u64) -> Self {
        let cp = ControlPlane::new(Profile::default(), Duration::from_millis(confirm_ms));
        Self::Embedded(Box::new(DaemonRuntime::new(cp)))
    }

    pub async fn rpc(
        &self,
        method: &str,
        req_params: Value,
        locale: Option<String>,
    ) -> ResponseEnvelope {
        match self {
            Self::Daemon(client) => client.call_with_locale(method, req_params, locale).await,
            Self::Embedded(rt) => {
                let req = RpcRequest {
                    jsonrpc: "2.0".to_string(),
                    id: json!(1),
                    method: method.to_string(),
                    params: req_params,
                    token: None,
                    locale,
                };
                dispatch_rpc_with_runtime(rt, &req).await
            }
        }
    }

    pub async fn shutdown(&self) {
        if let Self::Embedded(rt) = self {
            let _ = rt.cp.shutdown_isolated_proxies().await;
            rt.shutdown_mixed().await;
            rt.transfer.shutdown().await;
        }
    }
}

/// Shared MCP runtime context for both stdio and HTTP transports.
#[derive(Debug)]
pub struct McpServerContext {
    pub backend: McpBackend,
    pub policy: McpPolicy,
    pub locale_override: Option<String>,
}

/// Run the native stdio JSON-RPC 2.0 MCP server (`flx mcp` / `flxctl mcp`).
pub async fn run_mcp_stdio(
    socket_path: &str,
    token: Option<String>,
    locale_override: Option<String>,
    confirm_ms: u64,
    policy: McpPolicy,
) -> std::io::Result<()> {
    let ctx = Arc::new(McpServerContext {
        backend: McpBackend::open(socket_path, token, locale_override.clone(), confirm_ms),
        policy,
        locale_override,
    });

    let stdin = tokio::io::stdin();
    let mut stdout = tokio::io::stdout();
    let mut lines = BufReader::new(stdin).lines();
    let shutdown = crate::wait_for_shutdown_signal();
    tokio::pin!(shutdown);

    loop {
        let line = tokio::select! {
            _ = &mut shutdown => break,
            res = lines.next_line() => match res? {
                Some(line) => line,
                None => break,
            }
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(req) = flx_core::parse_strict_json_bytes::<Value>(trimmed.as_bytes()) else {
            let err = json!({
                "jsonrpc": "2.0",
                "id": Value::Null,
                "error": json!({ "code": -32700i32, "message": "Parse error" })
            });
            write_line(&mut stdout, &err).await?;
            continue;
        };

        if let Some(reply) = handle_mcp_jsonrpc(&ctx, &req).await {
            write_line(&mut stdout, &reply).await?;
        }
    }

    ctx.backend.shutdown().await;
    Ok(())
}

/// Process one parsed JSON-RPC 2.0 MCP request; returns `None` for notifications.
pub async fn handle_mcp_jsonrpc(ctx: &McpServerContext, req: &Value) -> Option<Value> {
    let id = req.get("id").cloned();
    let method = req.get("method").and_then(Value::as_str).unwrap_or("");
    let params_val = req.get("params").cloned().unwrap_or_else(|| json!({}));

    if id.is_none() || method == "notifications/initialized" {
        return None;
    }
    let id = id.unwrap_or(Value::Null);

    let reply = match method {
        "initialize" => json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": json!({
                "protocolVersion": "2024-11-05",
                "capabilities": json!({ "tools": json!({}) }),
                "serverInfo": json!({ "name": "flxctl-mcp", "version": env!("CARGO_PKG_VERSION") })
            })
        }),
        "ping" => json!({ "jsonrpc": "2.0", "id": id, "result": json!({}) }),
        "tools/list" => json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": json!({ "tools": mcp_tool_definitions() })
        }),
        "tools/call" => {
            let tool_name = params_val.get("name").and_then(Value::as_str).unwrap_or("");
            let args = normalize_tool_args(params_val.get("arguments"));
            let mut env = call_tool_enforced(ctx, tool_name, &args).await;
            redact_sensitive_json(&mut env.facts);
            let summary = format_tool_text(&env);
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": json!({
                    "content": json!([json!({ "type": "text", "text": summary })]),
                    "structuredContent": env,
                    "isError": !env.ok
                })
            })
        }
        _ => json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": json!({ "code": -32601i32, "message": format!("Method not found: {method}") })
        }),
    };
    Some(reply)
}

async fn call_tool_enforced(
    ctx: &McpServerContext,
    raw_name: &str,
    args: &Value,
) -> ResponseEnvelope {
    let loc_str = args
        .get("locale")
        .and_then(Value::as_str)
        .or(ctx.locale_override.as_deref())
        .unwrap_or("system");
    let meta = match ctx.policy.authorize(raw_name, args, loc_str) {
        Ok(m) => m,
        Err(env) => return *env,
    };

    let fut = execute_canonical_tool(&ctx.backend, meta.id, args, ctx.locale_override.as_deref());
    if ctx.policy.timeout_sec > 0 {
        match timeout(Duration::from_secs(ctx.policy.timeout_sec), fut).await {
            Ok(env) => env,
            Err(_) => tool_timeout_envelope(meta.id, ctx.policy.timeout_sec, loc_str),
        }
    } else {
        fut.await
    }
}

fn normalize_tool_args(raw: Option<&Value>) -> Value {
    match raw {
        Some(Value::Object(map)) => Value::Object(map.clone()),
        _ => json!({}),
    }
}

fn tool_timeout_envelope(tool: &str, timeout_sec: u64, locale_pref: &str) -> ResponseEnvelope {
    ResponseEnvelope::build(
        &LocaleCatalog::new(),
        locale_pref,
        EnvelopeInput {
            ok: false,
            code: ResponseCode::InternalError,
            step_id: Some("mcp.timeout".to_string()),
            retryable: true,
            facts: json!({ "tool": tool, "timeout": true, "timeout_sec": timeout_sec }),
            message_key: MessageKey::DiagAdviceProbeTimeout,
            params: params(&[("target", tool)]),
            next_action_key: Some(MessageKey::NextVerifyInputs),
            next_action_params: BTreeMap::new(),
            diagnostic: Some(format!("tool {tool} timed out after {timeout_sec}s")),
        },
    )
}

fn format_tool_text(env: &ResponseEnvelope) -> String {
    match &env.next_action {
        Some(next) => format!("{} {}", env.message, next),
        None => env.message.clone(),
    }
}

async fn write_line(stdout: &mut tokio::io::Stdout, val: &Value) -> std::io::Result<()> {
    let mut s = flx_core::to_compact_json_string(val).unwrap_or_default();
    s.push('\n');
    stdout.write_all(s.as_bytes()).await?;
    stdout.flush().await
}
