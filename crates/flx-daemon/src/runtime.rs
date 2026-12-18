use std::collections::{HashMap, HashSet};
use std::io::{Error, ErrorKind};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use flx_capture::{
    InvalidationReport, KillSwitch, MixedInboundHandle, MixedInboundStatus, MixedRoutingState,
    OsSysProxyDriver, ProxyEndpoint, ProxySnapshot, ProxySnapshotFile, SceneManager,
    SysProxyDriver, SysProxyManager, TrafficConnectionRecord, TrafficStats,
    is_sysproxy_dry_run_env,
};
use flx_core::{
    AdaptiveNodeScorer, ControlPlane, Outbound, OutboundNode, ProtocolLadder, SubscriptionMeta,
    UnifiedDnsEngine, WifiGuardPolicy, build_region_member_groups,
};
use flx_heal::SelfHealEngine;
use flx_mesh::MeshEngine;
use flx_proto::{EwmaConfig, EwmaFailoverGroup, build_proto_outbound};
use tokio::sync::RwLock;

use crate::feedback_state::FeedbackRuntime;
use crate::iceberg_state::IcebergRuntimeState;
use crate::sync_pipe::SyncPipeManager;
use crate::transfer_runtime::TransferRuntime;
use crate::tunnel::TunnelManager;
use crate::wave18_state::Wave18State;

