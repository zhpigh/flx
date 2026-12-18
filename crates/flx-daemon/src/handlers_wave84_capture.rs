//! Wave 84A capture waterfall, rewrite/mock rule management, SSRF-hardened replay,
//! and redacted HAR 1.2 export UDS JSON-RPC 2.0 handlers (`capture.*`).

use std::future::Future;
use std::pin::Pin;

use flx_core::cjson as json;
use flx_core::{
    CapturePolicySnapshot, DEFAULT_WATERFALL_LIST_LIMIT, GuardrailError, JsonObj,
    MAX_WATERFALL_LIST_LIMIT, RewriteRule, WaterfallQuery, is_valid_identifier_slug, jval,
};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use serde_json::Value;

use crate::capture_replay::{DEFAULT_REPLAY_TIMEOUT_MS, execute_capture_replay};
use crate::handlers::err_env;
use crate::handlers_util::{ok_connected, parse_strict_human_ctx, parse_trusted_ctx};
use crate::handlers_wave31_circle_group::dto::check_trusted_read;
use crate::runtime::DaemonRuntime;
use crate::sync_pipe::rpc_parse::validate_actor_kind;

type BoxRpcFuture<'a> = Pin<Box<dyn Future<Output = ResponseEnvelope> + Send + 'a>>;

const RPC_META_KEYS: &[&str] = &[
    "actor_kind",
    "actor_id",
    "client_plane",
    "qos_class",
    "trust",
    "locale",
];
const WATERFALL_KEYS: &[&str] = &[
    "limit",
    "offset",
    "host",
    "method",
    "status",
    "only_rewritten",
    "only_bypassed",
];
const REWRITE_SET_KEYS: &[&str] = &[
    "rules",
    "capture_enabled",
    "https_decrypt_enabled",
    "custom_bypass_domains",
    "reason",
];
const REPLAY_KEYS: &[&str] = &["entry_id", "timeout_ms", "reason"];
const EXPORT_HAR_KEYS: &[&str] = &["limit", "host", "entry_ids"];

/// Dispatch Wave 84A `capture.*` RPC methods.
pub(crate) fn try_route_wave84_capture_rpc<'a>(
    rt: &'a DaemonRuntime,
    cat: &'a LocaleCatalog,
    loc: &'a str,
    method: &str,
    p: &'a Value,
) -> Option<BoxRpcFuture<'a>> {
    match method {
        "capture.waterfall" => Some(Box::pin(handle_capture_waterfall(rt, cat, loc, p))),
        "capture.rewrite_set" => Some(Box::pin(handle_capture_rewrite_set(rt, cat, loc, p))),
        "capture.rewrite_list" => Some(Box::pin(handle_capture_rewrite_list(rt, cat, loc, p))),
        "capture.replay" => Some(Box::pin(handle_capture_replay(rt, cat, loc, p))),
        "capture.export_har" => Some(Box::pin(handle_capture_export_har(rt, cat, loc, p))),
        _ => None,
    }
}

async fn guard_read(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    step: &'static str,
    p: &Value,
) -> Option<ResponseEnvelope> {
    if let Err(err) = validate_actor_kind(p) {
        return Some(err_env(cat, loc, step, err));
    }
    check_trusted_read(rt, cat, loc, step, p).await
}

