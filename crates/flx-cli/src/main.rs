mod args;
mod args_parse;
mod args_parse_feedback;
mod args_parse_sub;
mod cmd_feedback;
mod cmd_wave5;
mod cmd_wave7;
mod mcp;
mod mcp_schema;
mod offline;

use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use flx_daemon::{DaemonClient, DaemonConfig, start_daemon};
use flx_i18n::{ResponseCode, ResponseEnvelope};
use serde_json::{Value, json};

use crate::args::{Cli, Commands, IsolatedProxyCommands, LeaseCommands};
use crate::cmd_wave5::*;
use crate::offline::try_handle_offline_cmd;

/// Exit codes:
/// - `0`: success
/// - `2`: invalid arguments / validation failure
/// - `3`: daemon unreachable
/// - `4`: authentication or safety guardrail rejection
fn main() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(c) => c,
        Err(err) => {
            let code = if err.use_stderr() { 2 } else { 0 };
            let _ = err.print();
            return ExitCode::from(code);
        }
    };

    // Fast synchronous paths (zero Tokio threadpool cold-start overhead!)
    if let Some(env) = try_handle_offline_cmd(&cli.command, cli.locale.as_deref()) {
        emit_envelope(&env, cli.json);
        return envelope_exit_code(&env);
    }

    let rt = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(err) => {
            eprintln!("failed to initialize runtime: {err}");
            return ExitCode::from(2);
        }
    };

    let code = rt.block_on(async move { run_async(cli).await });
    rt.shutdown_timeout(Duration::from_millis(500));
    code
}

async fn run_async(cli: Cli) -> ExitCode {
    match cli.command {
        Commands::Daemon {
            profile,
            confirm_ms,
            mixed_listen,
            sysproxy,
            sysproxy_snapshot,
        } => {
            run_daemon_cmd(
                &cli.socket,
                &cli.token_file,
                profile,
                confirm_ms,
                mixed_listen,
                sysproxy,
                sysproxy_snapshot,
            )
            .await
        }
        Commands::Relay {
            listen,
            max_peers,
            idle_timeout_secs,
            resume_grace_secs,
        } => {
            cmd_wave7::run_relay_cmd(
                &listen,
                max_peers,
                idle_timeout_secs,
                resume_grace_secs,
                cli.json,
                cli.locale.as_deref(),
            )
            .await
        }
        Commands::Mcp { confirm_ms } => {
            let tok = resolve_token(cli.token.as_deref(), &cli.token_file);
            match mcp::run_mcp_stdio(&cli.socket, tok, cli.locale, confirm_ms).await {
                Ok(()) => ExitCode::SUCCESS,
                Err(err) => {
                    eprintln!("mcp stdio error: {err}");
                    ExitCode::from(2)
                }
            }
        }
        other => {
            let token = resolve_token(cli.token.as_deref(), &cli.token_file).unwrap_or_default();
            let client = DaemonClient::new(&cli.socket, token, cli.locale.clone());
            let env = execute_client_cmd(&client, other).await;
            emit_envelope(&env, cli.json);
            envelope_exit_code(&env)
        }
    }
}

