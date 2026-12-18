use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

use flx_core::cjson as json;
use flx_core::{ControlPlane, Profile, RuleExpr};
use flx_daemon::{DaemonClient, DaemonRuntime, RpcRequest, dispatch_rpc_with_runtime};
use flx_i18n::{EnvelopeInput, LocaleCatalog, MessageKey, ResponseCode, ResponseEnvelope, params};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::time::timeout;

use crate::mcp_schema::mcp_tool_definitions;

/// Backend target for `flxctl mcp`: either a live UDS daemon or an embedded `DaemonRuntime`.
enum McpBackend {
    Daemon(DaemonClient),
    Embedded(Box<DaemonRuntime>),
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
    let socket_ready = Path::new(socket_path).exists()
        || (cfg!(windows) && flx_daemon::is_windows_named_pipe_path(Path::new(socket_path)));
    let backend = if socket_ready && let Some(tok) = token {
        McpBackend::Daemon(DaemonClient::new(socket_path, tok, locale_override.clone()))
    } else {
        let cp = ControlPlane::new(Profile::default(), Duration::from_millis(confirm_ms));
        McpBackend::Embedded(Box::new(DaemonRuntime::new(cp)))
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
                "error": json!({ "code": -32700i32, "message": "Parse error" })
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
                "result": json!({
                    "protocolVersion": "2024-11-05",
                    "capabilities": json!({ "tools": json!({}) }),
                    "serverInfo": json!({ "name": "flxctl-mcp", "version": env!("CARGO_PKG_VERSION") })
                })
            }),
            "ping" => json!({ "jsonrpc": "2.0", "id": id, "result": json!({}) }),
            "tools/list" => {
                json!({ "jsonrpc": "2.0", "id": id, "result": json!({ "tools": mcp_tool_definitions() }) })
            }
            "tools/call" => {
                let tool_name = params_val.get("name").and_then(Value::as_str).unwrap_or("");
                let args = normalize_tool_args(params_val.get("arguments"));
                let env = call_tool(&backend, tool_name, &args, locale_override.as_deref()).await;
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

    if name == "flx_probe_target" {
        return probe_target(args, loc.as_deref().unwrap_or("system")).await;
    }
    match resolve_mcp_tool_rpc(name, args, loc.as_deref().unwrap_or("system")) {
        Ok((method, payload)) => backend.rpc(method, payload, loc).await,
        Err(env) => *env,
    }
}

