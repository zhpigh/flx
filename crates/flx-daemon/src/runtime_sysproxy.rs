//! OS system proxy lifecycle helpers for `DaemonRuntime` (crash-safe 0600 snapshot & dry-run).

use std::io::{Error, ErrorKind};
use std::net::SocketAddr;
use std::sync::Arc;

use flx_capture::{
    OsSysProxyDriver, ProxyEndpoint, ProxySnapshot, ProxySnapshotFile, SysProxyDriver,
    SysProxyManager,
};

use super::{DaemonRuntime, SysProxyApplyOutcome};

impl DaemonRuntime {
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
        let mk_driver = |svc: &str| {
            if dry_run {
                OsSysProxyDriver::read_only(svc)
            } else {
                OsSysProxyDriver::live(svc)
            }
        };
        if let Some(mut mgr) = active_mgr {
            let _ = mgr.disable_or_restore()?;
        } else if let Some(record) = snap_file.load()? {
            // P2-2: Strictly restore every service recorded in ProxySnapshotFile after daemon restart.
            let saved_services = record.resolved_services();
            for svc in &saved_services {
                mk_driver(svc).restore_snapshot(&record.original_snapshot)?;
            }
            let _ = snap_file.remove()?;
            restored_services = saved_services;
        } else {
            mk_driver(&svc_arg).restore_snapshot(&ProxySnapshot::default())?;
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
