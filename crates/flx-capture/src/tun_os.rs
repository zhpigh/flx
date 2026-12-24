use std::path::{Path, PathBuf};
#[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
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
        let system_root = std::env::var("SystemRoot").ok();
        let sys_wintun = windows_system32_exe(system_root.as_deref(), "wintun.dll");
        let exe_wintun = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|dir| dir.join("wintun.dll")));
        let device_available = Path::new("wintun.dll").exists()
            || sys_wintun.exists()
            || exe_wintun.is_some_and(|p| p.exists());
        let privileged = check_windows_is_elevated();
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

/// Open native TUN with an optional pre-opened OS `utun` / `/dev/net/tun` descriptor handoff
/// (`handoff_fd_available`), automatically falling back to `SysProxyFallback` when neither
/// an OS descriptor handoff nor host TUN privileges are available (zero lockout).
pub fn open_tun_with_handoff_or_fallback(
    config: &TunConfig,
    handoff_fd_available: bool,
    prefer_sysproxy_fallback: bool,
) -> TunOpenOutcome {
    let mut report = probe_tun_capability();
    if handoff_fd_available {
        report.device_available = true;
        report.effective_mode = CaptureMode::TunActive;
        report.reason = format!(
            "{} {:?} pre-opened descriptor handoff verified; TUN pump ready",
            report.platform, report.backend
        );
        return TunOpenOutcome::ReadyForNativeTun {
            interface_name: config.name.clone(),
            report,
        };
    }
    if report.effective_mode == CaptureMode::TunActive {
        return TunOpenOutcome::ReadyForNativeTun {
            interface_name: config.name.clone(),
            report,
        };
    }
    let fallback_mode = if prefer_sysproxy_fallback {
        CaptureMode::SysProxyFallback
    } else {
        report.effective_mode
    };
    report.effective_mode = fallback_mode;
    TunOpenOutcome::Fallback {
        fallback_mode,
        report,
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

/// Resolve a Windows `System32` executable path from `%SystemRoot%` (defaulting to `C:\Windows`)
/// to avoid PATH-hijacking when probing Windows elevation or `wintun.dll`.
pub fn windows_system32_exe(system_root: Option<&str>, exe_name: &str) -> PathBuf {
    let root = system_root
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(r"C:\Windows")
        .trim_end_matches(['\\', '/']);
    PathBuf::from(format!(r"{root}\System32\{exe_name}"))
}

/// Pure fail-closed classifier for Windows silent elevation probes (`fltmc.exe` primary,
/// `net.exe session` fallback only if `fltmc.exe` could not be launched).
pub const fn parse_windows_privilege_probe_exit(
    fltmc_exit: Option<i32>,
    net_session_exit: Option<i32>,
) -> bool {
    match fltmc_exit {
        Some(0) => true,
        Some(_) => false,
        None => matches!(net_session_exit, Some(0)),
    }
}

#[cfg(target_os = "windows")]
fn check_windows_is_elevated() -> bool {
    use std::os::windows::process::CommandExt;
    use std::process::Stdio;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let system_root = std::env::var("SystemRoot").ok();
    let run_silent = |exe: &str, args: &[&str]| -> Option<i32> {
        let path = windows_system32_exe(system_root.as_deref(), exe);
        Command::new(path)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .ok()
            .and_then(|s| s.code())
    };

    let fltmc_exit = run_silent("fltmc.exe", &[]);
    let net_exit = if fltmc_exit.is_none() {
        run_silent("net.exe", &["session"])
    } else {
        None
    };
    parse_windows_privilege_probe_exit(fltmc_exit, net_exit)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_privilege_probe_is_truthful_and_fail_closed() {
        assert!(parse_windows_privilege_probe_exit(Some(0), None));
        assert!(parse_windows_privilege_probe_exit(Some(0), Some(5)));
        // Explicit denial from fltmc must fail closed without trusting fallback
        assert!(!parse_windows_privilege_probe_exit(Some(5), Some(0)));
        assert!(!parse_windows_privilege_probe_exit(Some(-2147024156), None));
        // Fallback to `net session` only when fltmc could not spawn
        assert!(parse_windows_privilege_probe_exit(None, Some(0)));
        assert!(!parse_windows_privilege_probe_exit(None, Some(5)));
        assert!(!parse_windows_privilege_probe_exit(None, None));
    }

    #[test]
    fn windows_system32_exe_resolves_system_root_safely() {
        assert_eq!(
            windows_system32_exe(None, "fltmc.exe"),
            PathBuf::from(r"C:\Windows\System32\fltmc.exe")
        );
        assert_eq!(
            windows_system32_exe(Some("   "), "wintun.dll"),
            PathBuf::from(r"C:\Windows\System32\wintun.dll")
        );
        assert_eq!(
            windows_system32_exe(Some(r"D:\WinNT\"), "net.exe"),
            PathBuf::from(r"D:\WinNT\System32\net.exe")
        );
    }

    #[test]
    fn windows_elevated_with_wintun_reports_tun_active() {
        let active =
            probe_tun_capability_with_inputs("windows", TunBackend::WindowsWintun, true, true);
        assert!(active.privileged);
        assert!(active.device_available);
        assert_eq!(active.effective_mode, CaptureMode::TunActive);

        let unpriv =
            probe_tun_capability_with_inputs("windows", TunBackend::WindowsWintun, false, true);
        assert!(!unpriv.privileged);
        assert_eq!(unpriv.effective_mode, CaptureMode::MixedFallback);
    }
}
