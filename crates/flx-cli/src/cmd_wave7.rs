use std::io::Write;
use std::net::SocketAddr;
use std::process::ExitCode;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flx_core::cjson as json;
use flx_i18n::{LocaleCatalog, MessageKey, ResponseCode, ResponseEnvelope};
use flx_mesh::{
    MeshRelayServer, MeshRelayServerConfig, PeerIdentity, RelayPool, create_pairing_uri,
    parse_pairing_uri,
};
use serde_json::Value;
use tokio::sync::watch;

use crate::args::PairCommands;
use crate::offline::cli_build_env;
use crate::wait_for_shutdown_signal;

const MAX_RESUME_GRACE_SECS: u64 = 3600;
const MAX_RELAY_PEERS: usize = 65_536;
const MAX_IDLE_TIMEOUT_SECS: u64 = 86_400;
const RELAY_SHUTDOWN_TIMEOUT: Duration = Duration::from_millis(500);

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
                Ok(created) => cli_build_env(
                    &catalog,
                    loc_pref,
                    ResponseCode::Ok,
                    ("pair.create", MessageKey::StatusOffline),
                    json!({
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
                    &[("mode", "pair")],
                    None,
                ),
                Err(err) => pair_err(&catalog, loc_pref, "pair.create", &err.to_string()),
            }
        }
        PairCommands::Inspect { uri } => match parse_pairing_uri(uri, now) {
            Ok(parsed) => cli_build_env(
                &catalog,
                loc_pref,
                ResponseCode::Ok,
                ("pair.inspect", MessageKey::StatusOffline),
                json!({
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
                &[("mode", "pair")],
                None,
            ),
            Err(err) => pair_err(&catalog, loc_pref, "pair.inspect", &err.to_string()),
        },
    }
}

/// Run the standalone zero-storage pure-ciphertext relay server (`MeshRelayServer`)
/// with graceful SIGINT/SIGTERM exit via `watch::Sender<bool>` within 500ms.
pub(crate) async fn run_relay_cmd(
    listen: &str,
    max_peers: usize,
    idle_timeout_secs: u64,
    resume_grace_secs: u64,
    as_json: bool,
    locale_override: Option<&str>,
) -> ExitCode {
    let catalog = LocaleCatalog::new();
    let loc_pref = locale_override.unwrap_or("system");

    if max_peers == 0 || max_peers > MAX_RELAY_PEERS {
        let env = pair_err(
            &catalog,
            loc_pref,
            "relay.listen",
            "max_peers must be within 1..=65536",
        );
        emit_single_line(&env, as_json);
        return ExitCode::from(2);
    }

    if idle_timeout_secs == 0 || idle_timeout_secs > MAX_IDLE_TIMEOUT_SECS {
        let env = pair_err(
            &catalog,
            loc_pref,
            "relay.listen",
            "idle_timeout_secs must be within 1..=86400",
        );
        emit_single_line(&env, as_json);
        return ExitCode::from(2);
    }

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

    let mut cfg = MeshRelayServerConfig::loopback();
    cfg.listen_addr = addr;
    cfg.max_total_peers = max_peers;
    cfg.idle_timeout = Duration::from_secs(idle_timeout_secs);

    let (stop_tx, stop_rx) = watch::channel(false);
    let server = match MeshRelayServer::start(cfg, stop_rx).await {
        Ok(s) => s,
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

    let ready_env = cli_build_env(
        &catalog,
        loc_pref,
        ResponseCode::Ok,
        ("relay.listen", MessageKey::StatusRunning),
        json!({
            "listen_addr": server.listen_addr().to_string(),
            "engine": "mesh_relay_server",
            "region_id": server.region_id(),
            "max_peers": max_peers,
            "idle_timeout_secs": idle_timeout_secs,
            "resume_grace_secs": resume_grace_secs,
            "zero_disk_persistence": true,
            "plaintext_token_stored": false,
            "zero_plaintext_forwarding": true,
        }),
        &[("mode", "relay")],
        None,
    );
    emit_single_line(&ready_env, as_json);

    wait_for_shutdown_signal().await;
    let _ = stop_tx.send(true);
    let _ = tokio::time::timeout(RELAY_SHUTDOWN_TIMEOUT, server.join()).await;
    ExitCode::SUCCESS
}

#[cold]
#[inline(never)]
fn pair_err(
    catalog: &LocaleCatalog,
    loc_pref: &str,
    step_id: &str,
    diag: &str,
) -> ResponseEnvelope {
    cli_build_env(
        catalog,
        loc_pref,
        ResponseCode::InvalidArgument,
        (step_id, MessageKey::ErrInvalidArgument),
        json!({ "valid": false }),
        &[("field", step_id)],
        Some(diag.to_string()),
    )
}

fn emit_single_line(env: &ResponseEnvelope, as_json: bool) {
    if as_json {
        println!(
            "{}",
            flx_core::to_compact_json_string(env).unwrap_or_else(|_| Value::Null.to_string())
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
