use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::net::SocketAddr;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use flx_core::{
    Actor, ControlPlane, LoadRecoveryMeta, PlaneContext, Profile, backup_path_for,
    load_subscriptions_with_recovery, load_wifi_guard_with_recovery,
};
use flx_i18n::{EnvelopeInput, MessageKey, ResponseCode, ResponseEnvelope};
use serde_json::{Value, json};
use thiserror::Error;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::handlers::dispatch_rpc_with_runtime;
use crate::protocol::{CapabilityToken, RpcRequest, RpcResponse};
use crate::runtime::DaemonRuntime;
use crate::wave18_state::init_wave18_persistence;

#[derive(Debug, Error)]
pub enum DaemonError {
    #[error("daemon I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("profile load error: {0}")]
    Profile(#[from] flx_core::ConfigError),
}

/// Configuration for launching the local Unix Domain Socket control plane.
#[derive(Debug, Clone)]
pub struct DaemonConfig {
    pub socket_path: PathBuf,
    pub token_file: PathBuf,
    pub profile_path: Option<PathBuf>,
    pub confirm_window: Duration,
    pub token_ttl: Duration,
    /// Optional single-port Mixed inbound bind address (e.g. `127.0.0.1:0` or `127.0.0.1:7890`).
    pub mixed_listen_addr: Option<SocketAddr>,
}

impl Default for DaemonConfig {
    fn default() -> Self {
        Self {
            socket_path: PathBuf::from("/tmp/flx.sock"),
            token_file: PathBuf::from("/tmp/flx.token"),
            profile_path: None,
            confirm_window: Duration::from_secs(10),
            token_ttl: Duration::from_secs(24 * 3600),
            mixed_listen_addr: None,
        }
    }
}

/// Live handle to a running UDS daemon.
#[derive(Debug)]
pub struct DaemonHandle {
    pub socket_path: PathBuf,
    pub token_file: PathBuf,
    pub token: String,
    pub control_plane: ControlPlane,
    pub runtime: DaemonRuntime,
    pub mixed_listen_addr: Option<SocketAddr>,
    shutdown_tx: Option<watch::Sender<bool>>,
    join: JoinHandle<()>,
}

impl DaemonHandle {
    /// Gracefully stop the daemon, close all isolated proxies, and remove socket/token files.
    pub async fn shutdown(mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(true);
        }
        let _ = self.join.await;
    }
}

