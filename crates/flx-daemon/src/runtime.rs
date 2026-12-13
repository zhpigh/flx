use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use flx_capture::{
    InvalidationReport, KillSwitch, MixedInboundHandle, MixedInboundStatus, MixedRoutingState,
    OsSysProxyDriver, ProxyEndpoint, ProxySnapshotFile, SceneManager, SysProxyManager,
};
use flx_core::{ControlPlane, Outbound, OutboundNode};
use flx_heal::SelfHealEngine;
use flx_mesh::MeshEngine;
use flx_proto::{EwmaConfig, EwmaFailoverGroup, build_proto_outbound};
use tokio::sync::RwLock;

/// Shared daemon runtime bundling `ControlPlane` with capture, EWMA, Kill Switch, Scene,
/// SysProxy lifecycle, Mesh, and Heal state.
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
}

impl DaemonRuntime {
    pub fn new(cp: ControlPlane) -> Self {
        Self {
            cp,
            mixed: Arc::new(RwLock::new(None)),
            ewma: Arc::new(RwLock::new(EwmaFailoverGroup::new(
                EwmaConfig::default(),
                Vec::new(),
            ))),
            kill_switch: KillSwitch::new(true, true),
            scene: Arc::new(RwLock::new(SceneManager::default())),
            mesh: Arc::new(RwLock::new(MeshEngine::default())),
            heal: Arc::new(RwLock::new(SelfHealEngine::default())),
            sysproxy: Arc::new(Mutex::new(None)),
            sysproxy_snapshot_path: Arc::new(Mutex::new(
                std::env::temp_dir().join("flx-sysproxy-snapshot.json"),
            )),
        }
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
        let endpoint = ProxyEndpoint {
            host: mixed_addr.ip().to_string(),
            port: mixed_addr.port(),
            bypass: vec![
                "127.0.0.1".into(),
                "localhost".into(),
                "::1".into(),
                "*.local".into(),
            ],
        };
        let mutated = mgr.enable_and_snapshot(endpoint)?;
        if let Ok(mut guard) = self.sysproxy.lock() {
            *guard = Some(mgr);
        }
        Ok(mutated)
    }

    /// Restore OS system proxy settings if active in-memory or present in crash-recovery snapshot file.
    pub fn restore_sysproxy(&self) -> std::io::Result<bool> {
        let active_mgr = self.sysproxy.lock().ok().and_then(|mut g| g.take());
        if let Some(mut mgr) = active_mgr {
            return mgr.restore();
        }
        let snap_file = ProxySnapshotFile::new(self.sysproxy_snapshot_path());
        if let Some(record) = snap_file.load()? {
            let svc = record
                .service_name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("auto");
            let driver = OsSysProxyDriver::live(svc);
            return SysProxyManager::restore_from_snapshot_file(&driver, &snap_file);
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
        self.kill_switch.set_armed(snap.kill_switch);
        let initial =
            MixedRoutingState::new(snap.engine, snap.mode, snap.selected_outbound, outbounds);
        let handle =
            MixedInboundHandle::start(bind_addr, initial, self.kill_switch.clone()).await?;
        let listen = handle.listen_addr;
        *self.mixed.write().await = Some(handle);
        Ok(listen)
    }

    /// Reconcile the live Mixed inbound against the latest `ControlPlane` routing snapshot,
    /// triggering selective connection invalidation (only disconnecting connections whose route changed).
    pub async fn reconcile_mixed_routing(&self) -> Option<InvalidationReport> {
        let snap = self.cp.routing_snapshot().await;
        self.kill_switch.set_armed(snap.kill_switch);
        let outbounds = build_outbound_map(&snap.nodes);
        let guard = self.mixed.read().await;
        if let Some(ref handle) = *guard {
            let report = handle
                .update_routing_and_reconcile(
                    snap.engine,
                    snap.mode,
                    snap.selected_outbound,
                    Some(outbounds),
                )
                .await;
            return Some(report);
        }
        None
    }

    /// Return Mixed inbound runtime status if running.
    pub async fn mixed_status(&self) -> Option<MixedInboundStatus> {
        self.mixed.read().await.as_ref().map(|h| h.status())
    }

    /// Gracefully stop the Mixed inbound if active.
    pub async fn shutdown_mixed(&self) {
        let handle = self.mixed.write().await.take();
        if let Some(h) = handle {
            h.shutdown().await;
        }
    }
}

pub(crate) fn build_outbound_map(nodes: &[OutboundNode]) -> HashMap<String, Arc<dyn Outbound>> {
    let mut map = HashMap::with_capacity(nodes.len());
    for node in nodes {
        map.insert(node.name.clone(), build_proto_outbound(node));
    }
    map
}
