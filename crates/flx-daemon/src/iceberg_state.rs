//! Wave 54A `sovereign.dual-iceberg.v1` runtime state, 4-tier hot-apply subscriber (`apply_fn`),
//! atomic loopback `mixed_port` rebind, safe `tun_enabled` worker-drain degradation, and real
//! async 15s Dead-Man's Switch auto-rollback watchdog for `flx-daemon`.

use std::collections::HashMap;
use std::net::{SocketAddr, TcpListener as StdTcpListener};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock as StdRwLock};
use std::time::Duration;

use flx_capture::{
    CaptureMode as TunCaptureMode, KillSwitch, MixedInboundHandle, MixedRoutingState,
    probe_tun_capability,
};
use flx_core::build_region_member_groups;
use flx_core::iceberg::{
    ApplySubscriber, ConfigSnapshot, DualIcebergEngine, IcebergConfigError, KEY_AUTO_UPDATE_GEO,
    KEY_DNS_FALLBACK, KEY_EXIT_OUTBOUND, KEY_KILL_SWITCH, KEY_MIXED_PORT, KEY_STRICT_HOLD,
    KEY_TUN_ENABLED, PendingDeadManSwitch, open_flx_config_engine, open_flx_config_engine_in,
};
use serde::Serialize;
use tokio::sync::oneshot;

use crate::runtime::{DaemonRuntime, build_outbound_map};

/// Truthful TUN worker-drain runtime projection (never falsely claims native TUN without privilege).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TunWorkerState {
    pub desired_enabled: bool,
    pub effective_mode: String,
    pub degraded: bool,
    pub drain_generations: u64,
    pub reason: String,
}

impl Default for TunWorkerState {
    fn default() -> Self {
        Self {
            desired_enabled: false,
            effective_mode: "mixed_fallback".to_string(),
            degraded: false,
            drain_generations: 0,
            reason: "tun disabled by default; using loopback mixed inbound".to_string(),
        }
    }
}

/// Shared daemon state hosting `DualIcebergEngine` (`AppId::Flx`) and 4-tier hot-apply hooks.
pub struct IcebergRuntimeState {
    engine: StdRwLock<Arc<DualIcebergEngine>>,
    sovereign_root: StdRwLock<Option<PathBuf>>,
    kill_switch: KillSwitch,
    active_mixed_port: Arc<AtomicU16>,
    pending_rebind: Arc<Mutex<Option<StdTcpListener>>>,
    tun_state: Arc<Mutex<TunWorkerState>>,
    strict_hold: Arc<AtomicBool>,
    dns_fallback_enabled: Arc<AtomicBool>,
    auto_update_geo: Arc<AtomicBool>,
    deadman_override_ms: Arc<AtomicU64>,
    deadman_cancels: Arc<Mutex<HashMap<String, oneshot::Sender<()>>>>,
}

impl std::fmt::Debug for IcebergRuntimeState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IcebergRuntimeState")
            .field(
                "active_mixed_port",
                &self.active_mixed_port.load(Ordering::Relaxed),
            )
            .field("strict_hold", &self.strict_hold.load(Ordering::Relaxed))
            .finish()
    }
}

impl IcebergRuntimeState {
    /// Initialize `DualIcebergEngine` strictly isolated to `AppId::Flx`.
    pub fn new(kill_switch: KillSwitch) -> Self {
        let engine = open_flx_config_engine().unwrap_or_else(|_| {
            open_flx_config_engine_in(std::env::temp_dir().join("flx-sovereign-fallback"))
                .expect("fallback flx config engine")
        });
        let state = Self {
            engine: StdRwLock::new(Arc::new(engine)),
            sovereign_root: StdRwLock::new(None),
            kill_switch,
            active_mixed_port: Arc::new(AtomicU16::new(0)),
            pending_rebind: Arc::new(Mutex::new(None)),
            tun_state: Arc::new(Mutex::new(TunWorkerState::default())),
            strict_hold: Arc::new(AtomicBool::new(true)),
            dns_fallback_enabled: Arc::new(AtomicBool::new(true)),
            auto_update_geo: Arc::new(AtomicBool::new(true)),
            deadman_override_ms: Arc::new(AtomicU64::new(0)),
            deadman_cancels: Arc::new(Mutex::new(HashMap::new())),
        };
        state.attach_subscriber_and_seed();
        state
    }