/// Result of toggling system proxy via `sysproxy.apply`.
#[derive(Debug, Clone)]
pub struct SysProxyApplyOutcome {
    pub enabled: bool,
    pub mixed_listen: Option<String>,
    pub active_services: Vec<String>,
    pub snapshot_exists: bool,
    pub dry_run: bool,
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
    pub heal: Arc<RwLock<SelfHealEngine>>,
    pub sysproxy: Arc<Mutex<Option<SysProxyManager>>>,
    pub sysproxy_snapshot_path: Arc<Mutex<PathBuf>>,
    pub latency_cache: Arc<RwLock<HashMap<String, u64>>>,
    pub failed_nodes: Arc<RwLock<HashSet<String>>>,
    pub adaptive_scorer: Arc<AdaptiveNodeScorer>,
    pub protocol_ladder: Arc<ProtocolLadder>,
    pub dns: Arc<UnifiedDnsEngine>,
    pub subscriptions: Arc<RwLock<Vec<SubscriptionMeta>>>,
    pub subscriptions_path: Arc<Mutex<Option<PathBuf>>>,
    pub wifi_guard: Arc<RwLock<WifiGuardPolicy>>,
    pub wifi_guard_path: Arc<Mutex<Option<PathBuf>>>,
    pub transfer: Arc<TransferRuntime>,
    pub tunnels: Arc<TunnelManager>,
    pub sync_pipe: Arc<SyncPipeManager>,
    pub wave18: Arc<Wave18State>,
    pub wave31: Arc<crate::handlers_wave31_circle_group::Wave31State>,
    pub brain: Arc<crate::handlers_wave46_brain::BrainRuntimeState>,
    pub feedback: Arc<FeedbackRuntime>,
    pub iceberg: Arc<IcebergRuntimeState>,
    allow_loopback_sub_fetch: Arc<AtomicBool>,
    sysproxy_dry_run: Arc<AtomicBool>,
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
            heal: Arc::new(RwLock::new(SelfHealEngine::default())),
            sysproxy: Arc::new(Mutex::new(None)),
            sysproxy_snapshot_path: Arc::new(Mutex::new(
                std::env::temp_dir().join("flx-sysproxy-snapshot.json"),
            )),
            latency_cache: Arc::new(RwLock::new(HashMap::new())),
            failed_nodes: Arc::new(RwLock::new(HashSet::new())),
            adaptive_scorer: Arc::new(AdaptiveNodeScorer::new()),
            protocol_ladder: Arc::new(ProtocolLadder::new()),
            dns,
            subscriptions: Arc::new(RwLock::new(Vec::new())),
            subscriptions_path: Arc::new(Mutex::new(None)),
            wifi_guard: Arc::new(RwLock::new(WifiGuardPolicy::default())),
            wifi_guard_path: Arc::new(Mutex::new(None)),
            transfer: Arc::new(TransferRuntime::default()),
            tunnels: Arc::new(TunnelManager::new()),
            sync_pipe: Arc::new(SyncPipeManager::new()),
            wave18: Arc::new(Wave18State::default()),
            wave31: Arc::new(crate::handlers_wave31_circle_group::Wave31State::default()),
            brain: Arc::new(crate::handlers_wave46_brain::BrainRuntimeState::default()),
            feedback: Arc::new(FeedbackRuntime::default()),
            iceberg,
            allow_loopback_sub_fetch: Arc::new(AtomicBool::new(false)),
            sysproxy_dry_run: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn set_allow_loopback_sub_fetch_for_test(&self, allow: bool) {
        self.allow_loopback_sub_fetch
            .store(allow, Ordering::Relaxed);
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

    /// Explicitly enable live OS system proxy pointing at `mixed_addr` with crash-safe `0600` snapshot.
    /// Only invoked when the daemon is explicitly started with `--sysproxy`.
    pub fn enable_os_sysproxy(
        &self,
        mixed_addr: SocketAddr,
        service_name: Option<String>,
    ) -> std::io::Result<bool> {
        let explicit_svc = service_name
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let driver = Arc::new(OsSysProxyDriver::live(
            explicit_svc.clone().unwrap_or_else(|| "auto".to_string()),
        ));
        let resolved_svc =
            explicit_svc.or_else(|| driver.probe_live().ok().map(|p| p.service_name));
        let snap_file = ProxySnapshotFile::new(self.sysproxy_snapshot_path());
        let mut mgr = SysProxyManager::with_snapshot_file(driver, true, snap_file, resolved_svc);
        let endpoint = default_proxy_endpoint(mixed_addr);
        let mutated = mgr.enable_and_snapshot(endpoint)?;
        if let Ok(mut guard) = self.sysproxy.lock() {
            *guard = Some(mgr);
        }
        Ok(mutated)
    }

    /// Toggle OS system proxy on (`enable == true`) or off (`enable == false`).
    /// Honors `set_sysproxy_dry_run(true)` and `FLX_SYSPROXY_DRY_RUN=1` so tests never mutate host OS.
    pub fn apply_sysproxy(
        &self,
        enable: bool,
        mixed_addr: Option<SocketAddr>,
        service_name: Option<String>,
    ) -> std::io::Result<SysProxyApplyOutcome> {
        let dry_run = self.is_sysproxy_dry_run();
        let explicit_svc = service_name
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let svc_arg = explicit_svc.clone().unwrap_or_else(|| "auto".to_string());
        let probe = OsSysProxyDriver::read_only(&svc_arg).probe_live().ok();
        let active_services = probe
            .as_ref()
            .map(|p| p.detected_services.clone())
            .unwrap_or_default();
        let resolved_svc = explicit_svc
            .clone()
            .or_else(|| probe.map(|p| p.service_name));
        let snap_path = self.sysproxy_snapshot_path();
        let snap_file = ProxySnapshotFile::new(&snap_path);

        if enable {
            let addr = mixed_addr.ok_or_else(|| {
                Error::new(
                    ErrorKind::InvalidInput,
                    "mixed inbound is not running; cannot enable system proxy",
                )
            })?;
            let endpoint = default_proxy_endpoint(addr);
            let mut guard = self
                .sysproxy
                .lock()
                .map_err(|_| Error::other("sysproxy mutex poisoned"))?;
            if let Some(ref mut existing) = *guard {
                existing.enable_and_snapshot(endpoint)?;
            } else {
                let driver: Arc<dyn SysProxyDriver> = if dry_run {
                    Arc::new(OsSysProxyDriver::read_only(&svc_arg))
                } else {
                    Arc::new(OsSysProxyDriver::live(&svc_arg))
                };
                let target_services = if let Some(ref explicit) = explicit_svc {
                    vec![explicit.clone()]
                } else if !active_services.is_empty() {
                    active_services.clone()
                } else {
                    resolved_svc.iter().cloned().collect()
                };
                let mut mgr = SysProxyManager::with_snapshot_file(
                    driver,
                    true,
                    snap_file.clone(),
                    resolved_svc,
                )
                .with_service_names(target_services);
                mgr.enable_and_snapshot(endpoint)?;
                *guard = Some(mgr);
            }
            drop(guard);
            let snapshot_exists = snap_file.load().ok().flatten().is_some();
            return Ok(SysProxyApplyOutcome {
                enabled: true,
                mixed_listen: Some(addr.to_string()),
                active_services,
                snapshot_exists,
                dry_run,
            });
        }

        let active_mgr = self.sysproxy.lock().ok().and_then(|mut g| g.take());
        let mut restored_services = active_services;
        if let Some(mut mgr) = active_mgr {
            let _ = mgr.disable_or_restore()?;
        } else if let Some(record) = snap_file.load()? {
            // P2-2: Strictly restore every service recorded in ProxySnapshotFile after daemon restart.
            let saved_services = record.resolved_services();
            for svc in &saved_services {
                let driver = if dry_run {
                    OsSysProxyDriver::read_only(svc)
                } else {
                    OsSysProxyDriver::live(svc)
                };
                driver.restore_snapshot(&record.original_snapshot)?;
            }
            let _ = snap_file.remove()?;
            restored_services = saved_services;
        } else {
            let driver = if dry_run {
                OsSysProxyDriver::read_only(&svc_arg)
            } else {
                OsSysProxyDriver::live(&svc_arg)
            };
            driver.restore_snapshot(&ProxySnapshot::default())?;
        }
        let snapshot_exists = snap_file.load().ok().flatten().is_some();
        Ok(SysProxyApplyOutcome {
            enabled: false,
            mixed_listen: mixed_addr.map(|a| a.to_string()),
            active_services: restored_services,
            snapshot_exists,
            dry_run,
        })
    }

    /// Restore OS system proxy settings if active in-memory or present in crash-recovery snapshot file.
    pub fn restore_sysproxy(&self) -> std::io::Result<bool> {
        let dry_run = self.is_sysproxy_dry_run();
        let active_mgr = self.sysproxy.lock().ok().and_then(|mut g| g.take());
        if let Some(mut mgr) = active_mgr {
            return mgr.restore();
        }
        let snap_file = ProxySnapshotFile::new(self.sysproxy_snapshot_path());
        if let Some(record) = snap_file.load()? {
            for svc in record.resolved_services() {
                let driver = if dry_run {
                    OsSysProxyDriver::read_only(&svc)
                } else {
                    OsSysProxyDriver::live(&svc)
                };
                driver.restore_snapshot(&record.original_snapshot)?;
            }
            snap_file.remove()?;
            return Ok(true);
        }
        Ok(false)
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
        let mut initial =
            MixedRoutingState::new(snap.engine, snap.mode, snap.selected_outbound, outbounds)
                .with_outbound_groups(groups)
                .with_adaptive_scorer(Arc::clone(&self.adaptive_scorer))
                .with_dns_engine(Arc::clone(&self.dns));
        initial.latency_cache = self.latency_cache.read().await.clone();
        let handle =
            MixedInboundHandle::start(bind_addr, initial, self.kill_switch.clone()).await?;
        let listen = handle.listen_addr;
        *self.mixed.write().await = Some(handle);
        self.iceberg.set_active_mixed_port(listen.port());
        Ok(listen)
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
}

pub(crate) fn build_outbound_map(nodes: &[OutboundNode]) -> HashMap<String, Arc<dyn Outbound>> {
    nodes
        .iter()
        .map(|n| (n.name.clone(), build_proto_outbound(n)))
        .collect()
}

fn default_proxy_endpoint(addr: SocketAddr) -> ProxyEndpoint {
    ProxyEndpoint {
        host: addr.ip().to_string(),
        port: addr.port(),
        bypass: ["127.0.0.1", "localhost", "::1", "*.local"]
            .into_iter()
            .map(String::from)
            .collect(),
    }
}
