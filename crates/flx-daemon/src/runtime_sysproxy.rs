//! OS system proxy lifecycle helpers for `DaemonRuntime` (crash-safe 0600 snapshot,
//! graceful exit rollback, startup crash-recovery, dry-run, and isolated test driver).

use std::io::{Error, ErrorKind};
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use flx_capture::{
    OsSysProxyDriver, ProxyEndpoint, ProxySnapshot, ProxySnapshotFile, SysProxyDriver,
    SysProxyManager,
};
use flx_core::{Actor, PlaneContext};

use super::{DaemonRuntime, SysProxyApplyOutcome};

impl DaemonRuntime {
    fn driver_override(&self) -> Option<Arc<dyn SysProxyDriver>> {
        self.sysproxy_driver_override
            .lock()
            .ok()
            .and_then(|g| g.clone())
    }

    fn resolve_sysproxy_driver(&self, svc: &str, dry_run: bool) -> Arc<dyn SysProxyDriver> {
        if let Some(drv) = self.driver_override() {
            return drv;
        }
        if dry_run {
            Arc::new(OsSysProxyDriver::read_only(svc))
        } else {
            Arc::new(OsSysProxyDriver::live(svc))
        }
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
        let svc_arg = explicit_svc.clone().unwrap_or_else(|| "auto".to_string());
        let dry_run = self.is_sysproxy_dry_run();
        let driver = self.resolve_sysproxy_driver(&svc_arg, dry_run);
        let resolved_svc = explicit_svc.or_else(|| {
            if self.driver_override().is_some() {
                Some(driver.platform_name().to_string())
            } else {
                OsSysProxyDriver::read_only(&svc_arg)
                    .probe_live()
                    .ok()
                    .map(|p| p.service_name)
            }
        });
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
    /// Honors isolated driver override, `set_sysproxy_dry_run(true)`, and `FLX_SYSPROXY_DRY_RUN=1`
    /// so tests never mutate host OS `networksetup`.
    pub fn apply_sysproxy(
        &self,
        enable: bool,
        mixed_addr: Option<SocketAddr>,
        service_name: Option<String>,
    ) -> std::io::Result<SysProxyApplyOutcome> {
        let dry_run = self.is_sysproxy_dry_run();
        let has_override = self.driver_override().is_some();
        let explicit_svc = service_name
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let svc_arg = explicit_svc.clone().unwrap_or_else(|| "auto".to_string());
        let (active_services, resolved_svc) = if has_override {
            let svc = explicit_svc
                .clone()
                .unwrap_or_else(|| "isolated-test".to_string());
            (vec![svc.clone()], Some(svc))
        } else {
            let probe = OsSysProxyDriver::read_only(&svc_arg).probe_live().ok();
            let svcs = probe
                .as_ref()
                .map(|p| p.detected_services.clone())
                .unwrap_or_default();
            let resolved = explicit_svc
                .clone()
                .or_else(|| probe.map(|p| p.service_name));
            (svcs, resolved)
        };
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
                let driver = self.resolve_sysproxy_driver(&svc_arg, dry_run);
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
            let saved_services = record.resolved_services();
            if let Some(drv) = self.driver_override() {
                drv.restore_snapshot(&record.original_snapshot)?;
            } else {
                for svc in &saved_services {
                    self.resolve_sysproxy_driver(svc, dry_run)
                        .restore_snapshot(&record.original_snapshot)?;
                }
            }
            let _ = snap_file.remove()?;
            restored_services = saved_services;
        } else {
            self.resolve_sysproxy_driver(&svc_arg, dry_run)
                .restore_snapshot(&ProxySnapshot::default())?;
        }
        let _ = self.dns.flush_cache();
        let snapshot_exists = snap_file.load().ok().flatten().is_some();
        Ok(SysProxyApplyOutcome {
            enabled: false,
            mixed_listen: mixed_addr.map(|a| a.to_string()),
            active_services: restored_services,
            snapshot_exists,
            dry_run,
        })
    }

    /// Restore OS system proxy settings if active in-memory or present in crash-recovery snapshot file,
    /// cleaning up the snapshot file and flushing stale DNS cache entries atomically.
    pub fn restore_sysproxy(&self) -> std::io::Result<bool> {
        let dry_run = self.is_sysproxy_dry_run();
        let active_mgr = self.sysproxy.lock().ok().and_then(|mut g| g.take());
        if let Some(mut mgr) = active_mgr {
            let restored = mgr.restore()?;
            let _ = self.dns.flush_cache();
            return Ok(restored);
        }
        self.restore_from_snapshot_file_inner(dry_run)
    }

    /// Detect and cleanly recover any leftover pre-flx system proxy snapshot left behind by an
    /// unclean daemon crash, preventing host self-lockout on next startup.
    pub fn recover_stale_sysproxy_snapshot(&self) -> std::io::Result<bool> {
        let recovered = self.restore_from_snapshot_file_inner(self.is_sysproxy_dry_run())?;
        if recovered {
            self.sysproxy_startup_recovered
                .store(true, Ordering::Relaxed);
        }
        Ok(recovered)
    }

    pub(crate) async fn audit_startup_sysproxy_recovery(&self) {
        if let Ok(true) = self.recover_stale_sysproxy_snapshot() {
            let path = self.sysproxy_snapshot_path();
            let detail = format!("recovered=true,snapshot={}", path.display());
            let _ = self
                .cp
                .record_audited_mutation(
                    &Actor::Human("system".to_string()),
                    "sysproxy_crash_recovered",
                    "recovered leftover pre-flx sysproxy snapshot on startup",
                    detail,
                    &PlaneContext::default(),
                )
                .await;
        }
    }

    fn restore_from_snapshot_file_inner(&self, dry_run: bool) -> std::io::Result<bool> {
        let snap_file = ProxySnapshotFile::new(self.sysproxy_snapshot_path());
        let Some(record) = snap_file.load()? else {
            return Ok(false);
        };
        if let Some(drv) = self.driver_override() {
            drv.restore_snapshot(&record.original_snapshot)?;
        } else {
            for svc in record.resolved_services() {
                self.resolve_sysproxy_driver(&svc, dry_run)
                    .restore_snapshot(&record.original_snapshot)?;
            }
        }
        snap_file.remove()?;
        let _ = self.dns.flush_cache();
        Ok(true)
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

#[inline(never)]
pub(crate) async fn audit_backup_recovery(
    cp: &flx_core::ControlPlane,
    file: &str,
    action: &str,
    meta: &flx_core::LoadRecoveryMeta,
    log_stderr: bool,
) {
    let detail = if log_stderr {
        let d = format!(
            "file={file},sanitized_fields={},primary_error={}",
            meta.sanitized_fields,
            meta.primary_error.as_deref().unwrap_or("unknown")
        );
        eprintln!("[flx-daemon] RSI #09 recovered {file} from .bak ({d})");
        d
    } else {
        format!("file={file},sanitized_fields={}", meta.sanitized_fields)
    };
    let reason = format!("{file} recovered from .bak");
    let _ = cp
        .record_audited_mutation(
            &Actor::Human("system".to_string()),
            action,
            &reason,
            detail,
            &PlaneContext::default(),
        )
        .await;
}
