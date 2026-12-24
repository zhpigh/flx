//! Canonical MCP tool execution and RPC routing for all 62 V1 capabilities.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use flx_core::RuleExpr;
use flx_core::cjson as json;
use flx_i18n::{EnvelopeInput, LocaleCatalog, MessageKey, ResponseCode, ResponseEnvelope, params};
use serde_json::Value;
use tokio::net::TcpStream;
use tokio::time::timeout;

use crate::mcp::McpBackend;
use crate::mcp_policy::{TOOL_CATALOG_META, canonical_tool_id};
use crate::mcp_schema::MCP_SIMPLE_ROUTES;

pub(crate) async fn execute_canonical_tool(
    backend: &McpBackend,
    canonical_name: &str,
    args: &Value,
    default_locale: Option<&str>,
) -> ResponseEnvelope {
    let loc = args
        .get("locale")
        .and_then(Value::as_str)
        .or(default_locale)
        .map(String::from);
    let loc_str = loc.as_deref().unwrap_or("system");

    match canonical_name {
        "flx_diagnose_tcp" => return probe_target(args, loc_str).await,
        "flx_help" => return build_help_envelope(args, loc_str),
        "flx_script_run" => return handle_script_run(args, loc_str),
        _ => {}
    }

    match resolve_mcp_tool_rpc(canonical_name, args, loc_str) {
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
    let canonical = canonical_tool_id(name);
    if let Some(&(_, method, mode)) = MCP_SIMPLE_ROUTES.iter().find(|r| r.0 == canonical) {
        let payload = match mode {
            0 => json!({}),
            1 => args.clone(),
            _ => with_ai_actor(args),
        };
        return Ok((method, payload));
    }
    let pair = match canonical {
        "flx_nodes_select" => {
            let mut payload = with_ai_actor(args);
            if payload.get("outbound").is_none()
                && let Some(nid) = args.get("node_id").and_then(Value::as_str)
            {
                payload["outbound"] = json!(nid);
            }
            ("node.select", payload)
        }
        "flx_mode_set" => {
            if let Some(tx_id) = args.get("confirm_tx_id").and_then(Value::as_str) {
                let mut payload = json!({ "tx_id": tx_id, "actor_kind": "ai", "actor_id": "mcp" });
                copy_plane_fields(args, &mut payload);
                ("tx.confirm", payload)
            } else {
                ("mode.set", with_ai_actor(args))
            }
        }
        "flx_rules_delete" => {
            let mut payload = with_ai_actor(args);
            payload["action"] = json!("delete");
            ("rules.set", payload)
        }
        "flx_rules_temp_add" => {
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
        "flx_liquid_route" => {
            let mut payload = serde_json::Map::new();
            for key in ["target", "qos_class"] {
                if let Some(v) = args.get(key) {
                    payload.insert(key.to_string(), v.clone());
                }
            }
            ("liquid.route", Value::Object(payload))
        }
        "flx_feedback_submit" => {
            if let Some(denied) = crate::cmd_feedback::guard_mcp_feedback_submit(args, loc) {
                return Err(Box::new(denied));
            }
            ("feedback.submit", with_ai_actor(args))
        }
        other => return Err(Box::new(invalid_tool_arg("tool", other, loc))),
    };
    Ok(pair)
}

fn build_help_envelope(args: &Value, locale_pref: &str) -> ResponseEnvelope {
    let topic = args.get("topic").and_then(Value::as_str).unwrap_or("all");
    let tools: Vec<&str> = TOOL_CATALOG_META.iter().map(|m| m.id).collect();
    crate::offline::cli_build_env(
        &LocaleCatalog::new(),
        locale_pref,
        ResponseCode::Ok,
        ("mcp.help", MessageKey::StatusOffline),
        json!({
            "topic": topic,
            "binary": "flx",
            "tool_count": tools.len(),
            "tools": tools,
            "cli_groups": ["status", "sub", "nodes", "mode", "rules", "ruleset", "mesh", "circle", "backup", "open-access", "permissions", "config", "mcp"]
        }),
        &[("mode", "rule")],
        None,
    )
}

fn handle_script_run(args: &Value, locale_pref: &str) -> ResponseEnvelope {
    let Some(code) = args
        .get("code")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
    else {
        return invalid_tool_arg("code", "missing non-empty script code", locale_pref);
    };
    let lang = args.get("lang").and_then(Value::as_str).unwrap_or("js");
    let dry_run = args.get("dry_run").and_then(Value::as_bool).unwrap_or(true);
    if !dry_run {
        return ResponseEnvelope::build(
            &LocaleCatalog::new(),
            locale_pref,
            EnvelopeInput {
                ok: false,
                code: ResponseCode::ApprovalRequired,
                step_id: Some("script.run".to_string()),
                retryable: true,
                facts: json!({
                    "lang": lang,
                    "dry_run": false,
                    "bytes": code.len(),
                    "requires_human_approval": true
                }),
                message_key: MessageKey::ErrUnauthorized,
                params: params(&[("field", "flx_script_run")]),
                next_action_key: Some(MessageKey::NextVerifyInputs),
                next_action_params: BTreeMap::new(),
                diagnostic: Some("live script execution requires human confirmation".to_string()),
            },
        );
    }
    crate::offline::cli_build_env(
        &LocaleCatalog::new(),
        locale_pref,
        ResponseCode::Ok,
        ("script.run", MessageKey::StatusOffline),
        json!({
            "lang": lang,
            "dry_run": true,
            "validated": true,
            "bytes": code.len()
        }),
        &[("mode", "rule")],
        None,
    )
}

fn copy_plane_fields(src: &Value, dst: &mut Value) {
    for field in ["client_plane", "qos_class", "trust"] {
        if let Some(v) = src.get(field) {
            dst[field] = v.clone();
        }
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
    let (host, port) = if let Some(target_raw) = args.get("target").and_then(Value::as_str) {
        let Some((h, p_str)) = target_raw.rsplit_once(':') else {
            return invalid_tool_arg("target", "expected host:port", locale_pref);
        };
        let Ok(p) = p_str.parse::<u16>() else {
            return invalid_tool_arg("target", "invalid port", locale_pref);
        };
        (h.trim_matches(['[', ']']).to_string(), p)
    } else {
        let Some(h) = args.get("host").and_then(Value::as_str) else {
            return invalid_tool_arg("host", "missing", locale_pref);
        };
        let Some(p) = args
            .get("port")
            .and_then(Value::as_u64)
            .and_then(|v| u16::try_from(v).ok())
        else {
            return invalid_tool_arg("port", "missing or out of range", locale_pref);
        };
        (h.to_string(), p)
    };
    let timeout_ms = args
        .get("timeout_ms")
        .and_then(Value::as_u64)
        .unwrap_or(2000);
    let target = format!("{host}:{port}");
    let started = Instant::now();
    match timeout(
        Duration::from_millis(timeout_ms),
        TcpStream::connect((host.as_str(), port)),
    )
    .await
    {
        Ok(Ok(_stream)) => {
            let latency_ms = started.elapsed().as_millis() as u64;
            crate::offline::cli_build_env(
                &LocaleCatalog::new(),
                locale_pref,
                ResponseCode::Ok,
                ("probe_target", MessageKey::DiagTcpProbeOk),
                json!({ "host": host, "port": port, "reachable": true, "latency_ms": latency_ms }),
                &[("target", &target), ("latency_ms", &latency_ms.to_string())],
                None,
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