async fn run_daemon_cmd(
    socket: &str,
    token_file: &str,
    profile: Option<String>,
    confirm_ms: u64,
    mixed_listen: Option<String>,
    sysproxy: bool,
    sysproxy_snapshot: Option<String>,
) -> ExitCode {
    let mixed_listen_addr = match mixed_listen {
        Some(raw) => match raw.parse::<SocketAddr>() {
            Ok(sa) if sa.ip().is_loopback() => Some(sa),
            Ok(sa) => {
                eprintln!(
                    "refusing non-loopback --mixed-listen address '{sa}': only loopback binds (127.0.0.1 / ::1) are permitted"
                );
                return ExitCode::from(2);
            }
            Err(err) => {
                eprintln!("invalid --mixed-listen address '{raw}': {err}");
                return ExitCode::from(2);
            }
        },
        None => None,
    };
    let config = DaemonConfig {
        socket_path: PathBuf::from(socket),
        token_file: PathBuf::from(token_file),
        profile_path: profile.map(PathBuf::from),
        confirm_window: Duration::from_millis(confirm_ms),
        token_ttl: Duration::from_secs(24 * 3600),
        mixed_listen_addr,
    };
    let handle = match start_daemon(config).await {
        Ok(h) => h,
        Err(err) => {
            eprintln!("daemon startup failed: {err}");
            return ExitCode::from(2);
        }
    };
    if let Some(snap_path) = sysproxy_snapshot {
        handle
            .runtime
            .set_sysproxy_snapshot_path(PathBuf::from(snap_path));
    }
    if sysproxy {
        let Some(listen) = handle.mixed_listen_addr else {
            eprintln!("--sysproxy requires --mixed-listen to be set");
            handle.shutdown().await;
            return ExitCode::from(2);
        };
        if let Err(err) = handle.runtime.enable_os_sysproxy(listen, None) {
            eprintln!("failed to enable OS system proxy: {err}");
            handle.shutdown().await;
            return ExitCode::from(2);
        }
    }

    wait_for_shutdown_signal().await;
    handle.shutdown().await;
    ExitCode::SUCCESS
}

#[cfg(unix)]
pub(crate) async fn wait_for_shutdown_signal() {
    use tokio::signal::unix::{SignalKind, signal};
    let mut sigterm = signal(SignalKind::terminate()).ok();
    let ctrl_c = tokio::signal::ctrl_c();
    match sigterm.as_mut() {
        Some(term) => {
            tokio::select! {
                _ = ctrl_c => {}
                _ = term.recv() => {}
            }
        }
        None => {
            let _ = ctrl_c.await;
        }
    }
}

#[cfg(not(unix))]
pub(crate) async fn wait_for_shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
}

