use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use flx_core::{
    ControlPlane, LoadRecoveryMeta, Profile, backup_path_for, load_subscriptions_with_recovery,
    load_wifi_guard_with_recovery,
};
use thiserror::Error;
use tokio::sync::{Semaphore, watch};
use tokio::task::JoinHandle;

use crate::protocol::CapabilityToken;
use crate::runtime::DaemonRuntime;
use crate::runtime::audit_backup_recovery;
use crate::server_conn::handle_connection;
use crate::server_ipc_win::{bind_local_listener, is_windows_named_pipe_path};
use crate::server_uds::{
    UdsServerLimits, default_runtime_dir, is_transient_accept_error, path_inode_id,
    remove_path_if_matching_inode, verify_or_create_uds_parent,
};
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
        let runtime_dir = default_runtime_dir();
        #[cfg(windows)]
        let socket_path = crate::server_uds::default_socket_path();
        #[cfg(not(windows))]
        let socket_path = runtime_dir.join("flx.sock");
        Self {
            socket_path,
            token_file: runtime_dir.join("flx.token"),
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

/// Start the 0600 UDS JSON-RPC 2.0 daemon with capability token authentication
/// and default RSI #30 anti-Slowloris / concurrency limits.
pub async fn start_daemon(config: DaemonConfig) -> Result<DaemonHandle, DaemonError> {
    start_daemon_with_limits(config, UdsServerLimits::default()).await
}

/// Start the 0600 UDS JSON-RPC 2.0 daemon with explicit anti-Slowloris & concurrency limits.
pub async fn start_daemon_with_limits(
    config: DaemonConfig,
    limits: UdsServerLimits,
) -> Result<DaemonHandle, DaemonError> {
    start_daemon_inner(config, limits, None).await
}

/// Start the 0600 UDS daemon with an injected isolated `SysProxyDriver` (zero host OS mutation).
pub async fn start_daemon_with_sysproxy_driver(
    config: DaemonConfig,
    driver: Arc<dyn flx_capture::SysProxyDriver>,
) -> Result<DaemonHandle, DaemonError> {
    start_daemon_inner(config, UdsServerLimits::default(), Some(driver)).await
}

async fn start_daemon_inner(
    config: DaemonConfig,
    limits: UdsServerLimits,
    sysproxy_driver: Option<Arc<dyn flx_capture::SysProxyDriver>>,
) -> Result<DaemonHandle, DaemonError> {
    let is_win_pipe = cfg!(windows) && is_windows_named_pipe_path(&config.socket_path);
    let sock_parent = config
        .socket_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    if !is_win_pipe {
        verify_or_create_uds_parent(sock_parent)?;
    }
    let tok_parent = config
        .token_file
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    if is_win_pipe || tok_parent != sock_parent {
        verify_or_create_uds_parent(tok_parent)?;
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
        audit_backup_recovery(
            &cp,
            "profile.json",
            "profile_backup_recovered",
            &profile_meta,
            true,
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
            audit_backup_recovery(
                &cp,
                "rules.json",
                "rules_backup_recovered",
                &rules_meta,
                true,
            )
            .await;
        }
    }
    let runtime = DaemonRuntime::new(cp.clone());
    if config.confirm_window < Duration::from_secs(5) {
        runtime.iceberg.set_deadman_override_ms(
            u64::try_from(config.confirm_window.as_millis()).unwrap_or(250),
        );
    }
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
            audit_backup_recovery(
                &cp,
                "subscriptions.json",
                "subscriptions_backup_recovered",
                &subs_meta,
                false,
            )
            .await;
        }
        *runtime.subscriptions.write().await = subs;
        if let Ok(mut g) = runtime.subscriptions_path.lock() {
            *g = Some(subs_path);
        }
        let (wg, wg_meta) = load_wifi_guard_with_recovery(&wifi_path)?;
        if wg_meta.recovered_from_backup {
            audit_backup_recovery(
                &cp,
                "wifi-guard.json",
                "wifi_guard_backup_recovered",
                &wg_meta,
                false,
            )
            .await;
        }
        *runtime.wifi_guard.write().await = wg;
        if let Ok(mut g) = runtime.wifi_guard_path.lock() {
            *g = Some(wifi_path);
        }
        Box::pin(init_wave18_persistence(&runtime, base_dir)).await?;
        Box::pin(crate::v1_state::init_v1_persistence(&runtime, base_dir)).await?;
    }
    let state_parent = if is_win_pipe {
        config.token_file.parent()
    } else {
        config.socket_path.parent()
    };
    runtime.set_uds_socket_path(config.socket_path.clone());
    if let Some(parent) = state_parent
        && !parent.as_os_str().is_empty()
    {
        runtime.set_sysproxy_snapshot_path(parent.join("sysproxy-snapshot.json"));
        runtime
            .utun
            .set_snapshot_path(parent.join("utun-lease-snapshot.json"));
        runtime.transfer.set_sandbox_root(parent.join("transfers"));
        runtime.feedback.configure_base_dir(parent);
    }
    let evolve_base = config
        .profile_path
        .as_deref()
        .and_then(|p| p.parent())
        .filter(|p| !p.as_os_str().is_empty())
        .or(state_parent);
    crate::handlers_wave89b_auto_evolve::init_auto_evolve_persistence(&runtime, evolve_base)?;
    if let Some(driver) = sysproxy_driver {
        runtime.set_sysproxy_driver_override(driver);
    }
    Box::pin(runtime.audit_startup_sysproxy_recovery()).await;
    Box::pin(runtime.audit_startup_utun_recovery()).await;
    let mixed_listen_addr = if let Some(bind_addr) = config.mixed_listen_addr {
        Some(Box::pin(runtime.start_mixed_inbound(bind_addr)).await?)
    } else {
        None
    };

    let token = CapabilityToken::generate(config.token_ttl)?;
    write_restricted_file(&config.token_file, token.as_str())?;
    let token_inode_id = path_inode_id(&config.token_file);

    let (mut listener, sock_inode_id) = match bind_local_listener(&config.socket_path) {
        Ok(bound) => bound,
        Err(err) => {
            runtime.shutdown_mixed().await;
            remove_path_if_matching_inode(&config.token_file, token_inode_id);
            return Err(DaemonError::Io(err));
        }
    };

    let token_arc = Arc::new(token);
    let token_str = token_arc.as_str().to_string();
    let rt_clone = runtime.clone();
    let sock_cleanup = config.socket_path.clone();
    let token_cleanup = config.token_file.clone();
    let mut version_rx = cp.subscribe_state_version().await;
    let conn_sem = Arc::new(Semaphore::new(limits.max_connections.max(1)));

    let (shutdown_tx, mut shutdown_rx) = watch::channel(false);
    runtime.set_shutdown_tx(shutdown_tx.clone());
    rt_clone.tunnels.attach_daemon_shutdown(shutdown_rx.clone());
    let join = flx_core::spawn_boxed(async move {
        let mut accept_backoff_ms: u64 = 0;
        let mut sub_sched_interval = tokio::time::interval(Duration::from_secs(60));
        sub_sched_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        sub_sched_interval.tick().await;
        loop {
            tokio::select! {
                biased;
                _ = shutdown_rx.changed() => {
                    if *shutdown_rx.borrow() {
                        break;
                    }
                }
                _ = sub_sched_interval.tick() => {
                    let rt_sched = rt_clone.clone();
                    flx_core::spawn_boxed(async move {
                        crate::sub_scheduler::runner::run_background_due_refreshes(&rt_sched).await;
                    });
                }
                changed = version_rx.changed() => {
                    if changed.is_ok() {
                        let _ = rt_clone.reconcile_mixed_routing().await;
                    }
                }
                accepted = listener.accept() => {
                    match accepted {
                        Ok(stream) => {
                            accept_backoff_ms = 0;
                            let Ok(permit) = Arc::clone(&conn_sem).try_acquire_owned() else {
                                drop(stream);
                                continue;
                            };
                            let rt_req = rt_clone.clone();
                            let tok_req = Arc::clone(&token_arc);
                            let conn_shutdown = shutdown_rx.clone();
                            flx_core::spawn_boxed(async move {
                                let _ = handle_connection(
                                    stream,
                                    rt_req,
                                    tok_req,
                                    conn_shutdown,
                                    limits,
                                    permit,
                                )
                                .await;
                            });
                        }
                        Err(err) if is_transient_accept_error(&err) => {
                            accept_backoff_ms = if accept_backoff_ms == 0 {
                                10
                            } else {
                                (accept_backoff_ms * 2).min(500)
                            };
                            tokio::select! {
                                biased;
                                _ = shutdown_rx.changed() => {
                                    if *shutdown_rx.borrow() {
                                        break;
                                    }
                                }
                                _ = tokio::time::sleep(Duration::from_millis(accept_backoff_ms)) => {}
                            }
                        }
                        Err(_) => break,
                    }
                }
            }
        }
        drop(listener);
        let _ = rt_clone.utun.rollback();
        let _ = rt_clone.restore_sysproxy();
        let _ = rt_clone.dns.flush_cache();
        rt_clone.shutdown_capture_proxy().await;
        rt_clone.shutdown_mixed().await;
        rt_clone.tunnels.shutdown_all().await;
        rt_clone.conn_tracker.close_all();
        rt_clone.transfer.shutdown().await;
        rt_clone.transfer_pipe.shutdown().await;
        let _ = rt_clone.cp.shutdown_isolated_proxies().await;
        remove_path_if_matching_inode(&sock_cleanup, sock_inode_id);
        remove_path_if_matching_inode(&token_cleanup, token_inode_id);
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
    flx_core::config::persistence::write_atomic_file_no_backup(path, content.as_bytes()).map_err(
        |err| match err {
            flx_core::ConfigError::Io(io_err) => io_err,
            other => std::io::Error::other(other.to_string()),
        },
    )
}
