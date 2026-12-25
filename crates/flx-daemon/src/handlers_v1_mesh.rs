//! V1 Private Mesh device & relay RPC handlers:
//! `mesh.device_update`, `mesh.relay_list`, `mesh.relay_set`.

use std::collections::BTreeMap;

use flx_core::cjson as json;
use flx_core::{GuardrailError, JsonObj};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use flx_mesh::MeshDevicePatch;
use serde_json::Value;

use crate::handlers::err_env;
use crate::handlers_util::{RPC_META_KEYS, ok_connected};
use crate::handlers_wave18_pair::require_human_trusted;
use crate::runtime::DaemonRuntime;

pub(crate) async fn handle_v1_mesh_rpc(
    op: u8,
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    match op {
        0 => Box::pin(handle_mesh_device_update(rt, cat, loc, p)).await,
        1 => Box::pin(handle_mesh_relay_list(rt, cat, loc, p)).await,
        _ => Box::pin(handle_mesh_relay_set(rt, cat, loc, p)).await,
    }
}

pub(crate) fn parse_str_array(
    obj: &JsonObj<'_>,
    key: &'static str,
) -> Result<Option<Vec<String>>, GuardrailError> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(arr)) => {
            let mut out = Vec::with_capacity(arr.len());
            for item in arr {
                let Some(s) = item.as_str() else {
                    return Err(GuardrailError::invalid_argument(
                        key,
                        "array elements must be strings",
                    ));
                };
                out.push(s.to_string());
            }
            Ok(Some(out))
        }
        Some(_) => Err(GuardrailError::invalid_argument(
            key,
            "must be an array of strings",
        )),
    }
}

fn parse_lan_ips(obj: &JsonObj<'_>) -> Result<Option<BTreeMap<String, String>>, GuardrailError> {
    match obj.get("lan_ips") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Object(map)) => {
            let mut out = BTreeMap::new();
            for (k, v) in map {
                let Some(s) = v.as_str() else {
                    return Err(GuardrailError::invalid_argument(
                        "lan_ips",
                        "lan_ips values must be IP strings",
                    ));
                };
                out.insert(k.clone(), s.to_string());
            }
            Ok(Some(out))
        }
        Some(_) => Err(GuardrailError::invalid_argument(
            "lan_ips",
            "lan_ips must be an object mapping circle_id -> IP string",
        )),
    }
}

async fn handle_mesh_device_update(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    const STEP: &str = "mesh.device_update";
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
            "id",
            "name",
            "circles",
            "lan_ips",
            "allow_exit_node",
            "share_local_subnet",
            "subnet_cidrs",
            "shields_up",
        ],
        RPC_META_KEYS,
    ) {
        return err_env(cat, loc, STEP, err);
    }
    let id = match obj.req_str("id") {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let patch = match (|| -> Result<MeshDevicePatch, GuardrailError> {
        Ok(MeshDevicePatch {
            name: obj.opt_str("name")?,
            circles: parse_str_array(&obj, "circles")?,
            lan_ips: parse_lan_ips(&obj)?,
            allow_exit_node: obj.opt_bool("allow_exit_node")?,
            share_local_subnet: obj.opt_bool("share_local_subnet")?,
            subnet_cidrs: parse_str_array(&obj, "subnet_cidrs")?,
            shields_up: obj.opt_bool("shields_up")?,
        })
    })() {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };

    let updated = {
        let mut mesh = rt.mesh.write().await;
        match mesh.update_device_profile(&id, patch) {
            Ok(v) => v,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return err_env(cat, loc, STEP, GuardrailError::not_found(&id));
            }
            Err(e) => {
                return err_env(
                    cat,
                    loc,
                    STEP,
                    GuardrailError::invalid_argument("device", &e.to_string()),
                );
            }
        }
    };

    let detail = format!(
        "id={},is_self={},shields_up={},allow_exit_node={},share_local_subnet={}",
        updated.id,
        updated.is_self,
        updated.shields_up,
        updated.allow_exit_node,
        updated.share_local_subnet
    );
    match rt
        .audit_mutation(&actor, "mesh_device_update", STEP, detail, &ctx)
        .await
    {
        Ok(sv) => ok_connected(
            cat,
            loc,
            STEP,
            sv,
            json!({ "state_version": sv, "device": updated }),
        ),
        Err(err) => err_env(cat, loc, STEP, err),
    }
}

async fn handle_mesh_relay_list(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    const STEP: &str = "mesh.relay_list";
    if let Some(env) = rt.guard_trusted_read(cat, loc, STEP, p).await {
        return env;
    }
    if let Err(err) = JsonObj::from_value(p, true).and_then(|o| o.deny_unknown(&[], RPC_META_KEYS))
    {
        return err_env(cat, loc, STEP, err);
    }
    let sv = rt.state_version().await;
    let (custom_url, best, relays) = {
        let mesh = rt.mesh.read().await;
        (
            mesh.relay_pool.custom_relay_url(),
            mesh.relay_pool.select_best_relay(),
            mesh.relay_pool.ranked_candidates(),
        )
    };
    ok_connected(
        cat,
        loc,
        STEP,
        sv,
        json!({
            "state_version": sv,
            "custom_relay_url": custom_url,
            "best_relay": best,
            "relays": relays,
        }),
    )
}

async fn handle_mesh_relay_set(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    const STEP: &str = "mesh.relay_set";
    let (actor, ctx) = match require_human_trusted(rt, STEP, p).await {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let obj = match JsonObj::from_value(p, false) {
        Ok(o) => o,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    if let Err(err) = obj.deny_unknown(&["url", "region", "clear"], RPC_META_KEYS) {
        return err_env(cat, loc, STEP, err);
    }
    let clear = obj.opt_bool("clear").ok().flatten().unwrap_or(false);
    let url = if clear {
        None
    } else {
        match obj.opt_str("url") {
            Ok(v) => v,
            Err(err) => return err_env(cat, loc, STEP, err),
        }
    };
    let region = match obj.opt_str("region") {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };

    let (custom_url, best, relays) = {
        let mut mesh = rt.mesh.write().await;
        let updated = match mesh.set_custom_relay(url.as_deref(), region.as_deref()) {
            Ok(v) => v,
            Err(e) => {
                return err_env(
                    cat,
                    loc,
                    STEP,
                    GuardrailError::invalid_argument("url", &e.to_string()),
                );
            }
        };
        (
            updated,
            mesh.relay_pool.select_best_relay(),
            mesh.relay_pool.ranked_candidates(),
        )
    };

    let detail = format!("custom_relay={}", custom_url.is_some());
    match rt
        .audit_mutation(&actor, "mesh_relay_set", STEP, detail, &ctx)
        .await
    {
        Ok(sv) => ok_connected(
            cat,
            loc,
            STEP,
            sv,
            json!({
                "state_version": sv,
                "custom_relay_url": custom_url,
                "best_relay": best,
                "relays": relays,
            }),
        ),
        Err(err) => err_env(cat, loc, STEP, err),
    }
}
