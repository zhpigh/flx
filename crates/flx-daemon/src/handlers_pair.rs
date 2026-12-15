//! Wave 8A Daemon UDS JSON-RPC 2.0 pairing handlers (`pair.create` / `pair.inspect`)
//! enforcing strict L-013 / L-014 domain separation:
//! ONLY `token_fingerprint` and `routing_tag` are ever written to audit logs;
//! plaintext `flx://pair?...` tokens and `wire_auth` proofs are NEVER logged.

use flx_core::{GuardrailError, contains_forbidden_host_char};
use flx_i18n::{LocaleCatalog, MessageKey, ResponseEnvelope, params};
use flx_mesh::{create_pairing_uri, parse_pairing_uri};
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
    let reason = p
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or("pair create");
    if ctx.trust.is_untrusted() {
        let err = rt
            .cp
            .reject_untrusted_action(
                &actor,
                "pair.create",
                reason,
                "untrusted_external cannot mint pairing URIs",
                &ctx,
            )
            .await;
        return err_env(catalog, locale_pref, "pair.create", err);
    }

    let explicit_relay = p
        .get("relay_url")
        .or_else(|| p.get("relay"))
        .and_then(Value::as_str);
    let (relay_url, relay_auto_selected) = match explicit_relay {
        Some(raw) if !raw.is_empty() => {
            if contains_forbidden_host_char(raw) {
                return err_env(
                    catalog,
                    locale_pref,
                    "pair.create",
                    GuardrailError::invalid_argument(
                        "relay_url",
                        "relay_url contains forbidden control or whitespace characters",
                    ),
                );
            }
            (raw.to_string(), false)
        }
        _ => {
            let mesh = rt.mesh.read().await;
            let Some(auto_url) = mesh.relay_pool.select_pairing_relay_url() else {
                return err_env(
                    catalog,
                    locale_pref,
                    "pair.create",
                    GuardrailError::invalid_argument(
                        "relay_url",
                        "no relay available in RelayPool",
                    ),
                );
            };
            (auto_url, true)
        }
    };
    let ttl_secs = match p.get("ttl_secs") {
        None | Some(Value::Null) => 300,
        Some(v) => match v.as_u64() {
            Some(t) => t,
            None => {
                return err_env(
                    catalog,
                    locale_pref,
                    "pair.create",
                    GuardrailError::invalid_argument("ttl_secs", "ttl_secs must be an integer"),
                );
            }
        },
    };

    let created = {
        let mesh = rt.mesh.read().await;
        match create_pairing_uri(&relay_url, mesh.identity(), ttl_secs, now_unix_secs()) {
            Ok(c) => c,
            Err(err) => {
                return err_env(
                    catalog,
                    locale_pref,
                    "pair.create",
                    GuardrailError::invalid_argument("pair.create", &err.to_string()),
                );
            }
        }
    };

    // L-013 / L-014 domain separation: NEVER write plaintext `flx://pair?...` or `wire_auth` to audit!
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
                "relay_url": created.relay_url,
                "relay_auto_selected": relay_auto_selected,
                "pubkey_hex": created.pubkey_hex,
                "pubkey_fingerprint": created.pubkey_fingerprint,
                "token_fingerprint_sha256": created.token_fingerprint_hex,
                "routing_tag": created.routing_tag_hex,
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
    let Some(uri) = p.get("uri").and_then(Value::as_str) else {
        return err_env(
            catalog,
            locale_pref,
            "pair.inspect",
            GuardrailError::invalid_argument("uri", "missing pairing uri string"),
        );
    };
    let now = now_unix_secs();
    match parse_pairing_uri(uri, now) {
        Ok(parsed) => {
            let st = rt.cp.status().await;
            ok_env(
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
                    "expires_at": parsed.expires_at,
                    "expires_in_secs": parsed.expires_at.saturating_sub(now),
                    "auth_domain_separated": true,
                }),
                MessageKey::StatusConnected,
                params(&[("version", &st.state_version.to_string())]),
            )
        }
        Err(err) => err_env(
            catalog,
            locale_pref,
            "pair.inspect",
            GuardrailError::invalid_argument("uri", &err.to_string()),
        ),
    }
}
