use std::io::Error;
#[cfg(target_os = "macos")]
use std::io::ErrorKind;
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::sysproxy::{ProxyEndpoint, ProxySnapshot, SysProxyDriver, unix_now_ms};
pub use crate::sysproxy_cmds::{
    OsPlatform, enable_commands_for_platform, parse_linux_gsettings_proxy,
    parse_macos_bypass_output, parse_macos_network_services, parse_macos_proxy_output,
    parse_windows_reg_proxy, restore_commands_for_platform,
};

/// Returns `true` when `FLX_SYSPROXY_DRY_RUN` is enabled (`1` or `true`), ensuring
/// tests/CI execute snapshot + state-machine paths without mutating host OS proxy settings.
pub fn is_sysproxy_dry_run_env() -> bool {
    std::env::var("FLX_SYSPROXY_DRY_RUN").is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
}

/// Read-only live probe report returned by `OsSysProxyDriver::probe_live()`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OsSysProxyProbe {
    pub platform: String,
    pub service_name: String,
    pub detected_services: Vec<String>,
    pub snapshot: ProxySnapshot,
}

/// Cross-platform OS system proxy driver.
///
/// - **Read path (`read_current` / `probe_live`)**: on macOS executes real read-only
///   `/usr/sbin/networksetup` queries to inspect the host's active network service and proxy state.
/// - **Write path (`apply_endpoint` / `restore_snapshot`)**: guarded by `apply_live` (defaults to
///   `false` so tests and default daemon runs NEVER mutate host OS network settings unless
///   explicitly opted in via `OsSysProxyDriver::live(...)` / `--sysproxy`).
#[derive(Debug, Clone)]
pub struct OsSysProxyDriver {
    pub service_name: String,
    apply_live: bool,
}

impl Default for OsSysProxyDriver {
    fn default() -> Self {
        Self {
            service_name: "Wi-Fi".to_string(),
            apply_live: false,
        }
    }
}

impl OsSysProxyDriver {
    /// Construct a read-only driver (probes real OS state, never mutates host settings).
    pub fn read_only(service_name: impl Into<String>) -> Self {
        Self {
            service_name: service_name.into(),
            apply_live: false,
        }
    }

    /// Construct a live OS driver authorized to execute platform proxy apply/restore commands.
    pub fn live(service_name: impl Into<String>) -> Self {
        Self {
            service_name: service_name.into(),
            apply_live: true,
        }
    }

    pub fn is_live(&self) -> bool {
        self.apply_live
    }

    /// Probe the host's current system proxy state without mutating any OS setting.
    pub fn probe_live(&self) -> Result<OsSysProxyProbe, Error> {
        #[cfg(target_os = "macos")]
        {
            let services = detect_macos_services()?;
            let active_service = select_macos_service(&services, &self.service_name);
            let bypass_raw = run_networksetup(&["-getproxybypassdomains", &active_service])?;
            let bypass = parse_macos_bypass_output(&bypass_raw);
            let http_raw = run_networksetup(&["-getwebproxy", &active_service])?;
            let https_raw = run_networksetup(&["-getsecurewebproxy", &active_service])?;
            let socks_raw = run_networksetup(&["-getsocksfirewallproxy", &active_service])?;
            let snapshot = ProxySnapshot {
                http: parse_macos_proxy_output(&http_raw, &bypass),
                https: parse_macos_proxy_output(&https_raw, &bypass),
                socks: parse_macos_proxy_output(&socks_raw, &bypass),
                captured_at_ms: unix_now_ms(),
            };
            Ok(OsSysProxyProbe {
                platform: self.platform_name().to_string(),
                service_name: active_service,
                detected_services: services,
                snapshot,
            })
        }
        #[cfg(not(target_os = "macos"))]
        {
            Ok(OsSysProxyProbe {
                platform: self.platform_name().to_string(),
                service_name: self.service_name.clone(),
                detected_services: vec![self.service_name.clone()],
                snapshot: ProxySnapshot {
                    captured_at_ms: unix_now_ms(),
                    ..ProxySnapshot::default()
                },
            })
        }
    }

