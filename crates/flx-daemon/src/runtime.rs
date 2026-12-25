use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use flx_capture::{
    InvalidationReport, KillSwitch, MixedInboundHandle, MixedInboundStatus, MixedRoutingState,
    SceneManager, SysProxyManager, TrafficConnectionRecord, TrafficStats, is_sysproxy_dry_run_env,
};

#[path = "runtime_sysproxy.rs"]
mod sysproxy_ops;
use flx_core::{
    AdaptiveNodeScorer, AtomicRuleSet, AutoEvolveRoutingEngine, CaptureEngine, ControlPlane,
    EwmaAutoFailoverEngine, Outbound, OutboundNode, ProbeLatency, ProtocolLadder, RoutingMode,
    RuleSet, SubscriptionMeta, UnifiedDnsEngine, WifiGuardPolicy, build_region_member_groups,
};
use flx_heal::SelfHealEngine;
use flx_mesh::MeshEngine;
use flx_proto::{EwmaConfig, EwmaFailoverGroup, build_proto_outbound};
pub(crate) use sysproxy_ops::audit_backup_recovery;
use tokio::sync::RwLock;

use crate::capture_proxy::CaptureProxyHandle;
use crate::conn_tracker::ConnTracker;
use crate::feedback_state::FeedbackRuntime;
use crate::iceberg_state::IcebergRuntimeState;
use crate::roam::RoamCoordinator;
use crate::stream_pipe::StreamPipeManager;
use crate::sub_scheduler::SubScheduler;
use crate::sync_pipe::SyncPipeManager;
use crate::transfer_pipe::TransferPipeManager;
use crate::transfer_runtime::TransferRuntime;
use crate::tunnel::TunnelManager;
use crate::utun_selfheal::UtunSelfHealCoordinator;
use crate::v1_state::V1State;
use crate::wave18_state::Wave18State;
use crate::zero_vps_mesh::ZeroVpsMeshManager;

/// Result of toggling system proxy via `sysproxy.apply`.
#[derive(Debug, Clone)]
pub struct SysProxyApplyOutcome {
    pub enabled: bool,
    pub mixed_listen: Option<String>,
    pub active_services: Vec<String>,
    pub snapshot_exists: bool,
    pub dry_run: bool,
}

/// Summary of selective active-connection invalidation after a mode or rule change.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct SelectiveDisconnectReport {
    pub closed_affected_conns: usize,
    pub preserved_conns: usize,
    pub closed_conn_ids: Vec<String>,
}

/// Shared daemon runtime bundling `ControlPlane` with capture, EWMA, Kill Switch, Scene,
/// SysProxy lifecycle, latency cache, Mesh, and Heal state.
#[derive(Debug, Clone)]
pub struct DaemonRuntime {
    pub cp: ControlPlane,
    pub mixed: Arc<RwLock<Option<MixedInboundHandle>>>,
    pub ewma: Arc<RwLock<EwmaFailoverGroup>>,
    pub kill_switch: KillSwitch,
    pub scene: Arc<RwLock<SceneManager>>,
    pub mesh: Arc<RwLock<MeshEngine>>,
    pub nearby: Arc<tokio::sync::Mutex<Option<flx_mesh::NearbyDiscoveryService>>>,
    pub zero_vps_mesh: Arc<ZeroVpsMeshManager>,
    pub heal: Arc<RwLock<SelfHealEngine>>,
    pub sysproxy: Arc<Mutex<Option<SysProxyManager>>>,
    pub sysproxy_snapshot_path: Arc<Mutex<PathBuf>>,
    pub latency_cache: Arc<RwLock<HashMap<String, u64>>>,
    pub probe_status_cache: Arc<RwLock<HashMap<String, ProbeLatency>>>,
    pub probe_epoch: Arc<AtomicU64>,
    pub failed_nodes: Arc<RwLock<HashSet<String>>>,
    pub active_ruleset: AtomicRuleSet,
    pub adaptive_scorer: Arc<AdaptiveNodeScorer>,
    pub failover: Arc<EwmaAutoFailoverEngine>,
    pub protocol_ladder: Arc<ProtocolLadder>,
    pub auto_evolve: Arc<AutoEvolveRoutingEngine>,
    pub auto_evolve_path: Arc<Mutex<Option<PathBuf>>>,
    pub dns: Arc<UnifiedDnsEngine>,
    pub subscriptions: Arc<RwLock<Vec<SubscriptionMeta>>>,
    pub subscriptions_path: Arc<Mutex<Option<PathBuf>>>,
    pub sub_scheduler: Arc<SubScheduler>,
    pub wifi_guard: Arc<RwLock<WifiGuardPolicy>>,
    pub wifi_guard_path: Arc<Mutex<Option<PathBuf>>>,
    pub transfer: Arc<TransferRuntime>,
    pub transfer_pipe: Arc<TransferPipeManager>,
    pub tunnels: Arc<TunnelManager>,
    pub stream_pipe: Arc<StreamPipeManager>,
    pub sync_pipe: Arc<SyncPipeManager>,
    pub conn_tracker: Arc<ConnTracker>,
    pub roam: Arc<RoamCoordinator>,
    pub utun: Arc<UtunSelfHealCoordinator>,
    pub uds_socket_path: Arc<Mutex<Option<PathBuf>>>,
    pub wave18: Arc<Wave18State>,
    pub v1: Arc<V1State>,
    pub wave31: Arc<crate::handlers_wave31_circle_group::Wave31State>,
    pub brain: Arc<crate::handlers_wave46_brain::BrainRuntimeState>,
    pub feedback: Arc<FeedbackRuntime>,
    pub iceberg: Arc<IcebergRuntimeState>,
    pub capture: Arc<RwLock<CaptureEngine>>,
    pub capture_proxy: Arc<RwLock<Option<CaptureProxyHandle>>>,
    allow_loopback_sub_fetch: Arc<AtomicBool>,
    sysproxy_dry_run: Arc<AtomicBool>,
    pub(crate) sysproxy_driver_override: Arc<Mutex<Option<Arc<dyn flx_capture::SysProxyDriver>>>>,
    pub(crate) sysproxy_startup_recovered: Arc<AtomicBool>,
    shutdown_tx: Arc<Mutex<Option<tokio::sync::watch::Sender<bool>>>>,
}