/// Start the 0600 UDS JSON-RPC 2.0 daemon with capability token authentication.
pub async fn start_daemon(config: DaemonConfig) -> Result<DaemonHandle, DaemonError> {
    if let Some(parent) = config.socket_path.parent() {
        fs::create_dir_all(parent)?;
    }
    if let Some(parent) = config.token_file.parent() {
        fs::create_dir_all(parent)?;
    }
    if config.socket_path.exists() {
        let _ = fs::remove_file(&config.socket_path);
    }

    let (profile, profile_meta) = match &config.profile_path {
        Some(path)
            if flx_core::config::path_exists_nofollow(path)
                || flx_core::config::path_exists_nofollow(&backup_path_for(path)) =>
        {
            Profile::load_from_file_with_recovery(path)?
        }
        _ => (Profile::default(), LoadRecoveryMeta::default()),
    };
    let cp = ControlPlane::new(profile, config.confirm_window);
    if profile_meta.recovered_from_backup {
        let detail = format!(
            "file=profile.json,sanitized_fields={},primary_error={}",
            profile_meta.sanitized_fields,
            profile_meta.primary_error.as_deref().unwrap_or("unknown")
        );
        eprintln!("[flx-daemon] RSI #09 recovered profile.json from .bak ({detail})");
        let _ = cp
            .record_audited_mutation(
                &Actor::Human("system".to_string()),
                "profile_backup_recovered",
                "profile.json recovered from .bak",
                detail,
                &PlaneContext::default(),
            )
            .await;
    }
    if let Some(path) = config.profile_path.clone() {
        let rules_path = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| p.join("rules.json"))
            .unwrap_or_else(|| PathBuf::from("rules.json"));
        cp.set_profile_path(path).await;
        // P2-3 + RSI #09: Surface corrupt/unreadable rules.json, or explicitly audit .bak recovery.
        let (_count, rules_meta) =
            cp.set_rules_path_with_recovery(rules_path)
                .await
                .map_err(|e| {
                    let detail = e.diagnostic.clone().unwrap_or_else(|| e.to_string());
                    DaemonError::Profile(flx_core::ConfigError::ParseError(format!(
                        "failed to load rules.json: {detail}"
                    )))
                })?;
        if rules_meta.recovered_from_backup {
            let detail = format!(
                "file=rules.json,sanitized_fields={},primary_error={}",
                rules_meta.sanitized_fields,
                rules_meta.primary_error.as_deref().unwrap_or("unknown")
            );
            eprintln!("[flx-daemon] RSI #09 recovered rules.json from .bak ({detail})");
            let _ = cp
                .record_audited_mutation(
                    &Actor::Human("system".to_string()),
                    "rules_backup_recovered",
                    "rules.json recovered from .bak",
                    detail,
                    &PlaneContext::default(),
                )
                .await;
        }
    }
    let runtime = DaemonRuntime::new(cp.clone());
    if let Some(ref profile_path) = config.profile_path {
        let base_dir = profile_path.parent().filter(|p| !p.as_os_str().is_empty());
        let subs_path = base_dir
            .map(|p| p.join("subscriptions.json"))
            .unwrap_or_else(|| PathBuf::from("subscriptions.json"));
        let wifi_path = base_dir
            .map(|p| p.join("wifi-guard.json"))
            .unwrap_or_else(|| PathBuf::from("wifi-guard.json"));
        let (subs, subs_meta) = load_subscriptions_with_recovery(&subs_path)?;
        if subs_meta.recovered_from_backup {
            let detail = format!(
                "file=subscriptions.json,sanitized_fields={}",
                subs_meta.sanitized_fields
            );
            let _ = cp
                .record_audited_mutation(
                    &Actor::Human("system".to_string()),
                    "subscriptions_backup_recovered",
                    "subscriptions.json recovered from .bak",
                    detail,
                    &PlaneContext::default(),
                )
                .await;
        }
        *runtime.subscriptions.write().await = subs;
        if let Ok(mut g) = runtime.subscriptions_path.lock() {
            *g = Some(subs_path);
        }
        let (wg, wg_meta) = load_wifi_guard_with_recovery(&wifi_path)?;
        if wg_meta.recovered_from_backup {
            let detail = format!(
                "file=wifi-guard.json,sanitized_fields={}",
                wg_meta.sanitized_fields
            );
            let _ = cp
                .record_audited_mutation(
                    &Actor::Human("system".to_string()),
                    "wifi_guard_backup_recovered",
                    "wifi-guard.json recovered from .bak",
                    detail,
                    &PlaneContext::default(),
                )
                .await;
        }
        *runtime.wifi_guard.write().await = wg;
        if let Ok(mut g) = runtime.wifi_guard_path.lock() {
            *g = Some(wifi_path);
        }
        init_wave18_persistence(&runtime, base_dir).await?;
    }
    if let Some(parent) = config.socket_path.parent()
        && !parent.as_os_str().is_empty()
    {
        runtime.set_sysproxy_snapshot_path(parent.join("sysproxy-snapshot.json"));
        runtime.transfer.set_sandbox_root(parent.join("transfers"));
    }
    let mixed_listen_addr = if let Some(bind_addr) = config.mixed_listen_addr {
        Some(runtime.start_mixed_inbound(bind_addr).await?)
    } else {
        None
    };

    let token = CapabilityToken::generate(config.token_ttl)?;
    write_restricted_file(&config.token_file, token.as_str())?;

    let listener = UnixListener::bind(&config.socket_path)?;
    fs::set_permissions(&config.socket_path, fs::Permissions::from_mode(0o600))?;

    let token_arc = Arc::new(token);
    let token_str = token_arc.as_str().to_string();
    let rt_clone = runtime.clone();
    let sock_cleanup = config.socket_path.clone();
    let token_cleanup = config.token_file.clone();
    let mut version_rx = cp.subscribe_state_version().await;

    let (shutdown_tx, mut shutdown_rx) = watch::channel(false);
    let join = tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = shutdown_rx.changed() => {
                    if *shutdown_rx.borrow() {
                        break;
                    }
                }
                changed = version_rx.changed() => {
                    if changed.is_ok() {
                        let _ = rt_clone.reconcile_mixed_routing().await;
                    }
                }
                accepted = listener.accept() => {
                    match accepted {
                        Ok((stream, _)) => {
                            let rt_req = rt_clone.clone();
                            let tok_req = Arc::clone(&token_arc);
                            let conn_shutdown = shutdown_rx.clone();
                            tokio::spawn(async move {
                                let _ = handle_connection(stream, rt_req, tok_req, conn_shutdown).await;
                            });
                        }
                        Err(_) => break,
                    }
                }
            }
        }
        drop(listener);
        let _ = rt_clone.restore_sysproxy();
        rt_clone.shutdown_mixed().await;
        rt_clone.transfer.shutdown().await;
        let _ = rt_clone.cp.shutdown_isolated_proxies().await;
        let _ = fs::remove_file(&sock_cleanup);
        let _ = fs::remove_file(&token_cleanup);
    });

    Ok(DaemonHandle {
        socket_path: config.socket_path,
        token_file: config.token_file,
        token: token_str,
        control_plane: cp,
        runtime,
        mixed_listen_addr,
        shutdown_tx: Some(shutdown_tx),
        join,
    })
}

