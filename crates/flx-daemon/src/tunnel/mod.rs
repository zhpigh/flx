//! Generic transparent TCP forwarding pipe engine (`flx-link-core` Wave 55 / Wave 71 / Wave 72B).
//!
//! Pure byte-stream transport only (`tokio::io::copy_bidirectional`, zero L7 protocol parsing,
//! zero `unsafe`). Strictly binds `127.0.0.1:0`, enforces SSRF / multi-hop / circle /
//! `StrictHold` / TTL / `max_idle_secs` / `MAX_TUNNELS` limits, enables kernel `SO_KEEPALIVE`
//! when `keepalive_secs` is configured (default `30s` for `database_long_lived`), forwards real
//! chained traffic through `via_hops`, supports fresh-handle `reuse_key` deduplication, and tears
//! down all listeners and active connections on `close`, TTL/idle expiration, or daemon `shutdown_rx`.

pub(crate) mod chain;
mod chain_wire;
pub mod dial;
pub mod guard;
pub mod hops;
mod pipe;
pub(crate) mod rpc_parse;
mod state;
pub mod types;

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use flx_core::{GuardrailError, VecMap};
use tokio::sync::{RwLock, watch};

use crate::runtime::DaemonRuntime;
use crate::tunnel::chain::bind_loopback_listener;
use crate::tunnel::dial::validate_tunnel_route;
use crate::tunnel::guard::validate_tunnel_target;
use crate::tunnel::hops::{
    resolve_keepalive_secs, resolve_max_idle_secs_with_min, validate_reuse_key,
    validate_tunnel_hops,
};
use crate::tunnel::pipe::{TunnelLoopArgs, spawn_tunnel_loop};
pub(crate) use crate::tunnel::state::{
    ActiveTunnelEntry, PreparedTunnelOpen, TunnelStats, collect_stale_entries,
    refresh_entries_after_roam, stop_and_join_entries, take_circle_entries, try_reuse_existing,
    unix_now_ms,
};

pub use hops::{
    DEFAULT_DB_KEEPALIVE_SECS, DEFAULT_DB_MAX_IDLE_SECS, HopProtocol, MAX_TUNNEL_HOPS,
    MAX_TUNNEL_KEEPALIVE_SECS, MAX_TUNNEL_MAX_IDLE_SECS, MIN_TUNNEL_KEEPALIVE_SECS,
    MIN_TUNNEL_MAX_IDLE_SECS, ValidatedHop,
};
pub use types::{
    DEFAULT_TUNNEL_TTL_SECS, MAX_CONNS_PER_TUNNEL, MAX_TUNNEL_TTL_SECS, MAX_TUNNELS, TunnelInfo,
    TunnelOpenRequest, TunnelVia,
};

/// Manages active local `127.0.0.1:0` transparent TCP forwarding pipes.
#[derive(Debug)]
pub struct TunnelManager {
    entries: Arc<RwLock<VecMap<String, ActiveTunnelEntry>>>,
    seq: AtomicUsize,
    allow_loopback: AtomicBool,
    allow_loopback_hops: AtomicBool,
    min_max_idle_secs: AtomicU64,
    idle_reaped: Arc<AtomicU64>,
    daemon_shutdown_rx: Mutex<Option<watch::Receiver<bool>>>,
}

impl Default for TunnelManager {
    fn default() -> Self {
        Self {
            entries: Arc::new(RwLock::new(VecMap::new())),
            seq: AtomicUsize::new(0),
            allow_loopback: AtomicBool::new(false),
            allow_loopback_hops: AtomicBool::new(false),
            min_max_idle_secs: AtomicU64::new(MIN_TUNNEL_MAX_IDLE_SECS),
            idle_reaped: Arc::new(AtomicU64::new(0)),
            daemon_shutdown_rx: Mutex::new(None),
        }
    }
}

