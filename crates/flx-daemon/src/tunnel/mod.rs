//! Generic transparent TCP forwarding pipe engine (`flx-link-core` Wave 55 / Wave 71).
//!
//! Pure byte-stream transport only (`tokio::io::copy_bidirectional`, zero L7 protocol parsing,
//! zero `unsafe`). Strictly binds `127.0.0.1:0`, enforces SSRF / multi-hop / circle /
//! `StrictHold` / TTL / `max_idle_secs` / `MAX_TUNNELS` limits, supports `reuse_key` handle
//! deduplication, and tears down all listeners and active connections on `close`, TTL/idle
//! expiration, or daemon `shutdown_rx`.

pub mod dial;
pub mod guard;
pub mod hops;
mod pipe;
pub(crate) mod rpc_parse;
pub mod types;

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flx_core::{GuardrailError, QosClass, VecMap};
use tokio::net::TcpListener;
use tokio::sync::{RwLock, watch};
use tokio::task::JoinHandle;

use crate::runtime::DaemonRuntime;
use crate::tunnel::dial::validate_tunnel_route;
use crate::tunnel::guard::validate_tunnel_target;
use crate::tunnel::hops::{
    resolve_keepalive_secs, resolve_max_idle_secs, validate_reuse_key, validate_tunnel_hops,
};
use crate::tunnel::pipe::{TunnelLoopArgs, spawn_tunnel_loop};

pub use hops::{
    DEFAULT_DB_KEEPALIVE_SECS, DEFAULT_DB_MAX_IDLE_SECS, MAX_TUNNEL_HOPS,
    MAX_TUNNEL_KEEPALIVE_SECS, MAX_TUNNEL_MAX_IDLE_SECS, MIN_TUNNEL_KEEPALIVE_SECS,
    MIN_TUNNEL_MAX_IDLE_SECS,
};
pub use types::{
    DEFAULT_TUNNEL_TTL_SECS, MAX_CONNS_PER_TUNNEL, MAX_TUNNEL_TTL_SECS, MAX_TUNNELS, TunnelInfo,
    TunnelOpenRequest, TunnelVia,
};

#[derive(Debug, Default)]
pub(crate) struct TunnelStats {
    pub(crate) active_conns: AtomicU64,
    pub(crate) bytes_tx: AtomicU64,
    pub(crate) bytes_rx: AtomicU64,
    pub(crate) last_activity_secs: AtomicU64,
}

impl TunnelStats {
    fn new_now(now_secs: u64) -> Self {
        Self {
            active_conns: AtomicU64::new(0),
            bytes_tx: AtomicU64::new(0),
            bytes_rx: AtomicU64::new(0),
            last_activity_secs: AtomicU64::new(now_secs),
        }
    }

    pub(crate) fn touch_activity(&self) {
        self.last_activity_secs
            .store(unix_now_secs(), Ordering::Relaxed);
    }
}

#[derive(Debug)]
pub(crate) struct ActiveTunnelEntry {
    tunnel_id: String,
    target_host: String,
    target_port: u16,
    listen_addr: String,
    owner_app: String,
    via_label: String,
    qos_class: QosClass,
    keepalive_secs: Option<u64>,
    max_idle_secs: Option<u64>,
    reuse_key: Option<String>,
    via_hops: Vec<String>,
    reused: bool,
    expires_at: u64,
    stats: Arc<TunnelStats>,
    shutdown_tx: Option<watch::Sender<bool>>,
    join: Option<JoinHandle<()>>,
}

impl ActiveTunnelEntry {
    fn snapshot(&self) -> TunnelInfo {
        TunnelInfo {
            tunnel_id: self.tunnel_id.clone(),
            target_host: self.target_host.clone(),
            target_port: self.target_port,
            listen_addr: self.listen_addr.clone(),
            owner_app: self.owner_app.clone(),
            via: self.via_label.clone(),
            qos_class: self.qos_class,
            keepalive_secs: self.keepalive_secs,
            max_idle_secs: self.max_idle_secs,
            reuse_key: self.reuse_key.clone(),
            via_hops: self.via_hops.clone(),
            reused: self.reused,
            active_conns: self.stats.active_conns.load(Ordering::Relaxed),
            bytes_tx: self.stats.bytes_tx.load(Ordering::Relaxed),
            bytes_rx: self.stats.bytes_rx.load(Ordering::Relaxed),
            expires_at: self.expires_at,
        }
    }

