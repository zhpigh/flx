//! Wave 60 multi-circle & proxy seamless roaming coordinator (`network.roam` / `network.roam_status`).
//!
//! Pure daemon-internal state machine & injectable event trigger (NEVER mutates host OS network
//! settings). Enforces strict parameter validation, per-circle isolation, `StrictHold` pool boundary
//! preservation during gentle `ProtocolLadder` refresh, revoked-peer skipping, and concurrency +
//! debounce protection via an atomic epoch and execution lock.

use flx_core::VecMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

use flx_core::GuardrailError;
use flx_mesh::MeshLinkTruth;
use flx_proto::BootstrapResolver;
use serde::Serialize;
use tokio::sync::Mutex as AsyncMutex;

use crate::handlers_wave8::now_unix_ms;
use crate::runtime::DaemonRuntime;

/// Default non-blocking probe budget for roaming refresh (milliseconds).
pub const DEFAULT_PROBE_TIMEOUT_MS: u64 = 1_500;
/// Minimum accepted `probe_timeout_ms` value.
pub const MIN_PROBE_TIMEOUT_MS: u64 = 100;
/// Hard ceiling for `probe_timeout_ms` (10 seconds).
pub const MAX_PROBE_TIMEOUT_MS: u64 = 10_000;
/// Default automatic roam debounce window for identical `(reason, circle_id)` bursts.
pub const DEFAULT_ROAM_DEBOUNCE_MS: u64 = 500;

/// Whitelisted roaming trigger reasons (RSI #06 Serialize-only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RoamReason {
    InterfaceChange,
    Wake,
    Manual,
}

impl RoamReason {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "interface_change" => Some(Self::InterfaceChange),
            "wake" => Some(Self::Wake),
            "manual" => Some(Self::Manual),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InterfaceChange => "interface_change",
            Self::Wake => "wake",
            Self::Manual => "manual",
        }
    }
}

/// Validated input for `network.roam` / `mesh.roam`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoamRequest {
    pub reason: RoamReason,
    pub circle_id: Option<String>,
    pub close_stale_conns: bool,
    pub probe_timeout_ms: u64,
    pub egress_iface: Option<String>,
}

/// Outcome returned by `network.roam`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RoamReport {
    pub debounced: bool,
    pub roam_epoch: u64,
    pub roam_count: u64,
    pub reason: RoamReason,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub circle_id: Option<String>,
    pub close_stale_conns: bool,
    pub probe_timeout_ms: u64,
    pub closed_conns: usize,
    pub closed_tunnels: usize,
    pub refreshed_circles: Vec<String>,
    pub refreshed_peers: usize,
    pub skipped_revoked_peers: usize,
    pub ladder_reset: bool,
    pub ladder_scopes_refreshed: usize,
    pub cleared_sessions: usize,
    pub cleared_dns_entries: usize,
    pub utun_lease_generation: u64,
    pub utun_dns_lease_epoch: u64,
    pub recovery_us: u64,
    pub last_roam_at_ms: u64,
}

/// Read-only status snapshot returned by `network.roam_status` (RSI #06 Serialize-only).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct RoamStatusSnapshot {
    pub roam_epoch: u64,
    pub roam_count: u64,
    pub suppressed_debounces: u64,
    pub in_flight: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_roam_at_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_reason: Option<RoamReason>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_circle_id: Option<String>,
    pub closed_conns: usize,
    pub closed_tunnels: usize,
    pub refreshed_circles: Vec<String>,
    pub refreshed_peers: usize,
    pub skipped_revoked_peers: usize,
    pub ladder_reset: bool,
    pub ladder_scopes_refreshed: usize,
    pub circle_probe_timestamps_ms: VecMap<String, u64>,
}

#[derive(Debug, Default)]
struct RoamState {
    roam_count: u64,
    suppressed_debounces: u64,
    last_roam_at_ms: Option<u64>,
    last_reason: Option<RoamReason>,
    last_circle_id: Option<String>,
    closed_conns: usize,
    closed_tunnels: usize,
    refreshed_circles: Vec<String>,
    refreshed_peers: usize,
    skipped_revoked_peers: usize,
    ladder_reset: bool,
    ladder_scopes_refreshed: usize,
    circle_probe_timestamps_ms: VecMap<String, u64>,
}

struct InFlightGuard<'a>(&'a AtomicBool);
impl Drop for InFlightGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// Coordinates debounced, circle-isolated roaming recovery across connections, tunnels,
/// `ProtocolLadder`, `CircleManager`, and `MeshEngine`.
#[derive(Debug)]
pub struct RoamCoordinator {
    epoch: AtomicU64,
    in_flight: AtomicBool,
    debounce_ms: AtomicU64,
    exec_lock: AsyncMutex<()>,
    state: Mutex<RoamState>,
}