    /// Generate platform-native command vectors for enabling a system proxy endpoint on the host OS.
    pub fn enable_commands(&self, endpoint: &ProxyEndpoint) -> Vec<Vec<String>> {
        enable_commands_for_platform(OsPlatform::host(), &self.service_name, endpoint)
    }

    /// Generate platform-native command vectors for restoring an exact `ProxySnapshot` on the host OS.
    pub fn restore_commands(&self, snapshot: &ProxySnapshot) -> Vec<Vec<String>> {
        restore_commands_for_platform(OsPlatform::host(), &self.service_name, snapshot)
    }
}

impl SysProxyDriver for OsSysProxyDriver {
    fn platform_name(&self) -> &'static str {
        match OsPlatform::host() {
            OsPlatform::MacOs => "macos_networksetup",
            OsPlatform::Windows => "windows_wininet",
            OsPlatform::Linux => "linux_gsettings",
        }
    }

    fn read_current(&self) -> Result<ProxySnapshot, Error> {
        Ok(self.probe_live()?.snapshot)
    }

    fn apply_endpoint(&self, endpoint: &ProxyEndpoint) -> Result<(), Error> {
        if !self.apply_live || is_sysproxy_dry_run_env() {
            return Ok(());
        }
        let service = self.resolve_target_service();
        let cmds = enable_commands_for_platform(OsPlatform::host(), &service, endpoint);
        execute_command_batch(&cmds)
    }

    fn restore_snapshot(&self, snapshot: &ProxySnapshot) -> Result<(), Error> {
        if !self.apply_live || is_sysproxy_dry_run_env() {
            return Ok(());
        }
        let service = self.resolve_target_service();
        let cmds = restore_commands_for_platform(OsPlatform::host(), &service, snapshot);
        execute_command_batch(&cmds)
    }
}

impl OsSysProxyDriver {
    fn resolve_target_service(&self) -> String {
        let trimmed = self.service_name.trim();
        if !trimmed.is_empty() && trimmed != "auto" {
            return trimmed.to_string();
        }
        self.probe_live()
            .map(|p| p.service_name)
            .unwrap_or_else(|_| self.service_name.clone())
    }
}

#[cfg(target_os = "macos")]
fn detect_macos_services() -> Result<Vec<String>, Error> {
    let out = run_networksetup(&["-listallnetworkservices"])?;
    let services = parse_macos_network_services(&out);
    if services.is_empty() {
        return Err(Error::new(
            ErrorKind::NotFound,
            "no active macOS network services found",
        ));
    }
    Ok(services)
}

#[cfg(target_os = "macos")]
fn select_macos_service(services: &[String], preferred: &str) -> String {
    if !preferred.is_empty()
        && preferred != "auto"
        && let Some(found) = services.iter().find(|s| s.eq_ignore_ascii_case(preferred))
    {
        return found.clone();
    }
    for candidate in ["Wi-Fi", "Ethernet", "USB 10/100/1000 LAN"] {
        if let Some(found) = services.iter().find(|s| s.eq_ignore_ascii_case(candidate)) {
            return found.clone();
        }
    }
    services[0].clone()
}

#[cfg(target_os = "macos")]
fn run_networksetup(args: &[&str]) -> Result<String, Error> {
    let output = Command::new("/usr/sbin/networksetup").args(args).output()?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(Error::other(format!(
            "networksetup {:?} failed: {}",
            args,
            stderr.trim()
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn execute_command_batch(cmds: &[Vec<String>]) -> Result<(), Error> {
    for cmd in cmds {
        let Some((bin, args)) = cmd.split_first() else {
            continue;
        };
        let output = Command::new(bin).args(args).output()?;
        if !output.status.success() {
            return Err(Error::other(format!(
                "sysproxy command `{bin}` failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )));
        }
    }
    Ok(())
}