async fn execute_client_cmd(client: &DaemonClient, cmd: Commands) -> ResponseEnvelope {
    match cmd {
        Commands::Status { .. } => client.call("status", json!({})).await,
        Commands::Nodes => client.call("nodes.list", json!({})).await,
        Commands::Import { source } => {
            let payload = if Path::new(&source).is_file() {
                fs::read_to_string(&source).unwrap_or(source)
            } else {
                source
            };
            client
                .call(
                    "nodes.import",
                    json!({ "payload": payload, "actor_kind": "human", "actor_id": "cli" }),
                )
                .await
        }
        Commands::Diagnose { url, timeout_ms } => {
            client
                .call("diagnose", json!({ "url": url, "timeout_ms": timeout_ms }))
                .await
        }
        Commands::Mode {
            mode,
            actor,
            reason,
        } => {
            client
                .call(
                    "mode.set",
                    json!({ "mode": mode, "actor_kind": actor, "actor_id": "cli", "reason": reason }),
                )
                .await
        }
        Commands::Confirm { tx_id, actor } => {
            client
                .call(
                    "tx.confirm",
                    json!({ "tx_id": tx_id, "actor_kind": actor, "actor_id": "cli" }),
                )
                .await
        }
        Commands::Rollback {
            snapshot_id,
            reason,
        } => {
            client
                .call(
                    "rollback",
                    json!({ "snapshot_id": snapshot_id, "actor_kind": "human", "actor_id": "cli", "reason": reason }),
                )
                .await
        }
        Commands::Lease { action } => match action {
            LeaseCommands::List => client.call("lease.list", json!({})).await,
            LeaseCommands::Revoke { lease_id } => {
                client
                    .call(
                        "lease.revoke",
                        json!({ "lease_id": lease_id, "actor_kind": "human", "actor_id": "cli" }),
                    )
                    .await
            }
        },
        Commands::IsolatedProxy { action } => match action {
            IsolatedProxyCommands::Create {
                outbound,
                ttl,
                reason,
                actor,
            } => {
                client
                    .call(
                        "isolated_proxy.create",
                        json!({
                            "outbound": outbound,
                            "ttl_secs": ttl,
                            "reason": reason,
                            "actor_kind": actor,
                            "actor_id": "cli"
                        }),
                    )
                    .await
            }
            IsolatedProxyCommands::List => client.call("isolated_proxy.list", json!({})).await,
            IsolatedProxyCommands::Revoke { proxy_id } => {
                client
                    .call(
                        "isolated_proxy.revoke",
                        json!({ "proxy_id": proxy_id, "actor_kind": "human", "actor_id": "cli" }),
                    )
                    .await
            }
        },
        Commands::Audit => client.call("audit.list", json!({})).await,
        Commands::Theme { value } => {
            client
                .call(
                    "preferences.set",
                    json!({ "theme": value, "actor_kind": "human", "actor_id": "cli" }),
                )
                .await
        }
        Commands::Locale { value } => {
            client
                .call(
                    "preferences.set",
                    json!({ "locale": value, "actor_kind": "human", "actor_id": "cli" }),
                )
                .await
        }
        Commands::Protocols { .. } => client.call("protocols.list", json!({})).await,
        Commands::Ewma { probe } => {
            let method = if probe { "ewma.probe" } else { "ewma.status" };
            client.call(method, json!({})).await
        }
        Commands::Inbound => client.call("inbound.status", json!({})).await,
        Commands::Killswitch { armed, healthy } => {
            if armed.is_some() || healthy.is_some() {
                client
                    .call(
                        "killswitch.set",
                        json!({ "armed": armed, "tunnel_healthy": healthy }),
                    )
                    .await
            } else {
                client.call("killswitch.status", json!({})).await
            }
        }
        Commands::Scene { ssid, interface } => {
            if ssid.is_some() || interface.is_some() {
                client
                    .call(
                        "scene.evaluate",
                        json!({ "ssid": ssid, "interface": interface, "apply": true }),
                    )
                    .await
            } else {
                client.call("scene.status", json!({})).await
            }
        }
        Commands::Heal {
            target,
            timeout_ms,
            min_kbps,
        } => execute_heal_cmd(client, target, timeout_ms, min_kbps).await,
        Commands::Mesh { action } => execute_mesh_cmd(client, action).await,
        Commands::Intent { action } => execute_intent_cmd(client, action).await,
        Commands::Sysproxy { action } => execute_sysproxy_cmd(client, action).await,
        Commands::Liquid { action } => execute_liquid_cmd(client, action).await,
        Commands::Feedback { action } => cmd_feedback::execute_feedback_cmd(client, action).await,
        Commands::Daemon { .. } | Commands::Mcp { .. } | Commands::Relay { .. } | Commands::Pair { .. } => unreachable!(),
    }
}

fn resolve_token(explicit: Option<&str>, token_file: &str) -> Option<String> {
    if let Some(t) = explicit {
        return Some(t.trim().to_string());
    }
    fs::read_to_string(token_file)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn emit_envelope(env: &ResponseEnvelope, as_json: bool) {
    if as_json {
        println!(
            "{}",
            serde_json::to_string_pretty(env).unwrap_or_else(|_| Value::Null.to_string())
        );
    } else {
        println!("{}", env.message);
        if let Some(ref next) = env.next_action {
            println!("{next}");
        }
    }
}

fn envelope_exit_code(env: &ResponseEnvelope) -> ExitCode {
    match env.code {
        ResponseCode::Ok | ResponseCode::ApprovalRequired | ResponseCode::RollbackTriggered => {
            ExitCode::SUCCESS
        }
        ResponseCode::InvalidArgument | ResponseCode::NotFound | ResponseCode::Conflict => {
            ExitCode::from(2)
        }
        ResponseCode::DaemonUnreachable => ExitCode::from(3),
        ResponseCode::Unauthorized | ResponseCode::PinnedByAntiSelfLockout => ExitCode::from(4),
        ResponseCode::InternalError => ExitCode::from(2),
    }
}
