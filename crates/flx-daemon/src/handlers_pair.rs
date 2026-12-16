//! Wave 8A + Wave 18A Daemon UDS JSON-RPC 2.0 pairing handlers (`pair.create` / `pair.inspect`).
//!
//! - Default `pair.create` (no `ttl_secs`) returns this device's persisted permanent credential
//!   in 3 equivalent forms (`pair_link`, `qr_payload`, `short_code`: `FLX-XXXX-XXXX`), never expiring.
//! - Explicit `ttl_secs > 0` remains 100% backward-compatible for timed one-time pairing URIs.
//! - Enforces strict L-013 / L-014 domain separation: plaintext tokens are NEVER logged to audit.

use flx_core::contains_forbidden_host_char;
use flx_i18n::{LocaleCatalog, MessageKey, ResponseEnvelope, params};
use flx_mesh::{ParsedPermanentCode, create_pairing_uri, parse_pairing_uri, parse_permanent_code};
use serde_json::{Value, json};

use crate::handlers::{err_env, ok_env, parse_actor};
use crate::handlers_ops::parse_plane_context;
use crate::handlers_wave8::now_unix_ms;
use crate::runtime::DaemonRuntime;

fn now_unix_secs() -> u64 {
    now_unix_ms() / 1_000
}

pub(crate) async fn handle_pair_create(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let actor = parse_actor(p);
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return err_env(catalog, locale_pref, "pair.create", err),
    };
    let reason = crate::handlers_util::param_str(p, "reason").unwrap_or("pair create");
    if ctx.trust.is_untrusted() {
        return crate::handlers_util::reject_untrusted_env(
            rt,
            catalog,
            locale_pref,
            &actor,
            ("pair.create", reason),
            "untrusted_external cannot mint pairing URIs",
            &ctx,
        )
        .await;
    }

    let explicit_relay = p
        .get("relay_url")
        .or_else(|| p.get("relay"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty());
    if let Some(raw) = explicit_relay
        && contains_forbidden_host_char(raw)
    {
        return crate::handlers_util::invalid_arg_env(
            catalog,
            locale_pref,
            "pair.create",
            "relay_url",
            "relay_url contains forbidden control or whitespace characters",
        );
    }

    let explicit_ttl = match p.get("ttl_secs") {
        None | Some(Value::Null) => None,
        Some(v) => match v.as_u64() {
            Some(0) => None,
            Some(t) => Some(t),
            None => {
                return crate::handlers_util::invalid_arg_env(
                    catalog,
                    locale_pref,
                    "pair.create",
                    "ttl_secs",
                    "ttl_secs must be an integer",
                );
            }
        },
    };

    // Default (Wave 18A): export permanent one-device-one-code credential (never expires).
    if explicit_ttl.is_none() {
        let perm = {
            let mesh = rt.mesh.read().await;
            match mesh.export_permanent_pairing(explicit_relay) {
                Ok(v) => v,
                Err(err) => return err_env(catalog, locale_pref, "pair.create", err),
            }
        };
        let audit_detail = format!(
            "mode=permanent,pair_epoch={},token_fingerprint={},routing_tag={}",
            perm.pair_epoch, perm.token_fingerprint_sha256, perm.routing_tag
        );
        return match rt
            .cp
            .record_audited_mutation(&actor, "pair_create", reason, audit_detail, &ctx)
            .await
        {
            Ok(state_version) => ok_env(
                catalog,
                locale_pref,
                "pair.create",
                json!({
                    "state_version": state_version,
                    "device_node_id": perm.device_node_id,
                    "uri": perm.uri,
                    "pair_link": perm.pair_link,
                    "qr_payload": perm.qr_payload,
                    "short_code": perm.short_code,
                    "relay_url": perm.relay_url,
                    "relay_auto_selected": explicit_relay.is_none(),
                    "pubkey_hex": perm.pubkey_hex,
                    "pubkey_fingerprint": perm.pubkey_fingerprint,
                    "token_fingerprint_sha256": perm.token_fingerprint_sha256,
                    "routing_tag": perm.routing_tag,
                    "pair_epoch": perm.pair_epoch,
                    "never_expires": true,
                    "expires_at": 0,
                    "ttl_secs": 0,
                    "zero_audit_plaintext": true,
                    "auth_domain_separated": true,
                }),
                MessageKey::StatusConnected,
                params(&[("version", &state_version.to_string())]),
            ),
            Err(err) => err_env(catalog, locale_pref, "pair.create", err),
        };
    }

    // Legacy timed pairing URI path (explicit ttl_secs > 0).
    let ttl_secs = explicit_ttl.unwrap_or(300);
    let (relay_url, relay_auto_selected) = match explicit_relay {
        Some(raw) => (raw.to_string(), false),
        None => {
            let mesh = rt.mesh.read().await;
            let Some(auto_url) = mesh.relay_pool.select_pairing_relay_url() else {
                return crate::handlers_util::invalid_arg_env(
                    catalog,
                    locale_pref,
                    "pair.create",
                    "relay_url",
                    "no relay available in RelayPool",
                );
            };
            (auto_url, true)
        }
    };
    let (created, perm_short) = {
        let mesh = rt.mesh.read().await;
        let c = match create_pairing_uri(&relay_url, mesh.identity(), ttl_secs, now_unix_secs()) {
            Ok(c) => c,
            Err(err) => {
                return crate::handlers_util::invalid_arg_env(
                    catalog,
                    locale_pref,
                    "pair.create",
                    "pair.create",
                    &err.to_string(),
                );
            }
        };
        let short = mesh
            .export_permanent_pairing(None)
            .map(|p| p.short_code)
            .unwrap_or_default();
        (c, short)
    };

    let audit_detail = format!(
        "token_fingerprint={},routing_tag={},ttl_secs={}",
        created.token_fingerprint_hex, created.routing_tag_hex, created.ttl_secs
    );
    match rt
        .cp
        .record_audited_mutation(&actor, "pair_create", reason, audit_detail, &ctx)
        .await
    {
        Ok(state_version) => ok_env(
            catalog,
            locale_pref,
            "pair.create",
            json!({
                "state_version": state_version,
                "uri": created.uri,
                "pair_link": created.uri,
                "qr_payload": created.uri,
                "short_code": perm_short,
                "relay_url": created.relay_url,
                "relay_auto_selected": relay_auto_selected,
                "pubkey_hex": created.pubkey_hex,
                "pubkey_fingerprint": created.pubkey_fingerprint,
                "token_fingerprint_sha256": created.token_fingerprint_hex,
                "routing_tag": created.routing_tag_hex,
                "never_expires": false,
                "expires_at": created.expires_at,
                "ttl_secs": created.ttl_secs,
                "zero_audit_plaintext": true,
                "auth_domain_separated": true,
            }),
            MessageKey::StatusConnected,
            params(&[("version", &state_version.to_string())]),
        ),
        Err(err) => err_env(catalog, locale_pref, "pair.create", err),
    }
}