    /// Re-root the isolated `AppId::Flx` storage under `root_dir` (`<root_dir>/apps/flx/`).
    pub fn configure_sovereign_root(&self, root_dir: PathBuf) -> Result<(), IcebergConfigError> {
        let next = Arc::new(open_flx_config_engine_in(root_dir.clone())?);
        *self.engine.write().expect("iceberg engine lock poisoned") = next;
        *self
            .sovereign_root
            .write()
            .expect("sovereign root lock poisoned") = Some(root_dir);
        self.attach_subscriber_and_seed();
        Ok(())
    }

    /// Return the explicitly configured sovereign root directory, if re-rooted for isolation.
    pub fn sovereign_root(&self) -> Option<PathBuf> {
        self.sovereign_root.read().ok().and_then(|g| g.clone())
    }

    pub fn engine(&self) -> Arc<DualIcebergEngine> {
        Arc::clone(&self.engine.read().expect("iceberg engine lock poisoned"))
    }

    pub fn set_active_mixed_port(&self, port: u16) {
        self.active_mixed_port.store(port, Ordering::Release);
    }

    pub fn active_mixed_port(&self) -> u16 {
        self.active_mixed_port.load(Ordering::Acquire)
    }

    /// Override Dead-Man's Switch wait duration (in ms) for deterministic fast-timer tests.
    /// `0` restores the schema's real `confirm_window_sec` (15,000 ms).
    pub fn set_deadman_override_ms(&self, ms: u64) {
        self.deadman_override_ms.store(ms, Ordering::Release);
    }

