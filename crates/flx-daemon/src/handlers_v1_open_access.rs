//! V1 Open Access config RPC handlers (`open_access.status`, `open_access.set`, `open_access.acl_set`).

use flx_core::cjson as json;
use flx_core::{GuardrailError, JsonObj, OpenAccessConfig};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use serde_json::Value;

use crate::handlers::err_env;
use crate::handlers_util::{RPC_META_KEYS, ok_connected};
use crate::handlers_wave18_pair::require_human_trusted;
use crate::runtime::DaemonRuntime;

pub(crate) async fn handle_open_access_rpc(
    op: u8,
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    match op {
        0 => Box::pin(handle_open_access_status(rt, cat, loc, p)).await,
        1 => Box::pin(handle_open_access_set(rt, cat, loc, p)).await,
        _ => Box::pin(handle_open_access_acl_set(rt, cat, loc, p)).await,
    }
}

fn open_access_facts(sv: u64, cfg: &OpenAccessConfig) -> Value {
    json!({
        "state_version": sv,
        "stdio_enabled": cfg.stdio_enabled,
        "http_enabled": cfg.http_enabled,
        "http_port": cfg.http_port,
        "http_lan_circles": cfg.http_lan_circles,
        "timeout_sec": cfg.timeout_sec,
        "global_policy": cfg.global_policy,
        "disabled_capabilities": cfg.disabled_capabilities,
        "resource_acls": cfg.resource_acls,
    })
}

async fn handle_open_access_status(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    const STEP: &str = "open_access.status";
    if let Some(env) = rt.guard_trusted_read(cat, loc, STEP, p).await {
        return env;
    }
    if let Err(err) = JsonObj::from_value(p, true).and_then(|o| o.deny_unknown(&[], RPC_META_KEYS))
    {
        return err_env(cat, loc, STEP, err);
    }
    let sv = rt.state_version().await;
    let cfg = rt.v1.open_access.read().await.clone();
    ok_connected(cat, loc, STEP, sv, open_access_facts(sv, &cfg))
}

