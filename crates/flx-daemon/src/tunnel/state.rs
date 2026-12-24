//! Internal active-tunnel state, millisecond activity counters, idle/expiry liveness checks,
//! and stale-handle reaping helpers for `TunnelManager`.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use flx_core::{GuardrailError, QosClass, VecMap};
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::tunnel::types::{TunnelInfo, TunnelOpenRequest};

#[derive(Debug, Default)]
pub(crate) struct TunnelStats {
    pub(crate) active_conns: AtomicU64,
    pub(crate) bytes_tx: AtomicU64,
    pub(crate) bytes_rx: AtomicU64,
    pub(crate) last_activity_ms: AtomicU64,
    pub(crate) idle_expired_flag: AtomicBool,
}

impl TunnelStats {
    pub(crate) fn new_now(now_ms: u64) -> Self {
        Self {
            active_conns: AtomicU64::new(0),
            bytes_tx: AtomicU64::new(0),
            bytes_rx: AtomicU64::new(0),
            last_activity_ms: AtomicU64::new(now_ms),
            idle_expired_flag: AtomicBool::new(false),
        }
    }

    pub(crate) fn touch_activity(&self) {
        self.last_activity_ms
            .store(unix_now_ms(), Ordering::Release);
    }
}

#[derive(Debug)]
pub(crate) struct ActiveTunnelEntry {
    pub(crate) tunnel_id: String,
    pub(crate) target_host: String,
    pub(crate) target_port: u16,
    pub(crate) listen_addr: String,
    pub(crate) owner_app: String,
    pub(crate) via_label: String,
    pub(crate) qos_class: QosClass,
    pub(crate) keepalive_secs: Option<u64>,
    pub(crate) max_idle_secs: Option<u64>,
    pub(crate) reuse_key: Option<String>,
    pub(crate) via_hops: Vec<String>,
    pub(crate) reused: bool,
    pub(crate) expires_at: u64,
    pub(crate) expires_at_ms: u64,
    pub(crate) stats: Arc<TunnelStats>,
    pub(crate) shutdown_tx: Option<watch::Sender<bool>>,
    pub(crate) join: Option<JoinHandle<()>>,
}

impl ActiveTunnelEntry {
    pub(crate) fn snapshot(&self) -> TunnelInfo {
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
            active_conns: self.stats.active_conns.load(Ordering::Acquire),
            bytes_tx: self.stats.bytes_tx.load(Ordering::Relaxed),
            bytes_rx: self.stats.bytes_rx.load(Ordering::Relaxed),
            last_activity_ms: self.stats.last_activity_ms.load(Ordering::Acquire),
            expires_at: self.expires_at,
        }
    }

    pub(crate) fn matches_reuse_spec(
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

    pub(crate) fn is_idle_expired(&self, now_ms: u64) -> bool {
        let Some(max_idle) = self.max_idle_secs else {
            return false;
        };
        if self.stats.active_conns.load(Ordering::Acquire) != 0 {
            return false;
        }
        let last_ms = self.stats.last_activity_ms.load(Ordering::Acquire);
        now_ms.saturating_sub(last_ms) >= max_idle.saturating_mul(1000)
    }

    pub(crate) fn is_listener_alive(&self) -> bool {
        let task_dead = self.join.as_ref().is_some_and(JoinHandle::is_finished);
        let signaled = self.shutdown_tx.as_ref().is_some_and(|tx| *tx.borrow());
        !task_dead && !signaled
    }

    pub(crate) fn is_alive(&self, now_ms: u64) -> bool {
        self.expires_at_ms > now_ms
            && !self.is_idle_expired(now_ms)
            && !self.stats.idle_expired_flag.load(Ordering::Acquire)
            && self.is_listener_alive()
    }

    pub(crate) async fn stop_and_join(mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(true);
        }
        if let Some(join) = self.join.take() {
            let _ = join.await;
        }
    }
}