impl DaemonRuntime {
    pub fn new(cp: ControlPlane) -> Self {
        cp.set_dialer_registry(flx_proto::global_dialer_registry_arc());
        let mesh = MeshEngine::default();
        let mesh_snap = mesh.status_snapshot();
        let dns = Arc::new(UnifiedDnsEngine::default());
        dns.sync_mesh_peers(&[
            ("local".to_string(), mesh_snap.local_virtual_ip),
            (mesh_snap.local_node_id, mesh_snap.local_virtual_ip),
        ]);
        let kill_switch = KillSwitch::new(true, true);
        let iceberg = Arc::new(IcebergRuntimeState::new(kill_switch.clone()));
        let conn_tracker = Arc::new(ConnTracker::new());
        let conn_hook = Arc::clone(&conn_tracker) as Arc<dyn flx_core::ProxyConnHook>;
        cp.set_isolated_proxy_conn_hook(conn_hook);
        Self {
            cp,
            mixed: Arc::new(RwLock::new(None)),
            ewma: Arc::new(RwLock::new(EwmaFailoverGroup::new(
                EwmaConfig::default(),
                Vec::new(),
            ))),
            kill_switch,
            scene: Arc::new(RwLock::new(SceneManager::default())),
            mesh: Arc::new(RwLock::new(mesh)),
            nearby: Arc::new(tokio::sync::Mutex::new(None)),
            zero_vps_mesh: Arc::new(ZeroVpsMeshManager::new()),
            heal: Arc::new(RwLock::new(SelfHealEngine::default())),
            sysproxy: Arc::new(Mutex::new(None)),
            sysproxy_snapshot_path: Arc::new(Mutex::new(
                std::env::temp_dir().join("flx-sysproxy-snapshot.json"),
            )),
            latency_cache: Arc::new(RwLock::new(HashMap::new())),
            probe_status_cache: Arc::new(RwLock::new(HashMap::new())),
            probe_epoch: Arc::new(AtomicU64::new(0)),
            failed_nodes: Arc::new(RwLock::new(HashSet::new())),
            active_ruleset: AtomicRuleSet::new(RuleSet::from_rules(
                &[],
                "direct",
                RoutingMode::Rule,
                "direct",
                0,
            )),
            adaptive_scorer: Arc::new(AdaptiveNodeScorer::new()),
            failover: Arc::new(EwmaAutoFailoverEngine::default()),
            protocol_ladder: Arc::new(ProtocolLadder::new()),
            auto_evolve: Arc::new(AutoEvolveRoutingEngine::default()),
            auto_evolve_path: Arc::new(Mutex::new(None)),
            dns,
            subscriptions: Arc::new(RwLock::new(Vec::new())),
            subscriptions_path: Arc::new(Mutex::new(None)),
            sub_scheduler: Arc::new(SubScheduler::new()),
            wifi_guard: Arc::new(RwLock::new(WifiGuardPolicy::default())),
            wifi_guard_path: Arc::new(Mutex::new(None)),
            transfer: Arc::new(TransferRuntime::default()),
            transfer_pipe: Arc::new(TransferPipeManager::new()),
            tunnels: Arc::new(TunnelManager::new()),
            stream_pipe: Arc::new(StreamPipeManager::new()),
            sync_pipe: Arc::new(SyncPipeManager::new()),
            conn_tracker,
            roam: Arc::new(RoamCoordinator::new()),
            utun: Arc::new(UtunSelfHealCoordinator::new()),
            uds_socket_path: Arc::new(Mutex::new(None)),
            wave18: Arc::new(Wave18State::default()),
            v1: Arc::new(V1State::default()),
            wave31: Arc::new(crate::handlers_wave31_circle_group::Wave31State::default()),
            brain: Arc::new(crate::handlers_wave46_brain::BrainRuntimeState::default()),
            feedback: Arc::new(FeedbackRuntime::default()),
            iceberg,
            capture: Arc::new(RwLock::new(CaptureEngine::default())),
            capture_proxy: Arc::new(RwLock::new(None)),
            allow_loopback_sub_fetch: Arc::new(AtomicBool::new(false)),
            sysproxy_dry_run: Arc::new(AtomicBool::new(false)),
            sysproxy_driver_override: Arc::new(Mutex::new(None)),
            sysproxy_startup_recovered: Arc::new(AtomicBool::new(false)),
            shutdown_tx: Arc::new(Mutex::new(None)),
        }
    }

