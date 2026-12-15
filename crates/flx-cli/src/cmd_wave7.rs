use std::collections::BTreeMap;
use std::io::Write;
use std::net::SocketAddr;
use std::process::ExitCode;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flx_i18n::{EnvelopeInput, LocaleCatalog, MessageKey, ResponseCode, ResponseEnvelope, params};
use flx_mesh::{
    LocalMeshRelay, PeerIdentity, RelayConfig, RelayPool, create_pairing_uri, parse_pairing_uri,
};
use serde_json::{Value, json};

use crate::args::PairCommands;
use crate::wait_for_shutdown_signal;

const MAX_RESUME_GRACE_SECS: u64 = 3600;

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Offline, zero-audit-plaintext handler for `flxctl pair create|inspect`.
pub(crate) fn handle_pair_cmd(
    action: &PairCommands,
    locale_override: Option<&str>,
) -> ResponseEnvelope {
    let catalog = LocaleCatalog::new();
    let loc_pref = locale_override.unwrap_or("system");
    let now = now_unix_secs();

    match action {
        PairCommands::Create { relay, ttl_secs } => {
            let identity = match PeerIdentity::generate() {
                Ok(id) => id,
                Err(err) => {
                    return pair_err(&catalog, loc_pref, "pair.create", &err.to_string());
                }
            };
            let (relay_url, auto_selected) = match relay.as_deref() {
                Some(r) if !r.is_empty() => (r.to_string(), false),
                _ => match RelayPool::with_defaults().select_pairing_relay_url() {
                    Some(r) => (r, true),
                    None => {
                        return pair_err(&catalog, loc_pref, "pair.create", "RelayPool is empty");
                    }
                },
            };
            match create_pairing_uri(&relay_url, &identity, *ttl_secs, now) {
                Ok(created) => ResponseEnvelope::build(
                    &catalog,
                    loc_pref,
                    EnvelopeInput {
                        ok: true,
                        code: ResponseCode::Ok,
                        step_id: Some("pair.create".to_string()),
                        retryable: false,
                        facts: json!({
                            "uri": created.uri,
                            "relay_url": created.relay_url,
                            "relay_auto_selected": auto_selected,
                            "pubkey_hex": created.pubkey_hex,
                            "pubkey_fingerprint": created.pubkey_fingerprint,
                            "token_fingerprint_sha256": created.token_fingerprint_hex,
                            "routing_tag": created.routing_tag_hex,
                            "expires_at": created.expires_at,
                            "ttl_secs": created.ttl_secs,
                            "zero_audit_plaintext": true,
                            "auth_domain_separated": true,
                        }),
                        message_key: MessageKey::StatusOffline,
                        params: params(&[("mode", "pair")]),
                        next_action_key: None,
                        next_action_params: BTreeMap::new(),
                        diagnostic: None,
                    },
                ),
                Err(err) => pair_err(&catalog, loc_pref, "pair.create", &err.to_string()),
            }
        }
        PairCommands::Inspect { uri } => match parse_pairing_uri(uri, now) {
            Ok(parsed) => ResponseEnvelope::build(
                &catalog,
                loc_pref,
                EnvelopeInput {
                    ok: true,
                    code: ResponseCode::Ok,
                    step_id: Some("pair.inspect".to_string()),
                    retryable: false,
                    facts: json!({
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
                    message_key: MessageKey::StatusOffline,
                    params: params(&[("mode", "pair")]),
                    next_action_key: None,
                    next_action_params: BTreeMap::new(),
                    diagnostic: None,
                },
            ),
            Err(err) => pair_err(&catalog, loc_pref, "pair.inspect", &err.to_string()),
        },
    }
}

/// Run the standalone zero-storage pure-ciphertext relay server with graceful SIGTERM exit.
pub(crate) async fn run_relay_cmd(
    listen: &str,
    resume_grace_secs: u64,
    as_json: bool,
    locale_override: Option<&str>,
) -> ExitCode {
    let catalog = LocaleCatalog::new();
    let loc_pref = locale_override.unwrap_or("system");

    if resume_grace_secs > MAX_RESUME_GRACE_SECS {
        let env = pair_err(
            &catalog,
            loc_pref,
            "relay.listen",
            "resume_grace_secs exceeds 3600s limit",
        );
        emit_single_line(&env, as_json);
        return ExitCode::from(2);
    }

    let addr = match listen.parse::<SocketAddr>() {
        Ok(sa) => sa,
        Err(err) => {
            let env = pair_err(
                &catalog,
                loc_pref,
                "relay.listen",
                &format!("invalid --listen address '{listen}': {err}"),
            );
            emit_single_line(&env, as_json);
            return ExitCode::from(2);
        }
    };

    let cfg = RelayConfig::new(addr, Duration::from_secs(resume_grace_secs));
    let relay = match LocalMeshRelay::start(cfg).await {
        Ok(r) => r,
        Err(err) => {
            let env = pair_err(
                &catalog,
                loc_pref,
                "relay.listen",
                &format!("relay startup failed: {err}"),
            );
            emit_single_line(&env, as_json);
            return ExitCode::from(2);
        }
    };

    let ready_env = ResponseEnvelope::build(
        &catalog,
        loc_pref,
        EnvelopeInput {
            ok: true,
            code: ResponseCode::Ok,
            step_id: Some("relay.listen".to_string()),
            retryable: false,
            facts: json!({
                "listen_addr": relay.listen_addr.to_string(),
                "resume_grace_secs": resume_grace_secs,
                "zero_disk_persistence": true,
                "plaintext_token_stored": false,
            }),
            message_key: MessageKey::StatusRunning,
            params: params(&[("mode", "relay")]),
            next_action_key: None,
            next_action_params: BTreeMap::new(),
            diagnostic: None,
        },
    );
    emit_single_line(&ready_env, as_json);

    wait_for_shutdown_signal().await;
    relay.shutdown_graceful().await;
    ExitCode::SUCCESS
}

fn pair_err(
    catalog: &LocaleCatalog,
    loc_pref: &str,
    step_id: &str,
    diag: &str,
) -> ResponseEnvelope {
    ResponseEnvelope::build(
        catalog,
        loc_pref,
        EnvelopeInput {
            ok: false,
            code: ResponseCode::InvalidArgument,
            step_id: Some(step_id.to_string()),
            retryable: false,
            facts: json!({ "valid": false }),
            message_key: MessageKey::ErrInvalidArgument,
            params: params(&[("field", step_id)]),
            next_action_key: None,
            next_action_params: BTreeMap::new(),
            diagnostic: Some(diag.to_string()),
        },
    )
}

fn emit_single_line(env: &ResponseEnvelope, as_json: bool) {
    if as_json {
        println!(
            "{}",
            serde_json::to_string(env).unwrap_or_else(|_| Value::Null.to_string())
        );
    } else if env.ok {
        let addr = env
            .facts
            .get("listen_addr")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        println!("flx relay listening on {addr} (zero-storage ciphertext mode)");
    } else {
        eprintln!(
            "{}",
            env.diagnostic.as_deref().unwrap_or(env.message.as_str())
        );
    }
    let _ = std::io::stdout().flush();
}
