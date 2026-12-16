use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

use flx_core::{ControlPlane, Profile, RuleExpr};
use flx_daemon::{DaemonClient, DaemonRuntime, RpcRequest, dispatch_rpc_with_runtime};
use flx_i18n::{EnvelopeInput, LocaleCatalog, MessageKey, ResponseCode, ResponseEnvelope, params};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::time::timeout;

use crate::mcp_schema::mcp_tool_definitions;

/// Backend target for `flxctl mcp`: either a live UDS daemon or an embedded `DaemonRuntime`.
enum McpBackend {
    Daemon(DaemonClient),
    Embedded(DaemonRuntime),
}

impl McpBackend {
    async fn rpc(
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
}

/// Run the native stdio JSON-RPC 2.0 MCP server (`flxctl mcp`).
pub async fn run_mcp_stdio(
    socket_path: &str,
    token: Option<String>,
    locale_override: Option<String>,
    confirm_ms: u64,
) -> std::io::Result<()> {
    let backend = if Path::new(socket_path).exists()
        && let Some(tok) = token
    {
        McpBackend::Daemon(DaemonClient::new(socket_path, tok, locale_override.clone()))
    } else {
        let cp = ControlPlane::new(Profile::default(), Duration::from_millis(confirm_ms));
        McpBackend::Embedded(DaemonRuntime::new(cp))
    };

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
                "error": { "code": -32700, "message": "Parse error" }
            });
            write_line(&mut stdout, &err).await?;
            continue;
        };

        let id = req.get("id").cloned();
        let method = req.get("method").and_then(Value::as_str).unwrap_or("");
        let params_val = req.get("params").cloned().unwrap_or_else(|| json!({}));

        // JSON-RPC notifications have no id and expect no reply
        if id.is_none() || method == "notifications/initialized" {
            continue;
        }
        let id = id.unwrap_or(Value::Null);

        let reply = match method {
            "initialize" => json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "protocolVersion": "2024-11-05",
                    "capabilities": { "tools": {} },
                    "serverInfo": {
                        "name": "flxctl-mcp",
                        "version": env!("CARGO_PKG_VERSION")
                    }
                }
            }),
            "ping" => json!({ "jsonrpc": "2.0", "id": id, "result": {} }),
            "tools/list" => json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": { "tools": mcp_tool_definitions() }
            }),
            "tools/call" => {
                let tool_name = params_val.get("name").and_then(Value::as_str).unwrap_or("");
                let args = normalize_tool_args(params_val.get("arguments"));
                let env = call_tool(&backend, tool_name, &args, locale_override.as_deref()).await;
                let summary = format_tool_text(&env);
                json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "content": [{ "type": "text", "text": summary }],
                        "structuredContent": env,
                        "isError": !env.ok
                    }
                })
            }
            _ => json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32601, "message": format!("Method not found: {method}") }
            }),
        };

        write_line(&mut stdout, &reply).await?;
    }

    if let McpBackend::Embedded(rt) = backend {
        let _ = rt.cp.shutdown_isolated_proxies().await;
        rt.shutdown_mixed().await;
        rt.transfer.shutdown().await;
    }
    Ok(())
}