    pub fn set_allow_loopback_sub_fetch_for_test(&self, allow: bool) {
        self.allow_loopback_sub_fetch
            .store(allow, Ordering::Relaxed);
    }
    pub fn with_loopback_sub_fetch_allowed(&self) -> &Self {
        self.set_allow_loopback_sub_fetch_for_test(true);
        self
    }
    pub fn allow_loopback_sub_fetch(&self) -> bool {
        self.allow_loopback_sub_fetch.load(Ordering::Relaxed)
    }
    pub fn set_sysproxy_dry_run(&self, dry_run: bool) {
        self.sysproxy_dry_run.store(dry_run, Ordering::Relaxed);
    }
    pub fn is_sysproxy_dry_run(&self) -> bool {
        self.sysproxy_dry_run.load(Ordering::Relaxed) || is_sysproxy_dry_run_env()
    }
    pub fn set_sysproxy_driver_override(&self, driver: Arc<dyn flx_capture::SysProxyDriver>) {
        if let Ok(mut guard) = self.sysproxy_driver_override.lock() {
            *guard = Some(driver);
        }
    }
    pub fn sysproxy_startup_recovered(&self) -> bool {
        self.sysproxy_startup_recovered.load(Ordering::Relaxed)
    }
    pub(crate) fn set_shutdown_tx(&self, tx: tokio::sync::watch::Sender<bool>) {
        if let Ok(mut guard) = self.shutdown_tx.lock() {
            *guard = Some(tx);
        }
    }
    pub(crate) fn trigger_graceful_shutdown(&self) -> bool {
        self.shutdown_tx
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|tx| tx.send(true).is_ok()))
            .unwrap_or(false)
    }

    pub fn set_sysproxy_snapshot_path(&self, path: PathBuf) {
        if let Ok(mut guard) = self.sysproxy_snapshot_path.lock() {
            *guard = path;
        }
    }

    pub fn sysproxy_snapshot_path(&self) -> PathBuf {
        self.sysproxy_snapshot_path
            .lock()
            .map(|g| g.clone())
            .unwrap_or_else(|_| std::env::temp_dir().join("flx-sysproxy-snapshot.json"))
    }

    pub fn set_uds_socket_path(&self, path: PathBuf) {
        if let Ok(mut guard) = self.uds_socket_path.lock() {
            *guard = Some(path);
        }
    }

    pub fn uds_socket_path(&self) -> Option<PathBuf> {
        self.uds_socket_path.lock().ok().and_then(|g| g.clone())
    }

    /// Start the optional single-port Mixed inbound bound strictly to a loopback `bind_addr`.
    pub async fn start_mixed_inbound(&self, bind_addr: SocketAddr) -> std::io::Result<SocketAddr> {
        if !bind_addr.ip().is_loopback() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                format!("mixed inbound refuses non-loopback bind address {bind_addr}"),
            ));
        }
        let snap = self.cp.routing_snapshot().await;
        let outbounds = build_outbound_map(&snap.nodes);
        let groups = build_region_member_groups(&snap.nodes);
        self.kill_switch.set_armed(snap.kill_switch);
        let conn_hook = Arc::clone(&self.conn_tracker) as Arc<dyn flx_core::ProxyConnHook>;
        let mut initial =
            MixedRoutingState::new(snap.engine, snap.mode, snap.selected_outbound, outbounds)
                .with_outbound_groups(groups)
                .with_adaptive_scorer(Arc::clone(&self.adaptive_scorer))
                .with_dns_engine(Arc::clone(&self.dns))
                .with_conn_hook(conn_hook);
        initial.latency_cache = self.latency_cache.read().await.clone();
        let handle =
            MixedInboundHandle::start(bind_addr, initial, self.kill_switch.clone()).await?;
        let listen = handle.listen_addr;
        *self.mixed.write().await = Some(handle);
        self.iceberg.set_active_mixed_port(listen.port());
        Ok(listen)
    }

    /// Snapshot the current compiled `RuleSet` from authoritative `ControlPlane` state.
    pub async fn current_ruleset(&self) -> RuleSet {
        let snap = self.cp.routing_snapshot().await;
        RuleSet::new(
            snap.engine,
            snap.mode,
            snap.selected_outbound,
            snap.state_version,
        )
    }

    /// Compare `old_ruleset` against the latest `ControlPlane` routing snapshot and selectively
    /// close ONLY active `conn_tracker` connections whose routing decision actually changed.
    pub async fn reconcile_selective_disconnect(
        &self,
        old_ruleset: &RuleSet,
    ) -> SelectiveDisconnectReport {
        let new_ruleset = self.current_ruleset().await;
        let (diff, closed) = self
            .conn_tracker
            .reconcile_route_diff(old_ruleset, &new_ruleset);
        let _ = self.active_ruleset.swap_and_diff(new_ruleset, &[]);
        SelectiveDisconnectReport {
            closed_affected_conns: closed.len(),
            preserved_conns: diff.preserved_count(),
            closed_conn_ids: closed,
        }
    }

    /// Reconcile the live Mixed inbound against the latest `ControlPlane` routing snapshot,
    /// triggering selective connection invalidation (only disconnecting connections whose route changed).
    pub async fn reconcile_mixed_routing(&self) -> Option<InvalidationReport> {
        let snap = self.cp.routing_snapshot().await;
        self.kill_switch.set_armed(snap.kill_switch);
        let outbounds = build_outbound_map(&snap.nodes);
        let groups = build_region_member_groups(&snap.nodes);
        let latency_snap = self.latency_cache.read().await.clone();
        let guard = self.mixed.read().await;
        if let Some(ref handle) = *guard {
            handle.update_latency_cache(latency_snap).await;
            let report = handle
                .update_routing_with_groups(
                    snap.engine,
                    snap.mode,
                    snap.selected_outbound,
                    Some(outbounds),
                    Some(groups),
                )
                .await;
            return Some(report);
        }
        None
    }

    pub async fn mixed_status(&self) -> Option<MixedInboundStatus> {
        self.mixed.read().await.as_ref().map(|h| h.status())
    }
    pub async fn traffic_stats(&self) -> TrafficStats {
        self.mixed
            .read()
            .await
            .as_ref()
            .map(|h| h.traffic().stats())
            .unwrap_or_default()
    }
    pub async fn list_connections(&self) -> Vec<TrafficConnectionRecord> {
        self.mixed
            .read()
            .await
            .as_ref()
            .map(|h| h.traffic().list_connections())
            .unwrap_or_default()
    }
    pub async fn shutdown_mixed(&self) {
        if let Some(h) = self.mixed.write().await.take() {
            h.shutdown().await;
        }
        self.iceberg.set_active_mixed_port(0);
    }

    /// Start the optional loopback HTTP/HTTPS capture & rewrite proxy.
    pub async fn start_capture_proxy(&self, bind_addr: SocketAddr) -> std::io::Result<SocketAddr> {
        let handle = CaptureProxyHandle::start(bind_addr, Arc::clone(&self.capture)).await?;
        let listen = handle.listen_addr;
        *self.capture_proxy.write().await = Some(handle);
        Ok(listen)
    }

    pub async fn shutdown_capture_proxy(&self) {
        if let Some(h) = self.capture_proxy.write().await.take() {
            h.shutdown().await;
        }
    }
}

pub(crate) fn build_outbound_map(nodes: &[OutboundNode]) -> HashMap<String, Arc<dyn Outbound>> {
    nodes
        .iter()
        .map(|n| (n.name.clone(), build_proto_outbound(n)))
        .collect()
}
