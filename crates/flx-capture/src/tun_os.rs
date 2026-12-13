use std::path::Path;
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::tun::{TunBackend, TunConfig};

/// Truthful effective traffic capture mode (never falsely claims `TunActive` without OS privilege).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptureMode {
    TunActive,
    MixedFallback,
    SysProxyFallback,
}

/// Cross-platform OS TUN capability and privilege probe report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TunCapabilityReport {
    pub platform: String,
    pub backend: TunBackend,
    pub privileged: bool,
    pub device_available: bool,
    pub effective_mode: CaptureMode,
    pub reason: String,
}

/// Deterministic result of attempting to open a native OS TUN interface.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum TunOpenOutcome {
    /// OS prerequisites satisfied for native TUN activation (interface configuration ready).
    ReadyForNativeTun {
        interface_name: String,
        report: TunCapabilityReport,
    },
    /// Lacking OS privilege or TUN device; deterministically downgraded to Mixed/SysProxy mode.
    Fallback {
        report: TunCapabilityReport,
        fallback_mode: CaptureMode,
    },
}

/// Probe host OS TUN privilege and device availability in pure safe Rust (0 `unsafe`).
pub fn probe_tun_capability() -> TunCapabilityReport {
    #[cfg(target_os = "macos")]
    {
        let privileged = check_unix_euid_is_root();
        let device_available = Path::new("/System/Library/Extensions").exists();
        probe_tun_capability_with_inputs(
            "macos",
            TunBackend::MacOsUtun,
            privileged,
            device_available,
        )
    }
    #[cfg(target_os = "linux")]
    {
        let device_available = Path::new("/dev/net/tun").exists();
        let privileged = check_linux_cap_net_admin();
        probe_tun_capability_with_inputs(
            "linux",
            TunBackend::LinuxTun,
            privileged,
            device_available,
        )
    }
    #[cfg(target_os = "windows")]
    {
        let device_available = Path::new("wintun.dll").exists()
            || Path::new(r"C:\Windows\System32\wintun.dll").exists();
        let privileged = false;
        probe_tun_capability_with_inputs(
            "windows",
            TunBackend::WindowsWintun,
            privileged,
            device_available,
        )
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        probe_tun_capability_with_inputs("unknown", TunBackend::LinuxTun, false, false)
    }
}

/// Pure deterministic capability classifier testable across all platforms and privilege levels.
pub fn probe_tun_capability_with_inputs(
    platform: &'static str,
    backend: TunBackend,
    privileged: bool,
    device_available: bool,
) -> TunCapabilityReport {
    if privileged && device_available {
        TunCapabilityReport {
            platform: platform.to_string(),
            backend,
            privileged: true,
            device_available: true,
            effective_mode: CaptureMode::TunActive,
            reason: format!(
                "{platform} {backend:?} privilege and device verified; TUN mode available"
            ),
        }
    } else if !device_available {
        TunCapabilityReport {
            platform: platform.to_string(),
            backend,
            privileged,
            device_available: false,
            effective_mode: CaptureMode::MixedFallback,
            reason: format!(
                "{platform} {backend:?} device unavailable; gracefully downgraded to MixedFallback"
            ),
        }
    } else {
        TunCapabilityReport {
            platform: platform.to_string(),
            backend,
            privileged: false,
            device_available: true,
            effective_mode: CaptureMode::MixedFallback,
            reason: format!(
                "{platform} {backend:?} lacks required privilege (root/CAP_NET_ADMIN/Administrator); gracefully downgraded to MixedFallback"
            ),
        }
    }
}

/// Attempt to open native OS TUN for `config`, deterministically falling back to `MixedFallback`
/// whenever OS privileges or device drivers are absent (preserving end-state truth).
pub fn open_tun_or_fallback(config: &TunConfig) -> TunOpenOutcome {
    let report = probe_tun_capability();
    if report.effective_mode == CaptureMode::TunActive {
        TunOpenOutcome::ReadyForNativeTun {
            interface_name: config.name.clone(),
            report,
        }
    } else {
        TunOpenOutcome::Fallback {
            fallback_mode: report.effective_mode,
            report,
        }
    }
}

/// Parse Linux `/proc/self/status` `CapEff:` and `Uid:` fields for `CAP_NET_ADMIN` (bit 12) or root.
pub fn parse_linux_proc_status_net_admin(status_text: &str) -> bool {
    let mut is_root = false;
    let mut has_cap_net_admin = false;
    for line in status_text.lines() {
        if let Some(rest) = line.strip_prefix("Uid:") {
            // Format: real effective saved fs
            if rest.split_whitespace().nth(1) == Some("0") {
                is_root = true;
            }
        } else if let Some(rest) = line.strip_prefix("CapEff:")
            && let Ok(mask) = u64::from_str_radix(rest.trim(), 16)
            && (mask & (1u64 << 12)) != 0
        {
            has_cap_net_admin = true;
        }
    }
    is_root || has_cap_net_admin
}

#[cfg(target_os = "macos")]
fn check_unix_euid_is_root() -> bool {
    Command::new("/usr/bin/id")
        .arg("-u")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .is_some_and(|s| s.trim() == "0")
}

#[cfg(target_os = "linux")]
fn check_linux_cap_net_admin() -> bool {
    if let Ok(text) = std::fs::read_to_string("/proc/self/status") {
        return parse_linux_proc_status_net_admin(&text);
    }
    Command::new("id")
        .arg("-u")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .is_some_and(|s| s.trim() == "0")
}
