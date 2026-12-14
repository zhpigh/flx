use std::fmt;
use std::io::Error;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

pub use crate::sysproxy_os::{
    OsPlatform, OsSysProxyDriver, OsSysProxyProbe, enable_commands_for_platform,
    is_sysproxy_dry_run_env, parse_linux_gsettings_proxy, parse_macos_bypass_output,
    parse_macos_network_services, parse_macos_proxy_output, parse_windows_reg_proxy,
    restore_commands_for_platform,
};
pub use crate::sysproxy_snapshot::{ProxySnapshotFile, SysProxySnapshotRecord};

/// Single OS proxy endpoint configuration (host, port, and bypass list).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProxyEndpoint {
    pub host: String,
    pub port: u16,
    pub bypass: Vec<String>,
}

/// Complete atomic snapshot of system HTTP / HTTPS / SOCKS proxy settings.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ProxySnapshot {
    pub http: Option<ProxyEndpoint>,
    pub https: Option<ProxyEndpoint>,
    pub socks: Option<ProxyEndpoint>,
    pub captured_at_ms: u64,
}

impl ProxySnapshot {
    pub fn matches_endpoint(&self, endpoint: &ProxyEndpoint) -> bool {
        self.http.as_ref() == Some(endpoint)
            && self.https.as_ref() == Some(endpoint)
            && self.socks.as_ref() == Some(endpoint)
    }
}

/// Result of a Proxy Guard integrity check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GuardCheckResult {
    Inactive,
    Intact,
    TamperedDetected,
    TamperedAndRestored,
}

/// Cross-platform abstraction for reading/writing OS system proxy settings
/// (macOS `networksetup`/SystemConfiguration, Windows WinINet, Linux `gsettings`/env).
pub trait SysProxyDriver: Send + Sync + fmt::Debug {
    fn platform_name(&self) -> &'static str;
    fn read_current(&self) -> Result<ProxySnapshot, Error>;
    fn apply_endpoint(&self, endpoint: &ProxyEndpoint) -> Result<(), Error>;
    fn restore_snapshot(&self, snapshot: &ProxySnapshot) -> Result<(), Error>;
}

/// Stateful in-memory driver for deterministic snapshot, idempotency, tamper-guard, and restore testing.
#[derive(Debug, Clone)]
pub struct InMemorySysProxyDriver {
    state: Arc<Mutex<ProxySnapshot>>,
    apply_calls: Arc<Mutex<u64>>,
    restore_calls: Arc<Mutex<u64>>,
}

impl InMemorySysProxyDriver {
    pub fn new(initial: ProxySnapshot) -> Self {
        Self {
            state: Arc::new(Mutex::new(initial)),
            apply_calls: Arc::new(Mutex::new(0)),
            restore_calls: Arc::new(Mutex::new(0)),
        }
    }

    /// Simulate an external app overwriting the OS system proxy settings.
    pub fn simulate_external_tamper(&self, rogue: ProxySnapshot) {
        if let Ok(mut guard) = self.state.lock() {
            *guard = rogue;
        }
    }

    pub fn current_snapshot(&self) -> ProxySnapshot {
        self.state.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn apply_call_count(&self) -> u64 {
        self.apply_calls.lock().map(|g| *g).unwrap_or(0)
    }

    pub fn restore_call_count(&self) -> u64 {
        self.restore_calls.lock().map(|g| *g).unwrap_or(0)
    }
}

impl SysProxyDriver for InMemorySysProxyDriver {
    fn platform_name(&self) -> &'static str {
        "in_memory_driver"
    }

    fn read_current(&self) -> Result<ProxySnapshot, Error> {
        Ok(self.current_snapshot())
    }

    fn apply_endpoint(&self, endpoint: &ProxyEndpoint) -> Result<(), Error> {
        if let Ok(mut guard) = self.state.lock() {
            guard.http = Some(endpoint.clone());
            guard.https = Some(endpoint.clone());
            guard.socks = Some(endpoint.clone());
            guard.captured_at_ms = unix_now_ms();
        }
        if let Ok(mut cnt) = self.apply_calls.lock() {
            *cnt += 1;
        }
        Ok(())
    }

    fn restore_snapshot(&self, snapshot: &ProxySnapshot) -> Result<(), Error> {
        if let Ok(mut guard) = self.state.lock() {
            *guard = snapshot.clone();
        }
        if let Ok(mut cnt) = self.restore_calls.lock() {
            *cnt += 1;
        }
        Ok(())
    }
}

/// Atomic system proxy lifecycle manager with crash-safe `0600` snapshot file persistence,
/// idempotent apply, Proxy Guard tamper detection, and exact original-state restoration on exit.
#[derive(Debug)]
pub struct SysProxyManager {
    driver: Arc<dyn SysProxyDriver>,
    original_snapshot: Option<ProxySnapshot>,
    desired_endpoint: Option<ProxyEndpoint>,
    snapshot_file: Option<ProxySnapshotFile>,
    service_name: Option<String>,
    service_names: Vec<String>,
    auto_heal: bool,
    tamper_events: u64,
}

