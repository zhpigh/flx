//! Wave 18A Daemon RPC handlers for permanent device pairing & first-time human approval
//! (`pair.regenerate`, `pair.request`, `pair.pending`, `pair.approve`, `pair.reject`).

use flx_core::cjson as json;
use flx_core::{GuardrailError, contains_forbidden_host_char};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use serde_json::Value;

use crate::handlers::{err_env, parse_actor};
use crate::handlers_ops::parse_plane_context;
use crate::handlers_sub::is_strict_human;
use crate::handlers_util::ok_connected;
use crate::handlers_wave8::now_unix_ms;
use crate::runtime::DaemonRuntime;

pub(crate) fn now_unix_secs() -> u64 {
    now_unix_ms() / 1_000
}

pub(crate) async fn require_human_trusted(
    rt: &DaemonRuntime,
    method: &'static str,
    p: &Value,
) -> Result<(flx_core::Actor, flx_core::PlaneContext), GuardrailError> {
    let actor = parse_actor(p);
    let ctx = parse_plane_context(p)?;
    if ctx.trust.is_untrusted() {
        return Err(rt
            .cp
            .reject_untrusted_action(
                &actor,
                method,
                method,
                "untrusted_external is forbidden",
                &ctx,
            )
            .await);
    }
    if !is_strict_human(&actor, p) {
        return Err(GuardrailError::unauthorized(
            method,
            "this operation is strictly human-only; AI actors are forbidden",
        ));
    }
    Ok((actor, ctx))
}

fn parse_pair_target(p: &Value) -> Option<&str> {
    if let Some(req_id) = p.get("request_id").and_then(Value::as_str) {
        flx_core::is_valid_identifier_slug(req_id).then_some(req_id)
    } else if let Some(peer_id) = p.get("peer_id").and_then(Value::as_str) {
        flx_core::is_valid_peer_id(peer_id).then_some(peer_id)
    } else {
        None
    }
}

