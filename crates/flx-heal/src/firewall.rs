//! Cross-OS read-only firewall diagnosis, one-click-fix capability probe, and recheck loop.
//!
//! Strict safety invariants:
//! - 100% read-only probing: NEVER mutates host firewall rules or `networksetup`.
//! - Zero hardcoded English copy: every summary and guidance step is rendered via `flx-i18n`
//!   `LocaleCatalog` across all 26 locale packs (0 external competitor brand names).
//! - RSI #06 `Serialize`-only diagnosis output types.

use std::collections::BTreeMap;
#[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
use std::process::Command;

use flx_i18n::{LocaleCatalog, MessageKey};
use serde::{Deserialize, Serialize};

/// Supported operating systems for structured firewall diagnosis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FirewallOs {
    Macos,
    Windows,
    Linux,
    Ios,
    Android,
    Harmonyos,
}

impl FirewallOs {
    pub const ALL: [Self; 6] = [
        Self::Macos,
        Self::Windows,
        Self::Linux,
        Self::Ios,
        Self::Android,
        Self::Harmonyos,
    ];

    pub const fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::Macos
        } else if cfg!(target_os = "windows") {
            Self::Windows
        } else if cfg!(target_os = "ios") {
            Self::Ios
        } else if cfg!(target_os = "android") {
            Self::Android
        } else {
            Self::Linux
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Macos => "macos",
            Self::Windows => "windows",
            Self::Linux => "linux",
            Self::Ios => "ios",
            Self::Android => "android",
            Self::Harmonyos => "harmonyos",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "macos" | "darwin" => Some(Self::Macos),
            "windows" | "win32" => Some(Self::Windows),
            "linux" => Some(Self::Linux),
            "ios" => Some(Self::Ios),
            "android" => Some(Self::Android),
            "harmonyos" | "ohos" => Some(Self::Harmonyos),
            _ => None,
        }
    }

    pub const fn supports_one_click_fix(self) -> bool {
        matches!(self, Self::Windows | Self::Linux)
    }

    pub const fn settings_deep_link(self) -> Option<&'static str> {
        match self {
            Self::Macos => Some("x-apple.systempreferences:com.apple.Network-Settings.extension"),
            Self::Windows => Some("ms-settings:windowsdefender"),
            Self::Linux => Some("settings://network"),
            Self::Ios => Some("App-Prefs:General&path=ManagedConfigurationList/VPN"),
            Self::Android => Some("android.settings.VPN_SETTINGS"),
            Self::Harmonyos => Some("settings://network/vpn"),
        }
    }
}

/// Truthful read-only firewall probe outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FirewallStatus {
    Open,
    Blocked,
    Unknown,
}

impl FirewallStatus {
    pub const ALL: [Self; 3] = [Self::Open, Self::Blocked, Self::Unknown];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Blocked => "blocked",
            Self::Unknown => "unknown",
        }
    }
}

/// Single localized guidance step (RSI #06 `Serialize`-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FirewallGuidanceStep {
    pub step: u8,
    pub message_key: MessageKey,
    pub text: String,
}

/// Structured cross-OS firewall diagnostic report (RSI #06 `Serialize`-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FirewallDiagnosis {
    pub os: FirewallOs,
    pub status: FirewallStatus,
    pub supports_one_click_fix: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settings_deep_link: Option<String>,
    pub read_only_probe: bool,
    pub recheck_count: u32,
    pub probe_source: String,
    pub summary_key: MessageKey,
    pub summary: String,
    pub guidance_steps: Vec<FirewallGuidanceStep>,
}

/// Perform a strictly read-only firewall diagnosis for `os` localized via `catalog`.
pub fn diagnose_firewall(
    os: FirewallOs,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    recheck_count: u32,
) -> FirewallDiagnosis {
    let (status, probe_source) = probe_host_firewall_readonly(os);
    build_firewall_diagnosis(
        os,
        status,
        probe_source,
        catalog,
        locale_pref,
        recheck_count,
    )
}

/// Build a localized `FirewallDiagnosis` from explicit probe inputs (deterministic for all 6 OSes).
pub fn build_firewall_diagnosis(
    os: FirewallOs,
    status: FirewallStatus,
    probe_source: &str,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    recheck_count: u32,
) -> FirewallDiagnosis {
    let empty = BTreeMap::new();
    let summary_key = match status {
        FirewallStatus::Open => MessageKey::FwStatusOpen,
        FirewallStatus::Blocked => MessageKey::FwStatusBlocked,
        FirewallStatus::Unknown => MessageKey::FwStatusUnknown,
    };
    let (_, summary_msg) = catalog.render(locale_pref, summary_key, &empty);

    let step_keys: &[MessageKey] = match (status, os) {
        (FirewallStatus::Open, _) => &[MessageKey::FwStepRecheck],
        (_, FirewallOs::Windows | FirewallOs::Linux) => &[
            MessageKey::FwStepOneClickConfirm,
            MessageKey::FwStepAllowApp,
            MessageKey::FwStepRecheck,
        ],
        (_, FirewallOs::Ios | FirewallOs::Android | FirewallOs::Harmonyos) => &[
            MessageKey::FwStepOpenSettings,
            MessageKey::FwStepMobileVpnProfile,
            MessageKey::FwStepRecheck,
        ],
        (_, FirewallOs::Macos) => &[
            MessageKey::FwStepOpenSettings,
            MessageKey::FwStepAllowApp,
            MessageKey::FwStepRecheck,
        ],
    };

    let guidance_steps = step_keys
        .iter()
        .enumerate()
        .map(|(i, &key)| {
            let (_, rendered) = catalog.render(locale_pref, key, &empty);
            FirewallGuidanceStep {
                step: (i + 1) as u8,
                message_key: key,
                text: rendered.localized,
            }
        })
        .collect();

    FirewallDiagnosis {
        os,
        status,
        supports_one_click_fix: os.supports_one_click_fix(),
        settings_deep_link: os.settings_deep_link().map(String::from),
        read_only_probe: true,
        recheck_count,
        probe_source: probe_source.to_string(),
        summary_key,
        summary: summary_msg.localized,
        guidance_steps,
    }
}