impl Default for RoamCoordinator {
    fn default() -> Self {
        Self::new()
    }
}

impl RoamCoordinator {
    pub fn new() -> Self {
        Self {
            epoch: AtomicU64::new(0),
            in_flight: AtomicBool::new(false),
            debounce_ms: AtomicU64::new(DEFAULT_ROAM_DEBOUNCE_MS),
            exec_lock: AsyncMutex::new(()),
            state: Mutex::new(RoamState::default()),
        }
    }

    /// Override automatic debounce window (useful for deterministic tests).
    pub fn set_debounce_ms_for_test(&self, ms: u64) {
        self.debounce_ms.store(ms, Ordering::Relaxed);
    }

    /// Read-only observability snapshot for `network.roam_status`.
    pub fn status(&self) -> RoamStatusSnapshot {
        let epoch = self.epoch.load(Ordering::Acquire);
        let in_flight = self.in_flight.load(Ordering::Acquire);
        let Ok(st) = self.state.lock() else {
            return RoamStatusSnapshot {
                roam_epoch: epoch,
                in_flight,
                ..Default::default()
            };
        };
        RoamStatusSnapshot {
            roam_epoch: epoch,
            roam_count: st.roam_count,
            suppressed_debounces: st.suppressed_debounces,
            in_flight,
            last_roam_at_ms: st.last_roam_at_ms,
            last_reason: st.last_reason,
            last_circle_id: st.last_circle_id.clone(),
            closed_conns: st.closed_conns,
            closed_tunnels: st.closed_tunnels,
            refreshed_circles: st.refreshed_circles.clone(),
            refreshed_peers: st.refreshed_peers,
            skipped_revoked_peers: st.skipped_revoked_peers,
            ladder_reset: st.ladder_reset,
            ladder_scopes_refreshed: st.ladder_scopes_refreshed,
            circle_probe_timestamps_ms: st.circle_probe_timestamps_ms.clone(),
        }
    }