#[inline(never)]
fn resolve_mcp_tool_rpc(
    name: &str,
    args: &Value,
    loc: &str,
) -> Result<(&'static str, Value), Box<ResponseEnvelope>> {
    let pair = match name {
        "flx_status" => ("status", json!({})),
        "flx_list_nodes" => ("nodes.list", json!({})),
        "flx_diagnose" => ("diagnose", args.clone()),
        "flx_switch_mode" => {
            if let Some(tx_id) = args.get("confirm_tx_id").and_then(Value::as_str) {
                let mut payload = json!({ "tx_id": tx_id, "actor_kind": "ai", "actor_id": "mcp" });
                copy_plane_fields(args, &mut payload);
                ("tx.confirm", payload)
            } else {
                ("mode.set", with_ai_actor(args))
            }
        }
        "flx_select_node" => ("node.select", with_ai_actor(args)),
        "flx_add_temp_rule" => {
            let mt = args
                .get("match_type")
                .and_then(Value::as_str)
                .unwrap_or("domain_suffix");
            let val = args
                .get("value")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let expr = match mt {
                "domain_exact" => RuleExpr::DomainExact(val),
                "domain_suffix" => RuleExpr::DomainSuffix(val),
                "domain_keyword" => RuleExpr::DomainKeyword(val),
                "ip_cidr" => RuleExpr::IpCidr(val),
                _ => return Err(Box::new(invalid_tool_arg("match_type", mt, loc))),
            };
            let mut payload = json!({
                "actor_kind": "ai",
                "actor_id": "mcp",
                "expr": expr,
                "outbound": args.get("outbound").and_then(Value::as_str).unwrap_or("direct"),
                "ttl_secs": args.get("ttl_secs").and_then(Value::as_u64).unwrap_or(60),
                "reason": args.get("reason").and_then(Value::as_str).unwrap_or("mcp temp rule")
            });
            copy_plane_fields(args, &mut payload);
            ("lease.add", payload)
        }
        "flx_create_isolated_proxy" => ("isolated_proxy.create", with_ai_actor(args)),
        "flx_rollback" => ("rollback", with_ai_actor(args)),
        "flx_heal" => ("heal.run", with_ai_actor(args)),
        "flx_mesh_status" => ("mesh.status", json!({})),
        "flx_mesh_peers" => ("mesh.peers", json!({})),
        "flx_mesh_expose" => ("mesh.expose", with_ai_actor(args)),
        "flx_intent_connect" => ("intent.connect", with_ai_actor(args)),
        "flx_liquid_status" => ("liquid.status", json!({})),
        "flx_liquid_route" => {
            // P2-3: Strictly project only whitelisted fields (`target`, `qos_class`); never forward raw args.
            let mut payload = serde_json::Map::new();
            for key in ["target", "qos_class"] {
                if let Some(v) = args.get(key) {
                    payload.insert(key.to_string(), v.clone());
                }
            }
            ("liquid.route", Value::Object(payload))
        }
        "flx_feedback_preview" => ("feedback.preview", with_ai_actor(args)),
        "flx_feedback_submit" => {
            if let Some(denied) = crate::cmd_feedback::guard_mcp_feedback_submit(args, loc) {
                return Err(Box::new(denied));
            }
            ("feedback.submit", with_ai_actor(args))
        }
        "flx_feedback_crash_pending" => ("feedback.crash_pending", with_ai_actor(args)),
        "flx_feedback_crash_dismiss" => ("feedback.crash_dismiss", with_ai_actor(args)),
        "flx_feedback_report_friction" => ("feedback.report_friction", with_ai_actor(args)),
        "flx_l1_observability" => ("l1.observability", json!({})),
        "flx_capture_waterfall" => ("capture.waterfall", args.clone()),
        "flx_capture_rewrite_list" => ("capture.rewrite_list", json!({})),
        "flx_capture_replay" => ("capture.replay", with_ai_actor(args)),
        "flx_capture_export_har" => ("capture.export_har", args.clone()),
        other => return Err(Box::new(invalid_tool_arg("tool", other, loc))),
    };
    Ok(pair)
}

fn copy_plane_fields(src: &Value, dst: &mut Value) {
    for field in ["client_plane", "qos_class", "trust"] {
        if let Some(v) = src.get(field) {
            dst[field] = v.clone();
        }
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
                &LocaleCatalog::new(),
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
        Ok(Err(err)) => probe_err(
            locale_pref,
            json!({ "host": host, "port": port, "reachable": false }),
            MessageKey::DiagTcpProbeFail,
            params(&[("target", &target), ("outbound", "direct")]),
            err.to_string(),
        ),
        Err(_) => probe_err(
            locale_pref,
            json!({ "host": host, "port": port, "reachable": false, "timeout": true }),
            MessageKey::DiagAdviceProbeTimeout,
            params(&[("target", &target)]),
            format!("timeout after {timeout_ms} ms"),
        ),
    }
}

fn probe_err(
    locale_pref: &str,
    facts: Value,
    message_key: MessageKey,
    msg_params: BTreeMap<String, String>,
    diagnostic: String,
) -> ResponseEnvelope {
    ResponseEnvelope::build(
        &LocaleCatalog::new(),
        locale_pref,
        EnvelopeInput {
            ok: false,
            code: ResponseCode::InternalError,
            step_id: Some("probe_target".to_string()),
            retryable: true,
            facts,
            message_key,
            params: msg_params,
            next_action_key: Some(MessageKey::NextUseIsolatedProxy),
            next_action_params: BTreeMap::new(),
            diagnostic: Some(diagnostic),
        },
    )
}

fn invalid_tool_arg(field: &str, detail: &str, locale_pref: &str) -> ResponseEnvelope {
    ResponseEnvelope::build(
        &LocaleCatalog::new(),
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
    let mut s = flx_core::to_compact_json_string(val).unwrap_or_default();
    s.push('\n');
    stdout.write_all(s.as_bytes()).await?;
    stdout.flush().await
}