/// Strictly read-only host firewall probe (never runs mutating commands or `networksetup`).
pub fn probe_host_firewall_readonly(os: FirewallOs) -> (FirewallStatus, &'static str) {
    if os != FirewallOs::current() {
        return (FirewallStatus::Unknown, "cross_os_policy_descriptor");
    }
    #[cfg(target_os = "macos")]
    {
        let global_out = Command::new("/usr/libexec/ApplicationFirewall/socketfilterfw")
            .arg("--getglobalstate")
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| String::from_utf8(o.stdout).ok());
        let block_out = Command::new("/usr/libexec/ApplicationFirewall/socketfilterfw")
            .arg("--getblockall")
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| String::from_utf8(o.stdout).ok());
        if let Some(ref gs) = global_out {
            let st = parse_macos_socketfilterfw_output(gs, block_out.as_deref().unwrap_or(""));
            return (st, "macos_socketfilterfw_readonly");
        }
        (FirewallStatus::Unknown, "macos_socketfilterfw_unavailable")
    }
    #[cfg(target_os = "linux")]
    {
        if let Ok(out) = Command::new("ufw").arg("status").output()
            && out.status.success()
            && let Ok(text) = String::from_utf8(out.stdout)
        {
            return (parse_linux_firewall_output(&text), "linux_ufw_readonly");
        }
        if let Ok(out) = Command::new("firewall-cmd").arg("--state").output()
            && let Ok(text) = String::from_utf8(out.stdout)
        {
            return (
                parse_linux_firewall_output(&text),
                "linux_firewalld_readonly",
            );
        }
        (
            FirewallStatus::Unknown,
            "linux_firewall_readonly_unavailable",
        )
    }
    #[cfg(target_os = "windows")]
    {
        if let Ok(out) = Command::new("netsh")
            .args(["advfirewall", "show", "allprofiles", "state"])
            .output()
            && out.status.success()
            && let Ok(text) = String::from_utf8(out.stdout)
        {
            return (parse_windows_netsh_output(&text), "windows_netsh_readonly");
        }
        (FirewallStatus::Unknown, "windows_netsh_unavailable")
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        (FirewallStatus::Unknown, "mobile_sandbox_readonly")
    }
}

/// Pure parser for macOS `socketfilterfw --getglobalstate` + `--getblockall` output.
pub fn parse_macos_socketfilterfw_output(global_state: &str, block_all: &str) -> FirewallStatus {
    let gs = global_state.to_ascii_lowercase();
    let ba = block_all.to_ascii_lowercase();
    if gs.contains("state = 0") || gs.contains("disabled") {
        return FirewallStatus::Open;
    }
    if ba.contains("enabled") || gs.contains("state = 2") || gs.contains("block all") {
        return FirewallStatus::Blocked;
    }
    if gs.contains("state = 1") || gs.contains("enabled") {
        return FirewallStatus::Open;
    }
    FirewallStatus::Unknown
}

/// Pure parser for Linux `ufw status` / `firewall-cmd --state` read-only output.
pub fn parse_linux_firewall_output(output: &str) -> FirewallStatus {
    let lower = output.to_ascii_lowercase();
    if lower.contains("status: inactive") || lower.contains("not running") {
        return FirewallStatus::Open;
    }
    if lower.contains("deny (incoming)")
        || lower.contains("reject (incoming)")
        || lower.contains("status: active")
        || lower.trim() == "running"
    {
        return FirewallStatus::Blocked;
    }
    FirewallStatus::Unknown
}

/// Pure parser for Windows `netsh advfirewall show allprofiles state` read-only output.
pub fn parse_windows_netsh_output(output: &str) -> FirewallStatus {
    let lower = output.to_ascii_lowercase();
    let mut saw_on = false;
    let mut saw_off = false;
    for line in lower.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("state") {
            if trimmed.ends_with("on") {
                saw_on = true;
            } else if trimmed.ends_with("off") {
                saw_off = true;
            }
        }
    }
    if saw_on {
        FirewallStatus::Blocked
    } else if saw_off {
        FirewallStatus::Open
    } else {
        FirewallStatus::Unknown
    }
}