    pub async fn execute(
        &self,
        rt: &DaemonRuntime,
        req: RoamRequest,
    ) -> Result<RoamReport, GuardrailError> {
        let started = Instant::now();
        let _exec_guard = self.exec_lock.lock().await;
        self.in_flight.store(true, Ordering::Release);
        let _in_flight_guard = InFlightGuard(&self.in_flight);

        // 1. Validate circle existence before any mutation (fail-closed, zero cross-circle leak).
        let target_circles = {
            let mgr = rt.wave31.circles.read().await;
            if let Some(ref cid) = req.circle_id {
                let c = mgr
                    .get_circle(cid)
                    .ok_or_else(|| GuardrailError::not_found(cid))?;
                vec![c]
            } else {
                mgr.list_circles()
            }
        };

        let now_ms = now_unix_ms();
        let debounce_window = self.debounce_ms.load(Ordering::Relaxed);
        if req.reason != RoamReason::Manual
            && debounce_window > 0
            && let Ok(mut st) = self.state.lock()
            && let Some(prev_ms) = st.last_roam_at_ms
            && st.last_reason == Some(req.reason)
            && st.last_circle_id == req.circle_id
            && now_ms.saturating_sub(prev_ms) < debounce_window
        {
            st.suppressed_debounces = st.suppressed_debounces.saturating_add(1);
            return Ok(RoamReport {
                debounced: true,
                roam_epoch: self.epoch.load(Ordering::Acquire),
                roam_count: st.roam_count,
                reason: req.reason,
                circle_id: req.circle_id,
                close_stale_conns: req.close_stale_conns,
                probe_timeout_ms: req.probe_timeout_ms,
                closed_conns: 0,
                closed_tunnels: 0,
                refreshed_circles: Vec::new(),
                refreshed_peers: 0,
                skipped_revoked_peers: 0,
                ladder_reset: false,
                ladder_scopes_refreshed: 0,
                cleared_sessions: 0,
                cleared_dns_entries: 0,
                utun_lease_generation: 0,
                utun_dns_lease_epoch: 0,
                recovery_us: started.elapsed().as_micros() as u64,
                last_roam_at_ms: prev_ms,
            });
        }

        // 2. Selectively close stale connections & tunnels (strictly scoped by circle_id when set).
        let (closed_conns, closed_tunnels) = if req.close_stale_conns {
            match req.circle_id.as_deref() {
                Some(cid) => {
                    let conns = rt.conn_tracker.close_matching(None, Some(cid), None).len();
                    let tuns = rt.tunnels.close_for_circle(cid).await;
                    (conns, tuns)
                }
                None => {
                    let conns = rt.conn_tracker.close_all();
                    let tuns = rt.tunnels.shutdown_all().await;
                    (conns, tuns)
                }
            }
        } else {
            let _ = rt.tunnels.on_network_roam(req.circle_id.as_deref()).await;
            (0, 0)
        };

        let (cleared_sessions, cleared_dns_entries, utun_lease_generation, utun_dns_lease_epoch) =
            if req.circle_id.is_none() {
                let sessions = match rt.mixed.read().await.as_ref() {
                    Some(h) => h.clear_outbound_session_pools().await,
                    None => 0,
                };
                let dns = BootstrapResolver::global().clear_cache() + rt.dns.flush_cache();
                rt.dns.watchdog().notify_network_changed();
                let _ = rt.adaptive_scorer.reset_for_network_recovery();
                rt.failed_nodes.write().await.clear();
                let iface = req.egress_iface.as_deref();
                let u = rt
                    .utun
                    .rebuild_on_wake_or_switch(rt, req.reason.as_str(), iface, None, None)
                    .await;
                (sessions, dns, u.lease_generation, u.dns_lease_epoch)
            } else {
                (0, 0, 0, 0)
            };

        // 4. Gently refresh ProtocolLadder cooldowns while strictly keeping StrictHold pools intact.
        let ladder_scopes_refreshed = match req.circle_id.as_deref() {
            Some(_) => target_circles
                .first()
                .and_then(|c| c.vpn_share_policy.target_group_id())
                .map(|gid| rt.protocol_ladder.soft_refresh_for_roam(Some(gid)))
                .unwrap_or(0),
            None => rt.protocol_ladder.soft_refresh_for_roam(None),
        };
        let ladder_reset = ladder_scopes_refreshed > 0;

        // 5. Refresh active circles' probe timestamps & non-blocking mesh reconnects (skip revoked).
        let mut refreshed_circles = Vec::new();
        let mut eligible_peer_ids = Vec::new();
        let mut skipped_revoked_peers = 0usize;
        for circle in &target_circles {
            if !circle.enabled {
                continue;
            }
            refreshed_circles.push(circle.circle_id.clone());
            for peer in &circle.peers {
                if rt.sync_pipe.is_peer_revoked(&peer.peer_id).await {
                    skipped_revoked_peers += 1;
                    continue;
                }
                if !peer.online {
                    continue;
                }
                if !eligible_peer_ids.contains(&peer.peer_id) {
                    eligible_peer_ids.push(peer.peer_id.clone());
                }
            }
        }
        let refreshed_peers = eligible_peer_ids.len();
        if !eligible_peer_ids.is_empty() {
            let mut mesh = rt.mesh.write().await;
            let live = mesh.list_peers();
            for pid in &eligible_peer_ids {
                if live
                    .iter()
                    .any(|p| p.identity.node_id == *pid && p.link_truth != MeshLinkTruth::Offline)
                {
                    let _ = mesh.set_peer_truth(pid, MeshLinkTruth::Connecting, None);
                }
            }
        }

        // 6. Commit atomic epoch & telemetry snapshot.
        let next_epoch = self.epoch.fetch_add(1, Ordering::AcqRel).saturating_add(1);
        let _ = rt
            .stream_pipe
            .on_network_roam(req.circle_id.as_deref(), next_epoch)
            .await;
        let roam_count = if let Ok(mut st) = self.state.lock() {
            st.roam_count = st.roam_count.saturating_add(1);
            st.last_roam_at_ms = Some(now_ms);
            st.last_reason = Some(req.reason);
            st.last_circle_id = req.circle_id.clone();
            st.closed_conns = closed_conns;
            st.closed_tunnels = closed_tunnels;
            st.refreshed_circles = refreshed_circles.clone();
            st.refreshed_peers = refreshed_peers;
            st.skipped_revoked_peers = skipped_revoked_peers;
            st.ladder_reset = ladder_reset;
            st.ladder_scopes_refreshed = ladder_scopes_refreshed;
            for cid in &refreshed_circles {
                st.circle_probe_timestamps_ms.insert(cid.clone(), now_ms);
            }
            st.roam_count
        } else {
            next_epoch
        };

        Ok(RoamReport {
            debounced: false,
            roam_epoch: next_epoch,
            roam_count,
            reason: req.reason,
            circle_id: req.circle_id,
            close_stale_conns: req.close_stale_conns,
            probe_timeout_ms: req.probe_timeout_ms,
            closed_conns,
            closed_tunnels,
            refreshed_circles,
            refreshed_peers,
            skipped_revoked_peers,
            ladder_reset,
            ladder_scopes_refreshed,
            cleared_sessions,
            cleared_dns_entries,
            utun_lease_generation,
            utun_dns_lease_epoch,
            recovery_us: started.elapsed().as_micros() as u64,
            last_roam_at_ms: now_ms,
        })
    }
}