impl TunnelManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Test-only switch allowing loopback targets (`127.0.0.1` / `::1` / `localhost`).
    /// Never exposed via RPC parameters.
    pub fn set_allow_loopback_for_test(&self, allow: bool) {
        self.allow_loopback.store(allow, Ordering::Relaxed);
    }

    pub fn allow_loopback(&self) -> bool {
        self.allow_loopback.load(Ordering::Relaxed)
    }

    /// Test-only switch allowing loopback intermediate hops in `via_hops` ONLY for explicit
    /// multi-hop forwarding integration tests. Never exposed via RPC parameters.
    pub fn set_allow_loopback_hops_for_test(&self, allow: bool) {
        self.allow_loopback_hops.store(allow, Ordering::Relaxed);
    }

    pub fn allow_loopback_hops(&self) -> bool {
        self.allow_loopback_hops.load(Ordering::Relaxed)
    }

    /// Test-only lower bound override for `max_idle_secs` (`1..=MIN_TUNNEL_MAX_IDLE_SECS`).
    /// Production always enforces `MIN_TUNNEL_MAX_IDLE_SECS` (30s). Never exposed via RPC.
    pub fn set_min_max_idle_secs_for_test(&self, secs: u64) {
        self.min_max_idle_secs
            .store(secs.clamp(1, MIN_TUNNEL_MAX_IDLE_SECS), Ordering::Relaxed);
    }

    pub fn min_max_idle_secs(&self) -> u64 {
        self.min_max_idle_secs.load(Ordering::Relaxed)
    }

    /// Total number of tunnels automatically closed and reclaimed due to `max_idle_secs` expiry.
    pub fn idle_reaped_count(&self) -> u64 {
        self.idle_reaped.load(Ordering::Relaxed)
    }

    /// Attach the daemon's global shutdown watch receiver so every tunnel exits immediately
    /// when the daemon stops.
    pub fn attach_daemon_shutdown(&self, rx: watch::Receiver<bool>) {
        if let Ok(mut guard) = self.daemon_shutdown_rx.lock() {
            *guard = Some(rx);
        }
    }

    /// Synchronously reap any TTL-expired, idle-expired, or dead-listener tunnels.
    pub async fn reap_stale(&self) -> usize {
        let now_ms = unix_now_ms();
        let (stale, idle_count) = {
            let mut guard = self.entries.write().await;
            collect_stale_entries(&mut guard, now_ms)
        };
        if idle_count > 0 {
            self.idle_reaped.fetch_add(idle_count, Ordering::Relaxed);
        }
        let count = stale.len();
        stop_and_join_entries(stale).await;
        count
    }

    /// Open (or reuse via `reuse_key`) a transparent TCP tunnel bound strictly to `127.0.0.1:0`.
    pub async fn open(
        &self,
        rt: &DaemonRuntime,
        req: TunnelOpenRequest,
    ) -> Result<TunnelInfo, GuardrailError> {
        if req.ttl_secs == 0 || req.ttl_secs > MAX_TUNNEL_TTL_SECS {
            return Err(GuardrailError::invalid_argument(
                "ttl_secs",
                &format!("ttl_secs must be 1..={MAX_TUNNEL_TTL_SECS}"),
            ));
        }
        let keepalive_secs = resolve_keepalive_secs(req.keepalive_secs, req.qos_class)?;
        let max_idle_secs = resolve_max_idle_secs_with_min(
            req.max_idle_secs,
            req.qos_class,
            self.min_max_idle_secs(),
        )?;
        let reuse_key = match req.reuse_key.as_deref() {
            Some(raw) => Some(validate_reuse_key(raw)?),
            None => None,
        };
        let allow_loopback = self.allow_loopback();
        let allow_loopback_hops = self.allow_loopback_hops();
        let validated = validate_tunnel_target(
            rt,
            &req.target_host,
            req.target_port,
            &req.via,
            allow_loopback,
        )
        .await?;
        let (validated_hops, hop_labels) =
            validate_tunnel_hops(rt, &req.via_hops, &validated, &req.via, allow_loopback_hops)
                .await?;
        validate_tunnel_route(rt, &req.via, &validated).await?;

        let _ = self.reap_stale().await;

        let via_label = req.via.label();
        {
            let mut guard = self.entries.write().await;
            if let Some(ref rk) = reuse_key
                && let Some(info) =
                    try_reuse_existing(&mut guard, rk, &req, &via_label, &hop_labels)?
            {
                return Ok(info);
            }
            if guard.len() >= MAX_TUNNELS {
                return Err(GuardrailError::conflict(&format!(
                    "maximum active tunnels ({MAX_TUNNELS}) reached"
                )));
            }
        }

        // Security invariant: bind strictly to 127.0.0.1:0, NEVER 0.0.0.0.
        let enable_keepalive = keepalive_secs.is_some();
        let listener = bind_loopback_listener(enable_keepalive).map_err(|e| {
            GuardrailError::conflict(&format!("failed to bind local listener: {e}"))
        })?;
        let local_addr = listener
            .local_addr()
            .map_err(|e| GuardrailError::conflict(&format!("failed to read local addr: {e}")))?;
        if !local_addr.ip().is_loopback() {
            return Err(GuardrailError::conflict("refusing non-loopback listener"));
        }

        self.commit_prepared_open(
            rt,
            PreparedTunnelOpen {
                req,
                via_label,
                hop_labels,
                reuse_key,
                keepalive_secs,
                max_idle_secs,
                validated,
                validated_hops,
                allow_loopback,
                allow_loopback_hops,
                enable_keepalive,
                listener,
                local_addr,
            },
        )
        .await
    }

    pub(crate) async fn commit_prepared_open(
        &self,
        rt: &DaemonRuntime,
        p: PreparedTunnelOpen,
    ) -> Result<TunnelInfo, GuardrailError> {
        let now_ms = unix_now_ms();
        let now_secs = now_ms / 1000;
        let tunnel_id = self.next_tunnel_id();
        let expires_at = now_secs.saturating_add(p.req.ttl_secs);
        let expires_at_ms = now_ms.saturating_add(p.req.ttl_secs.saturating_mul(1000));
        let ttl = Duration::from_secs(p.req.ttl_secs);
        let stats = Arc::new(TunnelStats::new_now(now_ms));
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let daemon_rx = self.daemon_shutdown_rx.lock().ok().and_then(|g| g.clone());

        let (reaped_handles, result) = {
            let mut guard = self.entries.write().await;
            let (reaped_handles, idle_count) = collect_stale_entries(&mut guard, unix_now_ms());
            if idle_count > 0 {
                self.idle_reaped.fetch_add(idle_count, Ordering::Relaxed);
            }
            let reuse_outcome = match p.reuse_key.as_deref() {
                Some(rk) => try_reuse_existing(&mut guard, rk, &p.req, &p.via_label, &p.hop_labels),
                None => Ok(None),
            };
            match reuse_outcome {
                Err(err) => {
                    drop(p.listener);
                    (reaped_handles, Err(err))
                }
                Ok(Some(info)) => {
                    drop(p.listener);
                    (reaped_handles, Ok(info))
                }
                Ok(None) if guard.len() >= MAX_TUNNELS => {
                    drop(p.listener);
                    (
                        reaped_handles,
                        Err(GuardrailError::conflict(&format!(
                            "maximum active tunnels ({MAX_TUNNELS}) reached"
                        ))),
                    )
                }
                Ok(None) => {
                    let join = spawn_tunnel_loop(TunnelLoopArgs {
                        tunnel_id: tunnel_id.clone(),
                        listener: p.listener,
                        ttl,
                        max_idle_secs: p.max_idle_secs,
                        rt: rt.clone(),
                        via: p.req.via.clone(),
                        target: p.validated,
                        hops: p.validated_hops,
                        allow_loopback: p.allow_loopback,
                        allow_loopback_hops: p.allow_loopback_hops,
                        enable_keepalive: p.enable_keepalive,
                        stats: Arc::clone(&stats),
                        idle_reaped: Arc::clone(&self.idle_reaped),
                        shutdown_tx: shutdown_tx.clone(),
                        shutdown_rx,
                        daemon_rx,
                        entries: Arc::clone(&self.entries),
                    });

                    let entry = ActiveTunnelEntry {
                        tunnel_id: tunnel_id.clone(),
                        target_host: p.req.target_host,
                        target_port: p.req.target_port,
                        listen_addr: p.local_addr.to_string(),
                        owner_app: p.req.owner_app,
                        via_label: p.via_label,
                        qos_class: p.req.qos_class,
                        keepalive_secs: p.keepalive_secs,
                        max_idle_secs: p.max_idle_secs,
                        reuse_key: p.reuse_key,
                        via_hops: p.hop_labels,
                        reused: false,
                        expires_at,
                        expires_at_ms,
                        stats,
                        shutdown_tx: Some(shutdown_tx),
                        join: Some(join),
                    };
                    let info = entry.snapshot();
                    guard.insert(tunnel_id, entry);
                    (reaped_handles, Ok(info))
                }
            }
        };
        stop_and_join_entries(reaped_handles).await;
        result
    }

    /// Close a tunnel by ID, stop its listener immediately, and gracefully recycle active conns.
    pub async fn close(&self, tunnel_id: &str) -> bool {
        let removed = self.entries.write().await.remove(tunnel_id);
        let Some(entry) = removed else {
            return false;
        };
        entry.stop_and_join().await;
        true
    }

    /// List all currently active healthy tunnels after reaping any idle/expired entries.
    pub async fn list(&self) -> Vec<TunnelInfo> {
        let _ = self.reap_stale().await;
        let guard = self.entries.read().await;
        guard.values().map(ActiveTunnelEntry::snapshot).collect()
    }

    /// Immediately stop and release every active tunnel listener and connection (daemon shutdown).
    pub async fn shutdown_all(&self) -> usize {
        let entries = {
            let mut guard = self.entries.write().await;
            std::mem::take(&mut *guard)
        };
        let count = entries.len();
        for (_, entry) in entries {
            entry.stop_and_join().await;
        }
        count
    }

    /// Close ONLY active tunnels scoped to `circle_id` (`via == "circle:<circle_id>"`).
    /// Never affects tunnels belonging to any other circle or non-circle routes.
    pub async fn close_for_circle(&self, circle_id: &str) -> usize {
        let matched = take_circle_entries(&mut *self.entries.write().await, circle_id);
        let count = matched.len();
        stop_and_join_entries(matched).await;
        count
    }

    /// Smooth post-roam keepalive hook: reap dead/expired entries while refreshing idle timers on
    /// surviving live tunnels so warm `reuse_key` tunnels and active streams survive Wi-Fi <-> 5G.
    pub async fn on_network_roam(&self, circle_id: Option<&str>) -> usize {
        let now_ms = unix_now_ms();
        let (stale, idle_count, preserved) =
            refresh_entries_after_roam(&mut *self.entries.write().await, circle_id, now_ms);
        if idle_count > 0 {
            self.idle_reaped.fetch_add(idle_count, Ordering::Relaxed);
        }
        stop_and_join_entries(stale).await;
        preserved
    }

    fn next_tunnel_id(&self) -> String {
        let n = self.seq.fetch_add(1, Ordering::Relaxed) + 1;
        let mut rnd = [0u8; 4];
        let _ = getrandom::fill(&mut rnd);
        let hex = u32::from_be_bytes(rnd);
        format!("tun-{n}-{hex:08x}")
    }
}

#[cfg(test)]
mod reap_tests;