async fn handle_open_access_set(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    const STEP: &str = "open_access.set";
    let (actor, ctx) = match require_human_trusted(rt, STEP, p).await {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let obj = match JsonObj::from_value(p, false) {
        Ok(o) => o,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    if let Err(err) = obj.deny_unknown(
        &[
            "stdio_enabled",
            "http_enabled",
            "http_port",
            "http_lan_circles",
            "timeout_sec",
            "global_policy",
            "disabled_capabilities",
        ],
        RPC_META_KEYS,
    ) {
        return err_env(cat, loc, STEP, err);
    }

    let updated = {
        let mut guard = rt.v1.open_access.write().await;
        let mut next = guard.clone();
        if let Err(err) = apply_open_access_patch(&obj, &mut next) {
            return err_env(cat, loc, STEP, err);
        }
        if let Err(e) = rt.v1.persist_open_access_if_configured(&next) {
            return err_env(
                cat,
                loc,
                STEP,
                GuardrailError::invalid_argument("open_access", &e),
            );
        }
        *guard = next;
        guard.clone()
    };

    let detail = format!(
        "stdio={},http={},port={},policy={}",
        updated.stdio_enabled, updated.http_enabled, updated.http_port, updated.global_policy
    );
    match rt
        .audit_mutation(&actor, "open_access_set", STEP, detail, &ctx)
        .await
    {
        Ok(sv) => ok_connected(cat, loc, STEP, sv, open_access_facts(sv, &updated)),
        Err(err) => err_env(cat, loc, STEP, err),
    }
}

fn apply_open_access_patch(
    obj: &JsonObj<'_>,
    cfg: &mut OpenAccessConfig,
) -> Result<(), GuardrailError> {
    if let Some(v) = obj.opt_bool("stdio_enabled")? {
        cfg.stdio_enabled = v;
    }
    if let Some(v) = obj.opt_bool("http_enabled")? {
        cfg.http_enabled = v;
    }
    if let Some(port_u64) = obj.opt_u64("http_port")? {
        let port = u16::try_from(port_u64).map_err(|_| {
            GuardrailError::invalid_argument("http_port", "http_port must be 1..=65535")
        })?;
        cfg.set_http_port(port)?;
    }
    if let Some(timeout_u64) = obj.opt_u64("timeout_sec")? {
        let secs = u32::try_from(timeout_u64).map_err(|_| {
            GuardrailError::invalid_argument("timeout_sec", "timeout_sec out of range")
        })?;
        cfg.set_timeout_sec(secs)?;
    }
    if let Some(policy) = obj.opt_str("global_policy")? {
        cfg.set_global_policy(&policy)?;
    }
    if let Some(val) = obj.get("http_lan_circles")
        && !val.is_null()
    {
        let arr = val.as_array().ok_or_else(|| {
            GuardrailError::invalid_argument("http_lan_circles", "must be an array of circle ids")
        })?;
        let mut list = Vec::with_capacity(arr.len());
        for item in arr {
            let s = item.as_str().ok_or_else(|| {
                GuardrailError::invalid_argument("http_lan_circles", "elements must be strings")
            })?;
            list.push(s.to_string());
        }
        cfg.set_http_lan_circles(list)?;
    }
    if let Some(val) = obj.get("disabled_capabilities")
        && !val.is_null()
    {
        let arr = val.as_array().ok_or_else(|| {
            GuardrailError::invalid_argument(
                "disabled_capabilities",
                "must be an array of capability ids",
            )
        })?;
        let mut list = Vec::with_capacity(arr.len());
        for item in arr {
            let s = item.as_str().ok_or_else(|| {
                GuardrailError::invalid_argument(
                    "disabled_capabilities",
                    "elements must be strings",
                )
            })?;
            list.push(s.to_string());
        }
        cfg.set_disabled_capabilities(list)?;
    }
    Ok(())
}

async fn handle_open_access_acl_set(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    const STEP: &str = "open_access.acl_set";
    let (actor, ctx) = match require_human_trusted(rt, STEP, p).await {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let obj = match JsonObj::from_value(p, false) {
        Ok(o) => o,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    if let Err(err) = obj.deny_unknown(
        &[
            "resource",
            "capability",
            "enabled",
            "policy",
            "resource_acls",
        ],
        RPC_META_KEYS,
    ) {
        return err_env(cat, loc, STEP, err);
    }

    let updated = {
        let mut guard = rt.v1.open_access.write().await;
        let mut next = guard.clone();
        if let Err(err) = apply_acl_patch(&obj, &mut next) {
            return err_env(cat, loc, STEP, err);
        }
        if let Err(e) = rt.v1.persist_open_access_if_configured(&next) {
            return err_env(
                cat,
                loc,
                STEP,
                GuardrailError::invalid_argument("open_access", &e),
            );
        }
        *guard = next;
        guard.clone()
    };

    let detail = format!(
        "disabled_caps={},resource_acls={}",
        updated.disabled_capabilities.len(),
        updated.resource_acls.len()
    );
    match rt
        .audit_mutation(&actor, "open_access_acl_set", STEP, detail, &ctx)
        .await
    {
        Ok(sv) => ok_connected(cat, loc, STEP, sv, open_access_facts(sv, &updated)),
        Err(err) => err_env(cat, loc, STEP, err),
    }
}

fn apply_acl_patch(obj: &JsonObj<'_>, cfg: &mut OpenAccessConfig) -> Result<(), GuardrailError> {
    let mut touched = false;
    if let Some(cap) = obj.opt_str("capability")? {
        let enabled = obj.opt_bool("enabled")?.ok_or_else(|| {
            GuardrailError::invalid_argument(
                "enabled",
                "enabled boolean is required with capability",
            )
        })?;
        cfg.set_capability_enabled(&cap, enabled)?;
        touched = true;
    }
    if let Some(resource) = obj.opt_str("resource")? {
        let policy = obj.get("policy").cloned().unwrap_or(Value::Null);
        cfg.set_resource_acl(&resource, policy)?;
        touched = true;
    }
    if let Some(val) = obj.get("resource_acls")
        && !val.is_null()
    {
        let map = val.as_object().ok_or_else(|| {
            GuardrailError::invalid_argument("resource_acls", "resource_acls must be an object")
        })?;
        for (k, v) in map {
            cfg.set_resource_acl(k, v.clone())?;
        }
        touched = true;
    }
    if !touched {
        return Err(GuardrailError::invalid_argument(
            "resource",
            "provide capability+enabled, resource+policy, or resource_acls",
        ));
    }
    Ok(())
}