async fn call_tool(
    backend: &McpBackend,
    name: &str,
    args: &Value,
    default_locale: Option<&str>,
) -> ResponseEnvelope {
    let loc = args
        .get("locale")
        .and_then(Value::as_str)
        .or(default_locale)
        .map(String::from);

    match name {
        "flx_status" => backend.rpc("status", json!({}), loc).await,
        "flx_list_nodes" => backend.rpc("nodes.list", json!({}), loc).await,
        "flx_probe_target" => probe_target(args, loc.as_deref().unwrap_or("system")).await,
        "flx_diagnose" => backend.rpc("diagnose", args.clone(), loc).await,
        "flx_switch_mode" => {
            if let Some(tx_id) = args.get("confirm_tx_id").and_then(Value::as_str) {
                let mut payload = json!({
                    "tx_id": tx_id,
                    "actor_kind": "ai",
                    "actor_id": "mcp"
                });
                for field in ["client_plane", "qos_class", "trust"] {
                    if let Some(v) = args.get(field) {
                        payload[field] = v.clone();
                    }
                }
                backend.rpc("tx.confirm", payload, loc).await
            } else {
                backend.rpc("mode.set", with_ai_actor(args), loc).await
            }
        }
        "flx_select_node" => backend.rpc("node.select", with_ai_actor(args), loc).await,
        "flx_add_temp_rule" => {
            let match_type = args
                .get("match_type")
                .and_then(Value::as_str)
                .unwrap_or("domain_suffix");
            let val = args.get("value").and_then(Value::as_str).unwrap_or("");
            let expr = match match_type {
                "domain_exact" => RuleExpr::DomainExact(val.to_string()),
                "domain_suffix" => RuleExpr::DomainSuffix(val.to_string()),
                "domain_keyword" => RuleExpr::DomainKeyword(val.to_string()),
                "ip_cidr" => RuleExpr::IpCidr(val.to_string()),
                _ => {
                    return invalid_tool_arg(
                        "match_type",
                        match_type,
                        loc.as_deref().unwrap_or("system"),
                    );
                }
            };
            let mut payload = json!({
                "actor_kind": "ai",
                "actor_id": "mcp",
                "expr": expr,
                "outbound": args.get("outbound").and_then(Value::as_str).unwrap_or("direct"),
                "ttl_secs": args.get("ttl_secs").and_then(Value::as_u64).unwrap_or(60),
                "reason": args.get("reason").and_then(Value::as_str).unwrap_or("mcp temp rule")
            });
            for field in ["client_plane", "qos_class", "trust"] {
                if let Some(v) = args.get(field) {
                    payload[field] = v.clone();
                }
            }
            backend.rpc("lease.add", payload, loc).await
        }
        "flx_create_isolated_proxy" => {
            backend
                .rpc("isolated_proxy.create", with_ai_actor(args), loc)
                .await
        }
        "flx_rollback" => backend.rpc("rollback", with_ai_actor(args), loc).await,
        "flx_heal" => backend.rpc("heal.run", with_ai_actor(args), loc).await,
        "flx_mesh_status" => backend.rpc("mesh.status", json!({}), loc).await,
        "flx_mesh_peers" => backend.rpc("mesh.peers", json!({}), loc).await,
        "flx_mesh_expose" => backend.rpc("mesh.expose", with_ai_actor(args), loc).await,
        "flx_intent_connect" => {
            backend
                .rpc("intent.connect", with_ai_actor(args), loc)
                .await
        }
        "flx_liquid_status" => backend.rpc("liquid.status", json!({}), loc).await,
        "flx_liquid_route" => {
            // P2-3: Strictly project only whitelisted fields (`target`, `qos_class`); never forward raw args.
            let mut payload = serde_json::Map::new();
            if let Some(target) = args.get("target") {
                payload.insert("target".to_string(), target.clone());
            }
            if let Some(qos) = args.get("qos_class") {
                payload.insert("qos_class".to_string(), qos.clone());
            }
            backend
                .rpc("liquid.route", Value::Object(payload), loc)
                .await
        }
        "flx_feedback_preview" => {
            backend
                .rpc("feedback.preview", with_ai_actor(args), loc)
                .await
        }
        "flx_feedback_submit" => {
            backend
                .rpc("feedback.submit", with_ai_actor(args), loc)
                .await
        }
        "flx_feedback_crash_pending" => backend.rpc("feedback.crash_pending", json!({}), loc).await,
        "flx_feedback_crash_dismiss" => backend.rpc("feedback.crash_dismiss", json!({}), loc).await,
        "flx_feedback_report_friction" => {
            backend
                .rpc("feedback.report_friction", with_ai_actor(args), loc)
                .await
        }
        other => invalid_tool_arg("tool", other, loc.as_deref().unwrap_or("system")),
    }
}

fn normalize_tool_args(raw: Option<&Value>) -> Value {
    match raw {
        Some(Value::Object(map)) => Value::Object(map.clone()),
        _ => json!({}),
    }
}