    pub fn tun_state(&self) -> TunWorkerState {
        self.tun_state.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn strict_hold(&self) -> bool {
        self.strict_hold.load(Ordering::Acquire)
    }

    pub fn dns_fallback_enabled(&self) -> bool {
        self.dns_fallback_enabled.load(Ordering::Acquire)
    }

    pub fn auto_update_geo(&self) -> bool {
        self.auto_update_geo.load(Ordering::Acquire)
    }

    fn attach_subscriber_and_seed(&self) {
        let eng = self.engine();
        let snap = eng.snapshot();
        if let Some(v) = snap.get_bool(KEY_KILL_SWITCH) {
            self.kill_switch.set_armed(v);
        }
        if let Some(v) = snap.get_bool(KEY_STRICT_HOLD) {
            self.strict_hold.store(v, Ordering::Release);
        }
        if let Some(v) = snap.get_bool(KEY_DNS_FALLBACK) {
            self.dns_fallback_enabled.store(v, Ordering::Release);
        }
        if let Some(v) = snap.get_bool(KEY_AUTO_UPDATE_GEO) {
            self.auto_update_geo.store(v, Ordering::Release);
        }
        eng.subscribe(self.build_apply_subscriber());
    }

    fn build_apply_subscriber(&self) -> ApplySubscriber {
        let kill_switch = self.kill_switch.clone();
        let active_port = Arc::clone(&self.active_mixed_port);
        let pending_rebind = Arc::clone(&self.pending_rebind);
        let tun_state = Arc::clone(&self.tun_state);
        let strict_hold = Arc::clone(&self.strict_hold);
        let dns_fallback = Arc::clone(&self.dns_fallback_enabled);
        let auto_geo = Arc::clone(&self.auto_update_geo);

        Arc::new(
            move |old_snap: &ConfigSnapshot, new_snap: &ConfigSnapshot| {
                // Validate routing.exit_outbound is non-empty and free of control characters.
                if let Some(ob) = new_snap.get_str(KEY_EXIT_OUTBOUND) {
                    let t = ob.trim();
                    if t.is_empty() || t != ob || t.chars().any(char::is_control) {
                        return Err(
                            "exit_outbound must be a trimmed non-empty identifier".to_string()
                        );
                    }
                }

                // Tier 2 (Rebind): inbound.mixed_port conflict check & fail-closed rollback.
                let old_port = snap_u16(old_snap, KEY_MIXED_PORT, 7890);
                let new_port = snap_u16(new_snap, KEY_MIXED_PORT, 7890);
                if old_port != new_port {
                    let live_port = active_port.load(Ordering::Acquire);
                    if live_port != 0 && new_port == live_port {
                        if let Ok(mut g) = pending_rebind.lock() {
                            *g = None;
                        }
                    } else {
                        let bind_addr = SocketAddr::from(([127, 0, 0, 1], new_port));
                        match StdTcpListener::bind(bind_addr) {
                            Ok(listener) => {
                                if let Ok(mut g) = pending_rebind.lock() {
                                    *g = Some(listener);
                                }
                            }
                            Err(err) => {
                                return Err(format!(
                                    "rebind failed on 127.0.0.1:{new_port} ({err}); rolled back to port {old_port}"
                                ));
                            }
                        }
                    }
                }

                // Tier 3 (WorkerDrain): capture.tun_enabled graceful switch with privilege-safe fallback.
                let old_tun = old_snap.get_bool(KEY_TUN_ENABLED).unwrap_or(false);
                let new_tun = new_snap.get_bool(KEY_TUN_ENABLED).unwrap_or(false);
                if old_tun != new_tun
                    && let Ok(mut ts) = tun_state.lock()
                {
                    ts.desired_enabled = new_tun;
                    ts.drain_generations = ts.drain_generations.saturating_add(1);
                    if new_tun {
                        let report = probe_tun_capability();
                        if report.effective_mode == TunCaptureMode::TunActive {
                            ts.effective_mode = "tun_active".to_string();
                            ts.degraded = false;
                        } else {
                            ts.effective_mode = "mixed_fallback".to_string();
                            ts.degraded = true;
                        }
                        ts.reason = report.reason;
                    } else {
                        ts.effective_mode = "mixed_fallback".to_string();
                        ts.degraded = false;
                        ts.reason =
                            "tun disabled; drained cleanly to loopback mixed inbound".into();
                    }
                }

                // Tier 1 (Instant, lock-free): safety & policy atomics.
                if let Some(ks) = new_snap.get_bool(KEY_KILL_SWITCH) {
                    kill_switch.set_armed(ks);
                }
                if let Some(sh) = new_snap.get_bool(KEY_STRICT_HOLD) {
                    strict_hold.store(sh, Ordering::Release);
                }
                if let Some(fb) = new_snap.get_bool(KEY_DNS_FALLBACK) {
                    dns_fallback.store(fb, Ordering::Release);
                }
                if let Some(geo) = new_snap.get_bool(KEY_AUTO_UPDATE_GEO) {
                    auto_geo.store(geo, Ordering::Release);
                }
                Ok(())
            },
        )
    }

    pub fn take_pending_rebind(&self) -> Option<StdTcpListener> {
        self.pending_rebind.lock().ok().and_then(|mut g| g.take())
    }

    pub fn cancel_deadman_watchdog(&self, tx_id: &str) {
        if let Ok(mut g) = self.deadman_cancels.lock()
            && let Some(tx) = g.remove(tx_id)
        {
            let _ = tx.send(());
        }
    }

    /// Spawn a real async Dead-Man's Switch watchdog for an unconfirmed `PendingDeadManSwitch`.
    /// When the window expires without `config.confirm`, calls `sovereign-config-core`
    /// `reap_expired_deadman` and re-syncs `ControlPlane` + `MixedInbound`.
    pub fn spawn_deadman_watchdog(&self, rt: DaemonRuntime, dm: PendingDeadManSwitch) {
        let override_ms = self.deadman_override_ms.load(Ordering::Acquire);
        let wait_ms = if override_ms > 0 {
            override_ms
        } else {
            u64::from(dm.confirm_window_sec).saturating_mul(1000)
        };
        let (cancel_tx, cancel_rx) = oneshot::channel::<()>();
        if let Ok(mut g) = self.deadman_cancels.lock() {
            g.insert(dm.tx_id.clone(), cancel_tx);
        }
        let cancels = Arc::clone(&self.deadman_cancels);
        let tx_id = dm.tx_id;
        let deadline_ms = dm.deadline_ms;
        flx_core::spawn_boxed(async move {
            let expired = tokio::select! {
                _ = cancel_rx => false,
                _ = tokio::time::sleep(Duration::from_millis(wait_ms)) => true,
            };
            if let Ok(mut g) = cancels.lock() {
                g.remove(&tx_id);
            }
            if expired {
                let eng = rt.iceberg.engine();
                if let Ok(reaped) = eng.reap_expired_deadman(deadline_ms)
                    && !reaped.is_empty()
                {
                    sync_iceberg_to_runtime(&rt).await;
                }
            }
        });
    }

    /// Spawn a real async TTL reaper timer for `config.set --ttl-sec` temporary overrides.
    pub fn spawn_ttl_reaper(&self, rt: DaemonRuntime, expires_at_ms: u64) {
        let now_ms = sovereign_brain_core::epoch_now_ms();
        let wait_ms = expires_at_ms.saturating_sub(now_ms).saturating_add(25);
        flx_core::spawn_boxed(async move {
            tokio::time::sleep(Duration::from_millis(wait_ms)).await;
            let eng = rt.iceberg.engine();
            if let Ok(reaped) = eng.reap_expired_ttls(expires_at_ms)
                && !reaped.is_empty()
            {
                sync_iceberg_to_runtime(&rt).await;
            }
        });
    }
}

/// Post-commit async bridge: swap pre-bound `mixed_port` listener (if active), project snapshot
/// onto `ControlPlane`, and reconcile live `MixedInbound` routing.
#[inline(never)]
pub async fn sync_iceberg_to_runtime(rt: &DaemonRuntime) -> u64 {
    let eng = rt.iceberg.engine();
    let snap = eng.snapshot();
    let sv = rt.cp.sync_from_iceberg_snapshot(&snap).await;

    if let Some(std_listener) = rt.iceberg.take_pending_rebind() {
        let mut guard = rt.mixed.write().await;
        if guard.is_some() {
            let r_snap = rt.cp.routing_snapshot().await;
            let outbounds = build_outbound_map(&r_snap.nodes);
            let groups = build_region_member_groups(&r_snap.nodes);
            rt.kill_switch.set_armed(r_snap.kill_switch);
            let conn_hook = Arc::clone(&rt.conn_tracker) as Arc<dyn flx_core::ProxyConnHook>;
            let mut initial = MixedRoutingState::new(
                r_snap.engine,
                r_snap.mode,
                r_snap.selected_outbound,
                outbounds,
            )
            .with_outbound_groups(groups)
            .with_adaptive_scorer(Arc::clone(&rt.adaptive_scorer))
            .with_dns_engine(Arc::clone(&rt.dns))
            .with_conn_hook(conn_hook);
            initial.sniffing_enabled = r_snap.sniffing;
            initial.latency_cache = rt.latency_cache.read().await.clone();
            if let Ok(new_handle) =
                MixedInboundHandle::start_from_std(std_listener, initial, rt.kill_switch.clone())
            {
                let new_port = new_handle.listen_addr.port();
                let old_handle = guard.replace(new_handle);
                rt.iceberg.set_active_mixed_port(new_port);
                drop(guard);
                if let Some(old) = old_handle {
                    old.shutdown().await;
                }
                return sv;
            }
        }
    }

    let _ = rt.reconcile_mixed_routing().await;
    sv
}

fn snap_u16(snap: &ConfigSnapshot, key: &str, default: u16) -> u16 {
    snap.get(key)
        .and_then(serde_json::Value::as_u64)
        .and_then(|n| u16::try_from(n).ok())
        .unwrap_or(default)
}