    fn matches_reuse_spec(
        &self,
        req: &TunnelOpenRequest,
        via_label: &str,
        hop_labels: &[String],
    ) -> bool {
        self.target_host == req.target_host
            && self.target_port == req.target_port
            && self.via_label == via_label
            && self.owner_app == req.owner_app
            && self.qos_class == req.qos_class
            && self.via_hops == hop_labels
    }
}

/// Manages active local `127.0.0.1:0` transparent TCP forwarding pipes.
#[derive(Debug, Default)]
pub struct TunnelManager {
    entries: Arc<RwLock<VecMap<String, ActiveTunnelEntry>>>,
    seq: AtomicUsize,
    allow_loopback: AtomicBool,
    daemon_shutdown_rx: Mutex<Option<watch::Receiver<bool>>>,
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

    /// Attach the daemon's global shutdown watch receiver so every tunnel exits immediately
    /// when the daemon stops.
    pub fn attach_daemon_shutdown(&self, rx: watch::Receiver<bool>) {
        if let Ok(mut guard) = self.daemon_shutdown_rx.lock() {
            *guard = Some(rx);
        }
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
        let max_idle_secs = resolve_max_idle_secs(req.max_idle_secs, req.qos_class)?;
        let reuse_key = match req.reuse_key.as_deref() {
            Some(raw) => Some(validate_reuse_key(raw)?),
            None => None,
        };
        let allow_loopback = self.allow_loopback();
        let validated = validate_tunnel_target(
            rt,
            &req.target_host,
            req.target_port,
            &req.via,
            allow_loopback,
        )
        .await?;
        let (_validated_hops, hop_labels) = validate_tunnel_hops(
            rt,
            &req.via_hops,
            &req.target_host,
            req.target_port,
            &req.via,
        )
        .await?;
        validate_tunnel_route(rt, &req.via, &validated).await?;

        let via_label = req.via.label();
        if let Some(ref rk) = reuse_key {
            let mut guard = self.entries.write().await;
            if let Some(info) = try_reuse_existing(&mut guard, rk, &req, &via_label, &hop_labels)? {
                return Ok(info);
            }
        }

        if self.entries.read().await.len() >= MAX_TUNNELS {
            return Err(GuardrailError::conflict(&format!(
                "maximum active tunnels ({MAX_TUNNELS}) reached"
            )));
        }

        // Security invariant: bind strictly to 127.0.0.1:0, NEVER 0.0.0.0.
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.map_err(|e| {
            GuardrailError::conflict(&format!("failed to bind local listener: {e}"))
        })?;
        let local_addr = listener
            .local_addr()
            .map_err(|e| GuardrailError::conflict(&format!("failed to read local addr: {e}")))?;
        if !local_addr.ip().is_loopback() {
            return Err(GuardrailError::conflict("refusing non-loopback listener"));
        }

        let now_secs = unix_now_secs();
        let tunnel_id = self.next_tunnel_id();
        let expires_at = now_secs.saturating_add(req.ttl_secs);
        let ttl = Duration::from_secs(req.ttl_secs);
        let stats = Arc::new(TunnelStats::new_now(now_secs));
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let daemon_rx = self.daemon_shutdown_rx.lock().ok().and_then(|g| g.clone());

        let mut guard = self.entries.write().await;
        if let Some(ref rk) = reuse_key
            && let Some(info) = try_reuse_existing(&mut guard, rk, &req, &via_label, &hop_labels)?
        {
            drop(listener);
            return Ok(info);
        }
        if guard.len() >= MAX_TUNNELS {
            drop(listener);
            return Err(GuardrailError::conflict(&format!(
                "maximum active tunnels ({MAX_TUNNELS}) reached"
            )));
        }

        let join = spawn_tunnel_loop(TunnelLoopArgs {
            tunnel_id: tunnel_id.clone(),
            listener,
            ttl,
            max_idle_secs,
            rt: rt.clone(),
            via: req.via.clone(),
            target: validated,
            allow_loopback,
            stats: Arc::clone(&stats),
            shutdown_tx: shutdown_tx.clone(),
            shutdown_rx,
            daemon_rx,
            entries: Arc::clone(&self.entries),
        });

        let entry = ActiveTunnelEntry {
            tunnel_id: tunnel_id.clone(),
            target_host: req.target_host,
            target_port: req.target_port,
            listen_addr: local_addr.to_string(),
            owner_app: req.owner_app,
            via_label,
            qos_class: req.qos_class,
            keepalive_secs,
            max_idle_secs,
            reuse_key,
            via_hops: hop_labels,
            reused: false,
            expires_at,
            stats,
            shutdown_tx: Some(shutdown_tx),
            join: Some(join),
        };
        let info = entry.snapshot();
        guard.insert(tunnel_id, entry);
        Ok(info)
    }

