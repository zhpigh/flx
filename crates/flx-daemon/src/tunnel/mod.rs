//! Generic transparent TCP forwarding pipe engine (`flx-link-core` Wave 55).
//!
//! Pure byte-stream transport only (`tokio::io::copy_bidirectional`, zero L7 protocol parsing,
//! zero `unsafe`). Strictly binds `127.0.0.1:0`, enforces SSRF / circle / `StrictHold` / TTL /
//! `MAX_TUNNELS` limits, and tears down all listeners and active connections on `close`, TTL
//! expiration, or daemon `shutdown_rx`.

pub mod dial;
pub mod guard;
mod pipe;

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flx_core::{GuardrailError, VecMap};
use serde::{Deserialize, Serialize};
use tokio::net::TcpListener;
use tokio::sync::{RwLock, watch};
use tokio::task::JoinHandle;

use crate::runtime::DaemonRuntime;
use crate::tunnel::dial::validate_tunnel_route;
use crate::tunnel::guard::validate_tunnel_target;
use crate::tunnel::pipe::{TunnelLoopArgs, spawn_tunnel_loop};

/// Maximum concurrent transparent TCP tunnels per daemon instance.
pub const MAX_TUNNELS: usize = 64;
/// Default tunnel TTL in seconds (1 hour).
pub const DEFAULT_TUNNEL_TTL_SECS: u64 = 3_600;
/// Hard upper bound for tunnel TTL in seconds (24 hours).
pub const MAX_TUNNEL_TTL_SECS: u64 = 86_400;
/// Maximum concurrent forwarded TCP connections per tunnel.
pub const MAX_CONNS_PER_TUNNEL: usize = 256;

/// Routing decision mode for a transparent TCP tunnel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TunnelVia {
    Direct,
    Auto,
    Outbound(String),
    Group(String),
    Circle(String),
}

impl TunnelVia {
    /// Canonical string representation surfaced in `tunnel.open` / `tunnel.list`.
    pub fn label(&self) -> String {
        match self {
            Self::Direct => "direct".to_string(),
            Self::Auto => "auto".to_string(),
            Self::Outbound(name) => name.clone(),
            Self::Group(gid) => format!("group:{gid}"),
            Self::Circle(cid) => format!("circle:{cid}"),
        }
    }

    /// Parse a trimmed `--via` / `via` selector string.
    pub fn parse_selector(raw: &str) -> Result<Self, GuardrailError> {
        let s = raw.trim();
        if s.is_empty() || s.len() > 128 || s.chars().any(char::is_control) {
            return Err(GuardrailError::invalid_argument(
                "via",
                "via must be a safe non-empty route selector",
            ));
        }
        if s.eq_ignore_ascii_case("direct") {
            return Ok(Self::Direct);
        }
        if s.eq_ignore_ascii_case("auto") {
            return Ok(Self::Auto);
        }
        if let Some(cid) = s.strip_prefix("circle:") {
            let cid = cid.trim();
            if cid.is_empty() {
                return Err(GuardrailError::invalid_argument(
                    "via",
                    "circle selector requires non-empty circle_id",
                ));
            }
            return Ok(Self::Circle(cid.to_string()));
        }
        if let Some(gid) = s.strip_prefix("group:") {
            let gid = gid.trim();
            if gid.is_empty() {
                return Err(GuardrailError::invalid_argument(
                    "via",
                    "group selector requires non-empty group_id",
                ));
            }
            return Ok(Self::Group(gid.to_string()));
        }
        if let Some(name) = s.strip_prefix("outbound:") {
            let name = name.trim();
            if name.is_empty() {
                return Err(GuardrailError::invalid_argument(
                    "via",
                    "outbound selector requires non-empty name",
                ));
            }
            return Ok(Self::Outbound(name.to_string()));
        }
        Ok(Self::Outbound(s.to_string()))
    }
}

/// Request specification to open a local transparent TCP forwarding tunnel.
#[derive(Debug, Clone)]
pub struct TunnelOpenRequest {
    pub target_host: String,
    pub target_port: u16,
    pub via: TunnelVia,
    pub ttl_secs: u64,
    pub owner_app: String,
}

/// Public snapshot of an active transparent TCP tunnel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TunnelInfo {
    pub tunnel_id: String,
    pub target_host: String,
    pub target_port: u16,
    pub listen_addr: String,
    pub owner_app: String,
    pub via: String,
    pub active_conns: u64,
    pub bytes_tx: u64,
    pub bytes_rx: u64,
    pub expires_at: u64,
}

#[derive(Debug, Default)]
pub(crate) struct TunnelStats {
    pub(crate) active_conns: AtomicU64,
    pub(crate) bytes_tx: AtomicU64,
    pub(crate) bytes_rx: AtomicU64,
}

#[derive(Debug)]
pub(crate) struct ActiveTunnelEntry {
    tunnel_id: String,
    target_host: String,
    target_port: u16,
    listen_addr: String,
    owner_app: String,
    via_label: String,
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
            active_conns: self.stats.active_conns.load(Ordering::Relaxed),
            bytes_tx: self.stats.bytes_tx.load(Ordering::Relaxed),
            bytes_rx: self.stats.bytes_rx.load(Ordering::Relaxed),
            expires_at: self.expires_at,
        }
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

    /// Open a new transparent TCP tunnel bound strictly to `127.0.0.1:0`.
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
        let allow_loopback = self.allow_loopback();
        let validated = validate_tunnel_target(
            rt,
            &req.target_host,
            req.target_port,
            &req.via,
            allow_loopback,
        )
        .await?;
        validate_tunnel_route(rt, &req.via, &validated).await?;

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

        let tunnel_id = self.next_tunnel_id();
        let expires_at = unix_now_secs().saturating_add(req.ttl_secs);
        let ttl = Duration::from_secs(req.ttl_secs);
        let stats = Arc::new(TunnelStats::default());
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let daemon_rx = self.daemon_shutdown_rx.lock().ok().and_then(|g| g.clone());

        let mut guard = self.entries.write().await;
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
            via_label: req.via.label(),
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

fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