pub(crate) async fn handle_pair_rpc(
    op: u8,
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let step = match op {
        0 => "pair.regenerate",
        1 => "pair.request",
        2 => "pair.pending",
        3 => "pair.approve",
        _ => "pair.reject",
    };
    if op == 1 {
        let actor = parse_actor(p);
        let ctx = match parse_plane_context(p) {
            Ok(c) => c,
            Err(err) => return err_env(catalog, locale_pref, step, err),
        };
        if ctx.trust.is_untrusted() {
            return crate::handlers_util::reject_untrusted_env(
                rt,
                catalog,
                locale_pref,
                &actor,
                (step, step),
                "untrusted_external cannot submit pairing requests",
                &ctx,
            )
            .await;
        }
        let Some(code) = p
            .get("code")
            .or_else(|| p.get("uri"))
            .or_else(|| p.get("pair_link"))
            .or_else(|| p.get("qr_payload"))
            .and_then(Value::as_str)
        else {
            return crate::handlers_util::invalid_arg_env(
                catalog,
                locale_pref,
                step,
                "code",
                "missing pairing code/uri/qr_payload",
            );
        };
        let Some(peer_pubkey_hex) = crate::handlers_util::param_str_strict(p, "peer_pubkey_hex")
        else {
            return crate::handlers_util::invalid_arg_env(
                catalog,
                locale_pref,
                step,
                "peer_pubkey_hex",
                "missing or invalid peer_pubkey_hex",
            );
        };
        let device_name = match p.get("device_name") {
            None | Some(Value::Null) => "new-device",
            Some(Value::String(s))
                if !s.is_empty() && s.trim() == s && !s.chars().any(char::is_control) =>
            {
                s.as_str()
            }
            Some(_) => {
                return crate::handlers_util::invalid_arg_env(
                    catalog,
                    locale_pref,
                    step,
                    "device_name",
                    "device_name must be a non-empty printable string without surrounding whitespace",
                );
            }
        };
        let (req_view, sas_code) = {
            let mut mesh = rt.mesh.write().await;
            let local_pub = mesh.identity().pubkey_hex().to_string();
            match mesh.submit_permanent_pair_request(
                code,
                peer_pubkey_hex,
                device_name,
                now_unix_secs(),
            ) {
                Ok(v) => {
                    let sas = flx_mesh::derive_sas_code_hex(&local_pub, &v.pubkey_hex)
                        .unwrap_or_else(|_| "000 000".to_string());
                    (v, sas)
                }
                Err(err) => return err_env(catalog, locale_pref, step, err),
            }
        };
        let detail = format!(
            "request_id={},peer_fp={},code_kind={}",
            req_view.request_id, req_view.pubkey_fingerprint, req_view.presented_code_kind
        );
        return match rt
            .audit_mutation(&actor, "pair_request", step, detail, &ctx)
            .await
        {
            Ok(sv) => ok_connected(
                catalog,
                locale_pref,
                step,
                sv,
                json!({
                    "state_version": sv,
                    "request": req_view,
                    "sas_code": sas_code,
                    "confirmation_state": "pending_approval",
                    "requires_human_approval": true,
                }),
            ),
            Err(err) => err_env(catalog, locale_pref, step, err),
        };
    }

    let (actor, ctx) = match require_human_trusted(rt, step, p).await {
        Ok(v) => v,
        Err(err) => return err_env(catalog, locale_pref, step, err),
    };
    match op {
        0 => {
            let relay_override = p
                .get("relay_url")
                .or_else(|| p.get("relay"))
                .and_then(Value::as_str);
            if let Some(raw) = relay_override
                && !raw.is_empty()
                && contains_forbidden_host_char(raw)
            {
                return crate::handlers_util::invalid_arg_env(
                    catalog,
                    locale_pref,
                    step,
                    "relay_url",
                    "forbidden characters in relay_url",
                );
            }
            let (view, trusted_preserved_count) = {
                let mut mesh = rt.mesh.write().await;
                match mesh.regenerate_permanent_pairing(relay_override, now_unix_secs()) {
                    Ok(v) => (v, mesh.sovereign.list_trusted().len()),
                    Err(err) => return err_env(catalog, locale_pref, step, err),
                }
            };
            let detail = format!(
                "pair_epoch={},token_fingerprint={},trusted_preserved={}",
                view.pair_epoch, view.token_fingerprint_sha256, trusted_preserved_count
            );
            match rt
                .audit_mutation(&actor, "pair_regenerate", step, detail, &ctx)
                .await
            {
                Ok(sv) => ok_connected(
                    catalog,
                    locale_pref,
                    step,
                    sv,
                    json!({
                        "state_version": sv,
                        "credential": view,
                        "uri": view.uri,
                        "pair_link": view.pair_link,
                        "qr_payload": view.qr_payload,
                        "short_code": view.short_code,
                        "pair_epoch": view.pair_epoch,
                        "never_expires": view.never_expires,
                        "trusted_peers_preserved": trusted_preserved_count,
                        "zero_audit_plaintext": true,
                    }),
                ),
                Err(err) => err_env(catalog, locale_pref, step, err),
            }
        }
        2 => {
            let sv = rt.state_version().await;
            let (pending, local_pub) = {
                let mesh = rt.mesh.read().await;
                (
                    mesh.sovereign.list_pending(),
                    mesh.identity().pubkey_hex().to_string(),
                )
            };
            let enriched: Vec<Value> = pending
                .iter()
                .map(|r| {
                    let mut val = serde_json::to_value(r).unwrap_or(Value::Null);
                    let sas = flx_mesh::derive_sas_code_hex(&local_pub, &r.pubkey_hex)
                        .unwrap_or_else(|_| "000 000".to_string());
                    if let Some(map) = val.as_object_mut() {
                        map.insert("sas_code".to_string(), Value::String(sas));
                        map.insert(
                            "confirmation_state".to_string(),
                            Value::String("pending_approval".to_string()),
                        );
                    }
                    val
                })
                .collect();
            ok_connected(
                catalog,
                locale_pref,
                step,
                sv,
                json!({ "state_version": sv, "count": enriched.len(), "pending": enriched }),
            )
        }
        3 => {
            let Some(target) = parse_pair_target(p) else {
                return crate::handlers_util::invalid_arg_env(
                    catalog,
                    locale_pref,
                    step,
                    "request_id",
                    "missing or invalid request_id/peer_id",
                );
            };
            let is_own_device = p
                .get("is_own_device")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let peer = {
                let mut mesh = rt.mesh.write().await;
                match mesh.approve_pending_peer(target, is_own_device, now_unix_secs()) {
                    Ok(v) => v,
                    Err(err) => return err_env(catalog, locale_pref, step, err),
                }
            };
            let detail = format!(
                "peer_fp={},is_own_device={}",
                peer.pubkey_fingerprint, peer.is_own_device
            );
            match rt
                .audit_mutation(&actor, "pair_approve", step, detail, &ctx)
                .await
            {
                Ok(sv) => ok_connected(
                    catalog,
                    locale_pref,
                    step,
                    sv,
                    json!({ "state_version": sv, "peer": peer }),
                ),
                Err(err) => err_env(catalog, locale_pref, step, err),
            }
        }
        _ => {
            let Some(target) = parse_pair_target(p) else {
                return crate::handlers_util::invalid_arg_env(
                    catalog,
                    locale_pref,
                    step,
                    "request_id",
                    "missing or invalid request_id/peer_id",
                );
            };
            let rejected = {
                let mut mesh = rt.mesh.write().await;
                match mesh.sovereign.reject_pending(target) {
                    Ok(v) => v,
                    Err(err) => return err_env(catalog, locale_pref, step, err),
                }
            };
            let detail = format!(
                "request_id={},peer_fp={}",
                rejected.request_id, rejected.pubkey_fingerprint
            );
            match rt
                .audit_mutation(&actor, "pair_reject", step, detail, &ctx)
                .await
            {
                Ok(sv) => ok_connected(
                    catalog,
                    locale_pref,
                    step,
                    sv,
                    json!({ "state_version": sv, "rejected": rejected }),
                ),
                Err(err) => err_env(catalog, locale_pref, step, err),
            }
        }
    }
}