    /// Close a tunnel by ID, stop its listener immediately, and gracefully recycle active conns.
    pub async fn close(&self, tunnel_id: &str) -> bool {
        let removed = self.entries.write().await.remove(tunnel_id);
        let Some(mut entry) = removed else {
            return false;
        };
        if let Some(tx) = entry.shutdown_tx.take() {
            let _ = tx.send(true);
        }
        if let Some(join) = entry.join.take() {
            let _ = join.await;
        }
        true
    }

    /// List all currently active tunnels with live connection and byte counters.
    pub async fn list(&self) -> Vec<TunnelInfo> {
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
        for (_, mut entry) in entries {
            if let Some(tx) = entry.shutdown_tx.take() {
                let _ = tx.send(true);
            }
            if let Some(join) = entry.join.take() {
                let _ = join.await;
            }
        }
        count
    }

    /// Close ONLY active tunnels scoped to `circle_id` (`via == "circle:<circle_id>"`).
    /// Never affects tunnels belonging to any other circle or non-circle routes.
    pub async fn close_for_circle(&self, circle_id: &str) -> usize {
        let prefix = format!("circle:{circle_id}");
        let matched = {
            let mut guard = self.entries.write().await;
            let ids: Vec<String> = guard
                .iter()
                .filter(|(_, e)| e.via_label == prefix)
                .map(|(k, _)| k.clone())
                .collect();
            let mut removed = Vec::with_capacity(ids.len());
            for id in ids {
                if let Some(entry) = guard.remove(&id) {
                    removed.push(entry);
                }
            }
            removed
        };
        let count = matched.len();
        for mut entry in matched {
            if let Some(tx) = entry.shutdown_tx.take() {
                let _ = tx.send(true);
            }
            if let Some(join) = entry.join.take() {
                let _ = join.await;
            }
        }
        count
    }

    fn next_tunnel_id(&self) -> String {
        let n = self.seq.fetch_add(1, Ordering::Relaxed) + 1;
        let mut rnd = [0u8; 4];
        let _ = getrandom::fill(&mut rnd);
        let hex = u32::from_be_bytes(rnd);
        format!("tun-{n}-{hex:08x}")
    }
}

fn try_reuse_existing(
    entries: &mut VecMap<String, ActiveTunnelEntry>,
    reuse_key: &str,
    req: &TunnelOpenRequest,
    via_label: &str,
    hop_labels: &[String],
) -> Result<Option<TunnelInfo>, GuardrailError> {
    let now = unix_now_secs();
    for entry in entries.values_mut() {
        if entry.reuse_key.as_deref() != Some(reuse_key) || entry.expires_at <= now {
            continue;
        }
        if !entry.matches_reuse_spec(req, via_label, hop_labels) {
            return Err(GuardrailError::conflict(
                "reuse_key is already bound to a different tunnel specification",
            ));
        }
        entry.reused = true;
        entry.stats.touch_activity();
        let mut info = entry.snapshot();
        info.reused = true;
        return Ok(Some(info));
    }
    Ok(None)
}

pub(crate) fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