impl SysProxyManager {
    pub fn new(driver: Arc<dyn SysProxyDriver>, auto_heal: bool) -> Self {
        Self {
            driver,
            original_snapshot: None,
            desired_endpoint: None,
            snapshot_file: None,
            service_name: None,
            service_names: Vec::new(),
            auto_heal,
            tamper_events: 0,
        }
    }

    pub fn with_snapshot_file(
        driver: Arc<dyn SysProxyDriver>,
        auto_heal: bool,
        snapshot_file: ProxySnapshotFile,
        service_name: Option<String>,
    ) -> Self {
        Self {
            driver,
            original_snapshot: None,
            desired_endpoint: None,
            snapshot_file: Some(snapshot_file),
            service_name,
            service_names: Vec::new(),
            auto_heal,
            tamper_events: 0,
        }
    }

    pub fn with_service_names(mut self, service_names: Vec<String>) -> Self {
        self.service_names = service_names;
        self
    }

    /// Capture an atomic snapshot (once), persist it to `snapshot_file` (`0600`) before mutating OS
    /// (NEVER overwriting an already-existing snapshot file on double-enable/restart),
    /// and apply `endpoint` idempotently. Returns `Ok(true)` if OS settings were mutated.
    pub fn enable_and_snapshot(&mut self, endpoint: ProxyEndpoint) -> Result<bool, Error> {
        let current = self.driver.read_current()?;
        let existing_disk = match self.snapshot_file {
            Some(ref file) => file.load()?,
            None => None,
        };
        if let Some(existing) = existing_disk {
            if self.original_snapshot.is_none() {
                self.original_snapshot = Some(existing.original_snapshot);
            }
        } else {
            if self.original_snapshot.is_none() {
                self.original_snapshot = Some(current.clone());
            }
            if let Some(ref file) = self.snapshot_file
                && let Some(ref orig) = self.original_snapshot
            {
                let mut service_names = self.service_names.clone();
                if service_names.is_empty()
                    && let Some(ref svc) = self.service_name
                {
                    service_names.push(svc.clone());
                }
                let record = SysProxySnapshotRecord {
                    platform: self.driver.platform_name().to_string(),
                    service_name: self.service_name.clone(),
                    service_names,
                    original_snapshot: orig.clone(),
                    applied_endpoint: Some(endpoint.clone()),
                    active: true,
                    updated_at_ms: unix_now_ms(),
                };
                file.save_atomic(&record)?;
            }
        }
        self.desired_endpoint = Some(endpoint.clone());
        if current.matches_endpoint(&endpoint) {
            return Ok(false);
        }
        self.driver.apply_endpoint(&endpoint)?;
        Ok(true)
    }

    /// Proxy Guard: verify live OS settings still match our desired endpoint; heal if tampered.
    pub fn check_guard(&mut self) -> Result<GuardCheckResult, Error> {
        let Some(ref desired) = self.desired_endpoint else {
            return Ok(GuardCheckResult::Inactive);
        };
        let current = self.driver.read_current()?;
        if current.matches_endpoint(desired) {
            return Ok(GuardCheckResult::Intact);
        }
        self.tamper_events += 1;
        if self.auto_heal {
            self.driver.apply_endpoint(desired)?;
            Ok(GuardCheckResult::TamperedAndRestored)
        } else {
            Ok(GuardCheckResult::TamperedDetected)
        }
    }

    /// Restore the exact original `ProxySnapshot` captured prior to `enable_and_snapshot` and clear snapshot file.
    pub fn restore(&mut self) -> Result<bool, Error> {
        let orig = if let Some(ref file) = self.snapshot_file
            && let Some(record) = file.load()?
        {
            self.original_snapshot = None;
            Some(record.original_snapshot)
        } else {
            self.original_snapshot.take()
        };
        let Some(orig) = orig else {
            self.desired_endpoint = None;
            return Ok(false);
        };
        self.desired_endpoint = None;
        self.driver.restore_snapshot(&orig)?;
        if let Some(ref file) = self.snapshot_file {
            let _ = file.remove();
        }
        Ok(true)
    }

    /// Restore from snapshot if present, otherwise explicitly disable web/secureweb/socks proxy.
    pub fn disable_or_restore(&mut self) -> Result<bool, Error> {
        if self.restore()? {
            return Ok(true);
        }
        self.driver.restore_snapshot(&ProxySnapshot::default())?;
        Ok(false)
    }

    /// Crash-recovery helper: restore original OS settings from a persisted `ProxySnapshotFile`.
    pub fn restore_from_snapshot_file(
        driver: &dyn SysProxyDriver,
        file: &ProxySnapshotFile,
    ) -> Result<bool, Error> {
        let Some(record) = file.load()? else {
            return Ok(false);
        };
        driver.restore_snapshot(&record.original_snapshot)?;
        file.remove()?;
        Ok(true)
    }

    pub fn is_active(&self) -> bool {
        self.desired_endpoint.is_some()
    }

    pub fn desired_endpoint(&self) -> Option<&ProxyEndpoint> {
        self.desired_endpoint.as_ref()
    }

    pub fn tamper_event_count(&self) -> u64 {
        self.tamper_events
    }

    pub fn platform(&self) -> &'static str {
        self.driver.platform_name()
    }
}

impl Drop for SysProxyManager {
    fn drop(&mut self) {
        let _ = self.restore();
    }
}

pub(crate) fn unix_now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