fn write_restricted_file(path: &Path, content: &str) -> std::io::Result<()> {
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    file.set_permissions(fs::Permissions::from_mode(0o600))?;
    file.write_all(content.as_bytes())?;
    file.sync_all()?;
    Ok(())
}

async fn handle_connection(
    stream: UnixStream,
    rt: DaemonRuntime,
    token: Arc<CapabilityToken>,
    mut shutdown_rx: watch::Receiver<bool>,
) -> std::io::Result<()> {
    let (reader, mut writer) = stream.into_split();
    let mut lines = BufReader::new(reader).lines();

    loop {
        if *shutdown_rx.borrow() {
            break;
        }
        let line = tokio::select! {
            _ = shutdown_rx.changed() => {
                if *shutdown_rx.borrow() {
                    break;
                }
                continue;
            }
            res = lines.next_line() => match res? {
                Some(line) => line,
                None => break,
            }
        };
        if line.trim().is_empty() {
            continue;
        }
        let response = match flx_core::parse_strict_json_bytes::<RpcRequest>(line.as_bytes()) {
            Ok(req) => {
                let id = req.id.clone();
                if !token.verify(req.token.as_deref()) {
                    let catalog = rt.cp.catalog().await;
                    let locale = req.locale.as_deref().unwrap_or("system");
                    let env = ResponseEnvelope::build(
                        &catalog,
                        locale,
                        EnvelopeInput {
                            ok: false,
                            code: ResponseCode::Unauthorized,
                            step_id: Some("auth".to_string()),
                            retryable: false,
                            facts: json!({}),
                            message_key: MessageKey::ErrUnauthorized,
                            params: BTreeMap::new(),
                            next_action_key: Some(MessageKey::NextCheckToken),
                            next_action_params: BTreeMap::new(),
                            diagnostic: Some("invalid or expired capability token".to_string()),
                        },
                    );
                    RpcResponse::from_envelope(id, env)
                } else {
                    let env = dispatch_rpc_with_runtime(&rt, &req).await;
                    RpcResponse::from_envelope(id, env)
                }
            }
            Err(err) => {
                let catalog = rt.cp.catalog().await;
                let env = ResponseEnvelope::build(
                    &catalog,
                    "en",
                    EnvelopeInput {
                        ok: false,
                        code: ResponseCode::InvalidArgument,
                        step_id: Some("rpc.parse".to_string()),
                        retryable: false,
                        facts: json!({}),
                        message_key: MessageKey::ErrInvalidArgument,
                        params: flx_i18n::params(&[("field", "jsonrpc")]),
                        next_action_key: Some(MessageKey::NextVerifyInputs),
                        next_action_params: BTreeMap::new(),
                        diagnostic: Some(err.to_string()),
                    },
                );
                RpcResponse::from_envelope(Value::Null, env)
            }
        };

        let mut encoded = serde_json::to_string(&response)?;
        encoded.push('\n');
        writer.write_all(encoded.as_bytes()).await?;
        writer.flush().await?;
    }
    Ok(())
}