fn with_ai_actor(args: &Value) -> Value {
    let mut map = match args {
        Value::Object(m) => m.clone(),
        _ => serde_json::Map::new(),
    };
    map.insert("actor_kind".to_string(), json!("ai"));
    map.insert("actor_id".to_string(), json!("mcp"));
    Value::Object(map)
}

async fn probe_target(args: &Value, locale_pref: &str) -> ResponseEnvelope {
    let catalog = LocaleCatalog::new();
    let Some(host) = args.get("host").and_then(Value::as_str) else {
        return invalid_tool_arg("host", "missing", locale_pref);
    };
    let Some(port) = args
        .get("port")
        .and_then(Value::as_u64)
        .and_then(|p| u16::try_from(p).ok())
    else {
        return invalid_tool_arg("port", "missing or out of range", locale_pref);
    };
    let timeout_ms = args
        .get("timeout_ms")
        .and_then(Value::as_u64)
        .unwrap_or(2000);
    let target = format!("{host}:{port}");
    let started = Instant::now();

    match timeout(
        Duration::from_millis(timeout_ms),
        TcpStream::connect((host, port)),
    )
    .await
    {
        Ok(Ok(_stream)) => {
            let latency_ms = started.elapsed().as_millis() as u64;
            ResponseEnvelope::build(
                &catalog,
                locale_pref,
                EnvelopeInput {
                    ok: true,
                    code: ResponseCode::Ok,
                    step_id: Some("probe_target".to_string()),
                    retryable: false,
                    facts: json!({ "host": host, "port": port, "reachable": true, "latency_ms": latency_ms }),
                    message_key: MessageKey::DiagTcpProbeOk,
                    params: params(&[("target", &target), ("latency_ms", &latency_ms.to_string())]),
                    next_action_key: None,
                    next_action_params: BTreeMap::new(),
                    diagnostic: None,
                },
            )
        }
        Ok(Err(err)) => ResponseEnvelope::build(
            &catalog,
            locale_pref,
            EnvelopeInput {
                ok: false,
                code: ResponseCode::InternalError,
                step_id: Some("probe_target".to_string()),
                retryable: true,
                facts: json!({ "host": host, "port": port, "reachable": false }),
                message_key: MessageKey::DiagTcpProbeFail,
                params: params(&[("target", &target), ("outbound", "direct")]),
                next_action_key: Some(MessageKey::NextUseIsolatedProxy),
                next_action_params: BTreeMap::new(),
                diagnostic: Some(err.to_string()),
            },
        ),
        Err(_) => ResponseEnvelope::build(
            &catalog,
            locale_pref,
            EnvelopeInput {
                ok: false,
                code: ResponseCode::InternalError,
                step_id: Some("probe_target".to_string()),
                retryable: true,
                facts: json!({ "host": host, "port": port, "reachable": false, "timeout": true }),
                message_key: MessageKey::DiagAdviceProbeTimeout,
                params: params(&[("target", &target)]),
                next_action_key: Some(MessageKey::NextUseIsolatedProxy),
                next_action_params: BTreeMap::new(),
                diagnostic: Some(format!("timeout after {timeout_ms} ms")),
            },
        ),
    }
}

fn invalid_tool_arg(field: &str, detail: &str, locale_pref: &str) -> ResponseEnvelope {
    let catalog = LocaleCatalog::new();
    ResponseEnvelope::build(
        &catalog,
        locale_pref,
        EnvelopeInput {
            ok: false,
            code: ResponseCode::InvalidArgument,
            step_id: Some("mcp.tool".to_string()),
            retryable: false,
            facts: json!({ "field": field }),
            message_key: MessageKey::ErrInvalidArgument,
            params: params(&[("field", field)]),
            next_action_key: Some(MessageKey::NextVerifyInputs),
            next_action_params: BTreeMap::new(),
            diagnostic: Some(detail.to_string()),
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
    let mut s = serde_json::to_string(val).unwrap_or_default();
    s.push('\n');
    stdout.write_all(s.as_bytes()).await?;
    stdout.flush().await
}
