mod args;
mod args_parse;
mod args_parse_brain;
mod args_parse_capture;
mod args_parse_config;
mod args_parse_conn;
mod args_parse_dns;
mod args_parse_feedback;
mod args_parse_roam;
mod args_parse_rules;
mod args_parse_stream;
mod args_parse_stream_w73;
mod args_parse_sub;
mod args_parse_sync;
mod args_parse_transfer;
mod args_parse_tunnel;
mod args_parse_wave74;
mod args_parse_wave81;
mod args_table;
mod cmd_feedback;
mod cmd_stream;
mod cmd_sync;
mod cmd_transfer;
mod cmd_wave7;
mod mcp;
mod mcp_schema;
mod offline;

use std::fs;
use std::future::Future;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::ExitCode;
use std::time::Duration;

use flx_core::cjson as json;
use flx_daemon::{DaemonClient, DaemonConfig, start_daemon};
use flx_i18n::{ResponseCode, ResponseEnvelope};
use serde_json::Value;

use crate::args::{Cli, Commands, SysproxyCommands};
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

    let code = rt.block_on(build_cli_future(cli));
    rt.shutdown_timeout(Duration::from_millis(500));
    code
}

#[inline(never)]
fn build_cli_future(cli: Cli) -> Pin<Box<dyn Future<Output = ExitCode>>> {
    let Cli {
        socket,
        token_file,
        token,
        locale,
        json,
        command,
    } = cli;
    match command {
        Commands::Daemon(d) => {
            Box::pin(async move { run_daemon_cmd(&socket, &token_file, *d).await })
        }
        Commands::Relay(r) => Box::pin(async move {
            cmd_wave7::run_relay_cmd(
                &r.listen,
                r.max_peers,
                r.idle_timeout_secs,
                r.resume_grace_secs,
                json,
                locale.as_deref(),
            )
            .await
        }),
        Commands::Mcp { confirm_ms } => Box::pin(async move {
            let tok = resolve_token(token.as_deref(), &token_file);
            match mcp::run_mcp_stdio(&socket, tok, locale, confirm_ms).await {
                Ok(()) => ExitCode::SUCCESS,
                Err(err) => {
                    eprintln!("mcp stdio error: {err}");
                    ExitCode::from(2)
                }
            }
        }),
        other => Box::pin(async move {
            let tok = resolve_token(token.as_deref(), &token_file).unwrap_or_default();
            let loc_copy = locale.clone();
            let client = DaemonClient::new(&socket, tok, locale);
            let env = execute_client_cmd(&client, other, loc_copy.as_deref()).await;
            emit_envelope(&env, json);
            envelope_exit_code(&env)
        }),
    }
}

#[inline(never)]
async fn run_daemon_cmd(socket: &str, token_file: &str, d: crate::args::DaemonArgs) -> ExitCode {
    let crate::args::DaemonArgs {
        profile,
        confirm_ms,
        mixed_listen,
        sysproxy,
        sysproxy_snapshot,
    } = d;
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

#[inline(never)]
async fn execute_client_cmd(
    client: &DaemonClient,
    cmd: Commands,
    locale: Option<&str>,
) -> ResponseEnvelope {
    match cmd {
        Commands::Feedback { action } => cmd_feedback::execute_feedback_cmd(client, *action).await,
        Commands::Sync(action) => cmd_sync::execute_sync_cmd(client, *action, locale).await,
        Commands::Stream(action) => cmd_stream::execute_stream_cmd(client, *action, locale).await,
        Commands::Transfer(action) => {
            cmd_transfer::execute_transfer_cmd(client, *action, locale).await
        }
        other => {
            let (method, params) = build_client_rpc(other);
            client.call(method, params).await
        }
    }
}

#[inline(never)]
fn build_client_rpc(cmd: Commands) -> (&'static str, Value) {
    match cmd {
        Commands::Status { .. } => ("status", json!({})),
        Commands::Protocols { .. } => ("protocols.list", json!({})),
        Commands::Import { source } => {
            let payload = if Path::new(&source).is_file() {
                fs::read_to_string(&source).unwrap_or(source)
            } else {
                source
            };
            (
                "nodes.import",
                json!({ "payload": payload, "actor_kind": "human", "actor_id": "cli" }),
            )
        }
        Commands::Sysproxy { action } => match action {
            SysproxyCommands::Status { .. } => ("sysproxy.status", json!({})),
            SysproxyCommands::Restore { .. } => (
                "sysproxy.restore",
                json!({
                    "actor_kind": "human",
                    "actor_id": "cli",
                    "reason": "cli sysproxy restore"
                }),
            ),
        },
        Commands::Rpc { method, params } => (method, params),
        Commands::Feedback { .. }
        | Commands::Sync(_)
        | Commands::Stream(_)
        | Commands::Transfer(_)
        | Commands::Daemon(_)
        | Commands::Mcp { .. }
        | Commands::Relay(_)
        | Commands::Pair { .. } => unreachable!(),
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
            flx_core::to_pretty_json_string(env).unwrap_or_else(|_| Value::Null.to_string())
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
        ResponseCode::DaemonUnreachable => ExitCode::from(3),
        ResponseCode::Unauthorized | ResponseCode::PinnedByAntiSelfLockout => ExitCode::from(4),
        ResponseCode::InvalidArgument
        | ResponseCode::NotFound
        | ResponseCode::Conflict
        | ResponseCode::InternalError => ExitCode::from(2),
    }
}