/// Remove expired, idle-expired, or dead-listener entries from `entries`, returning removed
/// entries to stop outside the write lock alongside the count newly reaped for idle expiry.
pub(crate) fn collect_stale_entries(
    entries: &mut VecMap<String, ActiveTunnelEntry>,
    now_ms: u64,
) -> (Vec<ActiveTunnelEntry>, u64) {
    let mut stale_ids: Vec<(String, bool)> = Vec::new();
    for (id, entry) in entries.iter() {
        let idle =
            entry.is_idle_expired(now_ms) || entry.stats.idle_expired_flag.load(Ordering::Acquire);
        let ttl_done = entry.expires_at_ms <= now_ms;
        let dead = !entry.is_listener_alive();
        if idle || ttl_done || dead {
            stale_ids.push((id.clone(), idle && !ttl_done));
        }
    }
    let mut removed = Vec::with_capacity(stale_ids.len());
    let mut idle_count: u64 = 0;
    for (id, was_idle) in stale_ids {
        if let Some(entry) = entries.remove(&id) {
            if was_idle {
                idle_count = idle_count.saturating_add(1);
            }
            removed.push(entry);
        }
    }
    (removed, idle_count)
}

/// Reuse an existing healthy, non-expired, non-idle tunnel matching `reuse_key`.
pub(crate) fn try_reuse_existing(
    entries: &mut VecMap<String, ActiveTunnelEntry>,
    reuse_key: &str,
    req: &TunnelOpenRequest,
    via_label: &str,
    hop_labels: &[String],
) -> Result<Option<TunnelInfo>, GuardrailError> {
    let now_ms = unix_now_ms();
    for entry in entries.values_mut() {
        if entry.reuse_key.as_deref() != Some(reuse_key) || !entry.is_alive(now_ms) {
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

pub(crate) struct PreparedTunnelOpen {
    pub(crate) req: TunnelOpenRequest,
    pub(crate) via_label: String,
    pub(crate) hop_labels: Vec<String>,
    pub(crate) reuse_key: Option<String>,
    pub(crate) keepalive_secs: Option<u64>,
    pub(crate) max_idle_secs: Option<u64>,
    pub(crate) validated: crate::tunnel::guard::ValidatedTunnelTarget,
    pub(crate) validated_hops: Vec<crate::tunnel::hops::ValidatedHop>,
    pub(crate) allow_loopback: bool,
    pub(crate) allow_loopback_hops: bool,
    pub(crate) enable_keepalive: bool,
    pub(crate) listener: tokio::net::TcpListener,
    pub(crate) local_addr: std::net::SocketAddr,
}

/// Remove all entries scoped to `circle_id` (`via_label == "circle:<circle_id>"`).
pub(crate) fn take_circle_entries(
    entries: &mut VecMap<String, ActiveTunnelEntry>,
    circle_id: &str,
) -> Vec<ActiveTunnelEntry> {
    let prefix = format!("circle:{circle_id}");
    let ids: Vec<String> = entries
        .iter()
        .filter(|(_, e)| e.via_label == prefix)
        .map(|(k, _)| k.clone())
        .collect();
    ids.into_iter()
        .filter_map(|id| entries.remove(&id))
        .collect()
}

/// Reap genuinely dead/expired entries while refreshing idle timers on surviving live tunnels
/// scoped to `circle_id` (or all tunnels when `None`).
pub(crate) fn refresh_entries_after_roam(
    entries: &mut VecMap<String, ActiveTunnelEntry>,
    circle_id: Option<&str>,
    now_ms: u64,
) -> (Vec<ActiveTunnelEntry>, u64, usize) {
    let (stale, idle_count) = collect_stale_entries(entries, now_ms);
    let prefix = circle_id.map(|cid| format!("circle:{cid}"));
    let mut preserved = 0usize;
    for entry in entries.values() {
        if prefix.as_deref().is_some_and(|p| entry.via_label != p) {
            continue;
        }
        entry.stats.touch_activity();
        preserved += 1;
    }
    (stale, idle_count, preserved)
}

pub(crate) async fn stop_and_join_entries(entries: Vec<ActiveTunnelEntry>) {
    for entry in entries {
        entry.stop_and_join().await;
    }
}

pub(crate) fn unix_now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}