async fn handle_capture_waterfall(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    const STEP: &str = "capture.waterfall";
    if let Some(env) = guard_read(rt, cat, loc, STEP, p).await {
        return env;
    }
    let query = match parse_waterfall_query(p) {
        Ok(q) => q,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let sv = rt.cp.status().await.state_version;
    let proxy_addr = rt
        .capture_proxy
        .read()
        .await
        .as_ref()
        .map(|h| h.listen_addr.to_string());
    let (policy, page) = {
        let eng = rt.capture.read().await;
        (eng.policy_snapshot(), eng.query_waterfall(&query))
    };
    ok_connected(
        cat,
        loc,
        STEP,
        sv,
        json!({
            "state_version": sv,
            "capture_enabled": policy.capture_enabled,
            "https_decrypt_enabled": policy.https_decrypt_enabled,
            "privacy_bypass_enabled": policy.privacy_bypass_enabled,
            "rewrite_rule_count": policy.rewrite_rule_count,
            "proxy_listen_addr": proxy_addr,
            "total_count": page.total_count,
            "returned_count": page.returned_count,
            "offset": page.offset,
            "limit": page.limit,
            "has_more": page.has_more,
            "entries": jval(&page.entries),
        }),
    )
}

async fn handle_capture_rewrite_set(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    const STEP: &str = "capture.rewrite_set";
    let obj = match JsonObj::from_value(p, false)
        .and_then(|o| o.deny_unknown(REWRITE_SET_KEYS, RPC_META_KEYS).map(|()| o))
    {
        Ok(o) => o,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let reason = obj
        .opt_str("reason")
        .ok()
        .flatten()
        .unwrap_or_else(|| "capture rewrite set".to_string());
    let (actor, ctx) = match parse_strict_human_ctx(
        rt,
        cat,
        loc,
        p,
        (STEP, &reason),
        "untrusted_external cannot mutate capture rewrite rules",
        "capture.rewrite_set is strictly human-only; AI actors have read/replay/export access only",
    )
    .await
    {
        Ok(v) => v,
        Err(env) => return env,
    };

    let (rules_opt, cap_en, https_dec, custom_bypass) = match parse_rewrite_set_fields(&obj) {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let (policy, rules) = {
        let mut eng = rt.capture.write().await;
        if let Some(list) = rules_opt
            && let Err(err) = eng.set_rewrite_rules(list)
        {
            return err_env(cat, loc, STEP, err);
        }
        if let Some(domains) = custom_bypass
            && let Err(err) = eng.set_custom_bypass_domains(domains)
        {
            return err_env(cat, loc, STEP, err);
        }
        if let Some(en) = cap_en {
            eng.set_capture_enabled(en);
        }
        if let Some(dec) = https_dec {
            eng.set_https_decrypt_enabled(dec);
        }
        (eng.policy_snapshot(), eng.list_rewrite_rules())
    };
    let detail = format!(
        "rules={},capture_enabled={},https_decrypt={},custom_bypass={}",
        rules.len(),
        policy.capture_enabled,
        policy.https_decrypt_enabled,
        policy.custom_bypass_domains.len()
    );
    let sv = match rt
        .cp
        .record_audited_mutation(&actor, "capture_rewrite_set", &reason, detail, &ctx)
        .await
    {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    ok_connected(cat, loc, STEP, sv, policy_rules_facts(sv, &policy, &rules))
}

async fn handle_capture_rewrite_list(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    const STEP: &str = "capture.rewrite_list";
    if let Some(env) = guard_read(rt, cat, loc, STEP, p).await {
        return env;
    }
    if let Err(err) = JsonObj::from_value(p, true).and_then(|o| o.deny_unknown(&[], RPC_META_KEYS))
    {
        return err_env(cat, loc, STEP, err);
    }
    let sv = rt.cp.status().await.state_version;
    let (policy, rules) = {
        let eng = rt.capture.read().await;
        (eng.policy_snapshot(), eng.list_rewrite_rules())
    };
    ok_connected(cat, loc, STEP, sv, policy_rules_facts(sv, &policy, &rules))
}

fn policy_rules_facts(sv: u64, policy: &CapturePolicySnapshot, rules: &[RewriteRule]) -> Value {
    json!({
        "state_version": sv,
        "capture_enabled": policy.capture_enabled,
        "https_decrypt_enabled": policy.https_decrypt_enabled,
        "privacy_bypass_enabled": policy.privacy_bypass_enabled,
        "rule_count": rules.len(),
        "rules": jval(&rules),
        "custom_bypass_domains": policy.custom_bypass_domains,
    })
}

async fn handle_capture_replay(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    const STEP: &str = "capture.replay";
    let obj = match JsonObj::from_value(p, false)
        .and_then(|o| o.deny_unknown(REPLAY_KEYS, RPC_META_KEYS).map(|()| o))
    {
        Ok(o) => o,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let entry_id = match obj.opt_str("entry_id") {
        Ok(Some(id)) if is_valid_identifier_slug(&id) => id,
        Ok(_) => {
            return err_env(
                cat,
                loc,
                STEP,
                GuardrailError::invalid_argument("entry_id", "missing or invalid entry_id slug"),
            );
        }
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let timeout_ms = match obj.opt_u64("timeout_ms") {
        Ok(v) => v.unwrap_or(DEFAULT_REPLAY_TIMEOUT_MS),
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    if let Err(env) = parse_trusted_ctx(
        rt,
        cat,
        loc,
        p,
        (STEP, &entry_id),
        "untrusted_external cannot invoke capture.replay",
    )
    .await
    {
        return env;
    }
    let Some(source) = rt.capture.read().await.get_replay_source(&entry_id) else {
        return err_env(cat, loc, STEP, GuardrailError::not_found(&entry_id));
    };
    let res = match execute_capture_replay(rt, source, timeout_ms).await {
        Ok(r) => r,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let sv = rt.cp.status().await.state_version;
    let t = res.timings;
    let facts = json!({
        "state_version": sv, "source_entry_id": res.source_entry_id,
        "replay_entry_id": res.replay_entry_id, "method": res.method, "url": res.url,
        "host": res.host, "status": res.status, "bytes": res.bytes,
        "dns_ms": t.dns_ms, "connect_ms": t.connect_ms, "tls_ms": t.tls_ms,
        "ttfb_ms": t.ttfb_ms, "total_ms": t.total_ms,
        "response_headers": jval(&res.response_headers),
    });
    ok_connected(cat, loc, STEP, sv, facts)
}

async fn handle_capture_export_har(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    const STEP: &str = "capture.export_har";
    if let Some(env) = guard_read(rt, cat, loc, STEP, p).await {
        return env;
    }
    let obj = match JsonObj::from_value(p, true)
        .and_then(|o| o.deny_unknown(EXPORT_HAR_KEYS, RPC_META_KEYS).map(|()| o))
    {
        Ok(o) => o,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let limit = match obj.opt_u64("limit") {
        Ok(v) => v.unwrap_or(200).clamp(1, MAX_WATERFALL_LIST_LIMIT as u64) as usize,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let (host, entry_ids) = match (obj.opt_str("host"), obj.opt_str_vec("entry_ids")) {
        (Ok(h), Ok(ids)) => (h, ids),
        (Err(err), _) | (_, Err(err)) => return err_env(cat, loc, STEP, err),
    };
    let sv = rt.cp.status().await.state_version;
    let (har_json, entry_count) =
        rt.capture
            .read()
            .await
            .export_har(limit, host.as_deref(), entry_ids.as_deref());
    let facts = json!({
        "state_version": sv, "har_version": "1.2", "entry_count": entry_count,
        "redaction_applied": true, "har_json": har_json,
    });
    ok_connected(cat, loc, STEP, sv, facts)
}

type RewriteSetFields = (
    Option<Vec<RewriteRule>>,
    Option<bool>,
    Option<bool>,
    Option<Vec<String>>,
);

fn parse_rewrite_set_fields(obj: &JsonObj<'_>) -> Result<RewriteSetFields, GuardrailError> {
    let rules = match obj.get("rules") {
        None | Some(Value::Null) => None,
        Some(v) => Some(
            serde_json::from_value::<Vec<RewriteRule>>(v.clone())
                .map_err(|e| GuardrailError::invalid_argument("rules", &e.to_string()))?,
        ),
    };
    Ok((
        rules,
        obj.opt_bool("capture_enabled")?,
        obj.opt_bool("https_decrypt_enabled")?,
        obj.opt_str_vec("custom_bypass_domains")?,
    ))
}

fn parse_waterfall_query(p: &Value) -> Result<WaterfallQuery, GuardrailError> {
    let obj = JsonObj::from_value(p, true)?;
    obj.deny_unknown(WATERFALL_KEYS, RPC_META_KEYS)?;
    let limit = obj
        .opt_u64("limit")?
        .map(|v| v.clamp(1, MAX_WATERFALL_LIST_LIMIT as u64) as usize)
        .unwrap_or(DEFAULT_WATERFALL_LIST_LIMIT);
    let offset = obj.opt_u64("offset")?.unwrap_or(0) as usize;
    let status = match obj.opt_u64("status")? {
        Some(code) if (100..=599).contains(&code) => Some(code as u16),
        Some(_) => {
            return Err(GuardrailError::invalid_argument(
                "status",
                "HTTP status filter must be in 100..=599",
            ));
        }
        None => None,
    };
    Ok(WaterfallQuery {
        limit,
        offset,
        host: obj.opt_str("host")?,
        method: obj.opt_str("method")?,
        status,
        only_rewritten: obj.opt_bool("only_rewritten")?.unwrap_or(false),
        only_bypassed: obj.opt_bool("only_bypassed")?.unwrap_or(false),
    })
}