pub(crate) async fn handle_pair_inspect(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let actor = parse_actor(p);
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return err_env(catalog, locale_pref, "pair.inspect", err),
    };
    if ctx.trust.is_untrusted() {
        return crate::handlers_util::reject_untrusted_env(
            rt,
            catalog,
            locale_pref,
            &actor,
            ("pair.inspect", "pair.inspect"),
            "untrusted_external cannot probe local pairing codes",
            &ctx,
        )
        .await;
    }
    let Some(raw) = p
        .get("uri")
        .or_else(|| p.get("code"))
        .or_else(|| p.get("pair_link"))
        .or_else(|| p.get("qr_payload"))
        .and_then(Value::as_str)
    else {
        return crate::handlers_util::invalid_arg_env(
            catalog,
            locale_pref,
            "pair.inspect",
            "uri",
            "missing pairing uri or short code",
        );
    };

    let st = rt.cp.status().await;
    if let Ok(perm) = parse_permanent_code(raw) {
        return match perm {
            ParsedPermanentCode::ShortCode(code) => {
                let mesh = rt.mesh.read().await;
                let matches_local = mesh
                    .sovereign
                    .verify_presented_code(mesh.identity(), &code)
                    .is_ok();
                ok_env(
                    catalog,
                    locale_pref,
                    "pair.inspect",
                    json!({
                        "state_version": st.state_version,
                        "valid": true,
                        "code_kind": "short_code",
                        "short_code": code,
                        "matches_local_device": matches_local,
                        "never_expires": true,
                        "expires_at": 0,
                        "expires_in_secs": 0,
                        "auth_domain_separated": true,
                    }),
                    MessageKey::StatusConnected,
                    params(&[("version", &st.state_version.to_string())]),
                )
            }
            ParsedPermanentCode::Uri {
                kind,
                relay_url,
                pubkey_hex,
                pubkey_fingerprint,
                short_code,
                token_fingerprint_hex,
                routing_tag_hex,
                ..
            } => ok_env(
                catalog,
                locale_pref,
                "pair.inspect",
                json!({
                    "state_version": st.state_version,
                    "valid": true,
                    "code_kind": kind,
                    "relay_url": relay_url,
                    "pubkey_hex": pubkey_hex,
                    "pubkey_fingerprint": pubkey_fingerprint,
                    "short_code": short_code,
                    "token_fingerprint_sha256": token_fingerprint_hex,
                    "routing_tag": routing_tag_hex,
                    "never_expires": true,
                    "expires_at": 0,
                    "expires_in_secs": 0,
                    "auth_domain_separated": true,
                }),
                MessageKey::StatusConnected,
                params(&[("version", &st.state_version.to_string())]),
            ),
        };
    }

    let now = now_unix_secs();
    match parse_pairing_uri(raw, now) {
        Ok(parsed) => ok_env(
            catalog,
            locale_pref,
            "pair.inspect",
            json!({
                "state_version": st.state_version,
                "valid": true,
                "relay_url": parsed.relay_url,
                "pubkey_hex": parsed.pubkey_hex,
                "pubkey_fingerprint": parsed.pubkey_fingerprint,
                "token_fingerprint_sha256": parsed.token_fingerprint_hex,
                "routing_tag": parsed.routing_tag_hex,
                "never_expires": false,
                "expires_at": parsed.expires_at,
                "expires_in_secs": parsed.expires_at.saturating_sub(now),
                "auth_domain_separated": true,
            }),
            MessageKey::StatusConnected,
            params(&[("version", &st.state_version.to_string())]),
        ),
        Err(err) => crate::handlers_util::invalid_arg_env(
            catalog,
            locale_pref,
            "pair.inspect",
            "uri",
            &err.to_string(),
        ),
    }
}
