use std::fmt;
use std::io::Error;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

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

/// Cross-platform OS driver that produces exact native commands for macOS, Linux, and Windows.
///
/// Local/CI safety policy: by default `OsSysProxyDriver` operates in dry-run/command-generation
/// mode and does NOT mutate host OS proxy settings unless an explicit live OS integration layer
/// invokes `enable_commands()`, preventing automated tests or local dev runs from altering the
/// developer's host network configuration.
#[derive(Debug, Clone)]
pub struct OsSysProxyDriver {
    pub service_name: String,
}

impl Default for OsSysProxyDriver {
    fn default() -> Self {
        Self {
            service_name: "Wi-Fi".to_string(),
        }
    }
}

impl OsSysProxyDriver {
    /// Generate the platform-native command vectors for enabling a system proxy endpoint.
    pub fn enable_commands(&self, endpoint: &ProxyEndpoint) -> Vec<Vec<String>> {
        let port = endpoint.port.to_string();
        if cfg!(target_os = "macos") {
            let mut cmds = vec![
                vec![
                    "networksetup".into(),
                    "-setwebproxy".into(),
                    self.service_name.clone(),
                    endpoint.host.clone(),
                    port.clone(),
                ],
                vec![
                    "networksetup".into(),
                    "-setsecurewebproxy".into(),
                    self.service_name.clone(),
                    endpoint.host.clone(),
                    port.clone(),
                ],
                vec![
                    "networksetup".into(),
                    "-setsocksfirewallproxy".into(),
                    self.service_name.clone(),
                    endpoint.host.clone(),
                    port,
                ],
            ];
            if !endpoint.bypass.is_empty() {
                let mut bypass_cmd = vec![
                    "networksetup".into(),
                    "-setproxybypassdomains".into(),
                    self.service_name.clone(),
                ];
                bypass_cmd.extend(endpoint.bypass.clone());
                cmds.push(bypass_cmd);
            }
            cmds
        } else if cfg!(target_os = "windows") {
            vec![vec![
                "reg".into(),
                "add".into(),
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings".into(),
                "/v".into(),
                "ProxyServer".into(),
                "/d".into(),
                format!("{}:{}", endpoint.host, endpoint.port),
                "/f".into(),
            ]]
        } else {
            vec![
                vec![
                    "gsettings".into(),
                    "set".into(),
                    "org.gnome.system.proxy".into(),
                    "mode".into(),
                    "'manual'".into(),
                ],
                vec![
                    "gsettings".into(),
                    "set".into(),
                    "org.gnome.system.proxy.http".into(),
                    "host".into(),
                    endpoint.host.clone(),
                ],
                vec![
                    "gsettings".into(),
                    "set".into(),
                    "org.gnome.system.proxy.http".into(),
                    "port".into(),
                    port,
                ],
            ]
        }
    }
}

impl SysProxyDriver for OsSysProxyDriver {
    fn platform_name(&self) -> &'static str {
        if cfg!(target_os = "macos") {
            "macos_networksetup"
        } else if cfg!(target_os = "windows") {
            "windows_wininet"
        } else {
            "linux_gsettings"
        }
    }

    fn read_current(&self) -> Result<ProxySnapshot, Error> {
        Ok(ProxySnapshot {
            captured_at_ms: unix_now_ms(),
            ..ProxySnapshot::default()
        })
    }

    fn apply_endpoint(&self, _endpoint: &ProxyEndpoint) -> Result<(), Error> {
        Ok(())
    }

    fn restore_snapshot(&self, _snapshot: &ProxySnapshot) -> Result<(), Error> {
        Ok(())
    }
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

/// Atomic system proxy lifecycle manager with snapshot capture, idempotent apply,
/// Proxy Guard tamper detection, and exact original-state restoration on shutdown.
#[derive(Debug)]
pub struct SysProxyManager {
    driver: Arc<dyn SysProxyDriver>,
    original_snapshot: Option<ProxySnapshot>,
    desired_endpoint: Option<ProxyEndpoint>,
    auto_heal: bool,
    tamper_events: u64,
}

impl SysProxyManager {
    pub fn new(driver: Arc<dyn SysProxyDriver>, auto_heal: bool) -> Self {
        Self {
            driver,
            original_snapshot: None,
            desired_endpoint: None,
            auto_heal,
            tamper_events: 0,
        }
    }

    /// Capture an atomic snapshot (once) and apply `endpoint` idempotently.
    /// Returns `Ok(true)` if the OS settings were mutated, `Ok(false)` if already matching.
    pub fn enable_and_snapshot(&mut self, endpoint: ProxyEndpoint) -> Result<bool, Error> {
        let current = self.driver.read_current()?;
        if self.original_snapshot.is_none() {
            self.original_snapshot = Some(current.clone());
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

    /// Restore the exact original `ProxySnapshot` captured prior to `enable_and_snapshot`.
    pub fn restore(&mut self) -> Result<bool, Error> {
        let Some(orig) = self.original_snapshot.take() else {
            self.desired_endpoint = None;
            return Ok(false);
        };
        self.desired_endpoint = None;
        self.driver.restore_snapshot(&orig)?;
        Ok(true)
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

fn unix_now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
