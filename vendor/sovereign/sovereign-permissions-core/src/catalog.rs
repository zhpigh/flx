//! Permission kinds, allowlisted macOS System Settings deep links, 4-language `perm.*` copy keys,
//! and silent degradation metadata (`sovereign.permissions.v1`).

use serde::{Deserialize, Serialize};
use sovereign_i18n_core::{translate, CoreLocale};
use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;
use thiserror::Error;

/// Canonical protocol identifier for cross-6-app system permissions.
pub const PERMISSIONS_PROTOCOL: &str = "sovereign.permissions.v1";

/// Strictly allowlisted macOS System Settings deep links for all 7 permission kinds.
pub const DEEP_LINK_INPUT_MONITORING: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent";
pub const DEEP_LINK_ACCESSIBILITY: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";
pub const DEEP_LINK_SCREEN_RECORDING: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture";
pub const DEEP_LINK_MICROPHONE: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone";
pub const DEEP_LINK_FULL_DISK_ACCESS: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles";
pub const DEEP_LINK_AUTOMATION: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Automation";
pub const DEEP_LINK_NOTIFICATIONS: &str =
    "x-apple.systempreferences:com.apple.preference.notifications";

/// Error type for `sovereign-permissions-core`.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum PermissionError {
    #[error("unknown permission kind: {0:?}")]
    UnknownPermissionKind(String),
    #[error("disallowed system settings deep link: {0:?}")]
    DisallowedDeepLink(String),
}

/// Canonical 7 macOS/desktop system permission categories shared across all 6 sovereign apps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionKind {
    InputMonitoring,
    Accessibility,
    ScreenRecording,
    Microphone,
    FullDiskAccess,
    Automation,
    Notifications,
}

impl PermissionKind {
    /// All 7 canonical permission kinds in stable order.
    pub const ALL: [PermissionKind; 7] = [
        Self::InputMonitoring,
        Self::Accessibility,
        Self::ScreenRecording,
        Self::Microphone,
        Self::FullDiskAccess,
        Self::Automation,
        Self::Notifications,
    ];

    pub const fn as_str(self) -> &'static str {
        self.id()
    }

    /// Canonical snake_case identifier matching `perm.<id>.*` i18n keys.
    pub const fn id(self) -> &'static str {
        match self {
            Self::InputMonitoring => "input_monitoring",
            Self::Accessibility => "accessibility",
            Self::ScreenRecording => "screen_recording",
            Self::Microphone => "microphone",
            Self::FullDiskAccess => "full_disk_access",
            Self::Automation => "automation",
            Self::Notifications => "notifications",
        }
    }

    /// Returns complete static platform & i18n metadata for this permission.
    pub const fn metadata(self) -> PermissionMetadata {
        match self {
            Self::InputMonitoring => PermissionMetadata {
                kind: self,
                id: "input_monitoring",
                title_key: "perm.input_monitoring.title",
                reason_key: "perm.input_monitoring.reason",
                pre_prompt_key: "perm.input_monitoring.pre_prompt",
                degraded_key: "perm.input_monitoring.degraded",
                privacy_key: "perm.input_monitoring.privacy",
                macos_deep_link: DEEP_LINK_INPUT_MONITORING,
                silent_preflight_api: "CGPreflightListenEventAccess()",
                hot_mount_without_restart: true,
            },
            Self::Accessibility => PermissionMetadata {
                kind: self,
                id: "accessibility",
                title_key: "perm.accessibility.title",
                reason_key: "perm.accessibility.reason",
                pre_prompt_key: "perm.accessibility.pre_prompt",
                degraded_key: "perm.accessibility.degraded",
                privacy_key: "perm.accessibility.privacy",
                macos_deep_link: DEEP_LINK_ACCESSIBILITY,
                silent_preflight_api: "AXIsProcessTrusted()",
                hot_mount_without_restart: true,
            },
            Self::ScreenRecording => PermissionMetadata {
                kind: self,
                id: "screen_recording",
                title_key: "perm.screen_recording.title",
                reason_key: "perm.screen_recording.reason",
                pre_prompt_key: "perm.screen_recording.pre_prompt",
                degraded_key: "perm.screen_recording.degraded",
                privacy_key: "perm.screen_recording.privacy",
                macos_deep_link: DEEP_LINK_SCREEN_RECORDING,
                silent_preflight_api: "CGPreflightScreenCaptureAccess()",
                hot_mount_without_restart: false,
            },
            Self::Microphone => PermissionMetadata {
                kind: self,
                id: "microphone",
                title_key: "perm.microphone.title",
                reason_key: "perm.microphone.reason",
                pre_prompt_key: "perm.microphone.pre_prompt",
                degraded_key: "perm.microphone.degraded",
                privacy_key: "perm.microphone.privacy",
                macos_deep_link: DEEP_LINK_MICROPHONE,
                silent_preflight_api: "AVCaptureDevice.authorizationStatus(for: .audio)",
                hot_mount_without_restart: true,
            },
            Self::FullDiskAccess => PermissionMetadata {
                kind: self,
                id: "full_disk_access",
                title_key: "perm.full_disk_access.title",
                reason_key: "perm.full_disk_access.reason",
                pre_prompt_key: "perm.full_disk_access.pre_prompt",
                degraded_key: "perm.full_disk_access.degraded",
                privacy_key: "perm.full_disk_access.privacy",
                macos_deep_link: DEEP_LINK_FULL_DISK_ACCESS,
                silent_preflight_api: "stat(protected_probe_path) /* read-only non-prompting */",
                hot_mount_without_restart: false,
            },
            Self::Automation => PermissionMetadata {
                kind: self,
                id: "automation",
                title_key: "perm.automation.title",
                reason_key: "perm.automation.reason",
                pre_prompt_key: "perm.automation.pre_prompt",
                degraded_key: "perm.automation.degraded",
                privacy_key: "perm.automation.privacy",
                macos_deep_link: DEEP_LINK_AUTOMATION,
                silent_preflight_api:
                    "AEDeterminePermissionToAutomateTarget(..., askUserIfNeeded: false)",
                hot_mount_without_restart: true,
            },
            Self::Notifications => PermissionMetadata {
                kind: self,
                id: "notifications",
                title_key: "perm.notifications.title",
                reason_key: "perm.notifications.reason",
                pre_prompt_key: "perm.notifications.pre_prompt",
                degraded_key: "perm.notifications.degraded",
                privacy_key: "perm.notifications.privacy",
                macos_deep_link: DEEP_LINK_NOTIFICATIONS,
                silent_preflight_api: "UNUserNotificationCenter.getNotificationSettings",
                hot_mount_without_restart: true,
            },
        }
    }

    /// Returns the strictly allowlisted macOS System Settings deep link for this permission.
    pub const fn macos_deep_link(self) -> &'static str {
        self.metadata().macos_deep_link
    }

    /// Returns localized 4-language plain-human copy (`zh-CN`, `en`, `ja`, `ko`).
    pub fn localized_copy(self, locale: &str) -> LocalizedPermissionCopy {
        let meta = self.metadata();
        let code = CoreLocale::from_tag(locale).as_code();
        LocalizedPermissionCopy {
            kind: self,
            locale: code.to_string(),
            title: translate(code, meta.title_key).to_string(),
            reason: translate(code, meta.reason_key).to_string(),
            pre_prompt: translate(code, meta.pre_prompt_key).to_string(),
            degraded_strategy: translate(code, meta.degraded_key).to_string(),
            privacy_promise: translate(code, meta.privacy_key).to_string(),
            deep_link: meta.macos_deep_link.to_string(),
        }
    }
}

impl fmt::Display for PermissionKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.id())
    }
}

impl FromStr for PermissionKind {
    type Err = PermissionError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "input_monitoring" | "input-monitoring" => Ok(Self::InputMonitoring),
            "accessibility" => Ok(Self::Accessibility),
            "screen_recording" | "screen-recording" => Ok(Self::ScreenRecording),
            "microphone" | "mic" => Ok(Self::Microphone),
            "full_disk_access" | "full-disk-access" => Ok(Self::FullDiskAccess),
            "automation" => Ok(Self::Automation),
            "notifications" | "notification" => Ok(Self::Notifications),
            other => Err(PermissionError::UnknownPermissionKind(other.to_string())),
        }
    }
}

/// Static platform metadata and i18n keys for a [`PermissionKind`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct PermissionMetadata {
    pub kind: PermissionKind,
    pub id: &'static str,
    pub title_key: &'static str,
    pub reason_key: &'static str,
    pub pre_prompt_key: &'static str,
    pub degraded_key: &'static str,
    pub privacy_key: &'static str,
    pub macos_deep_link: &'static str,
    pub silent_preflight_api: &'static str,
    pub hot_mount_without_restart: bool,
}

/// Materialized plain-language copy for UI rendering (zero engineering jargon).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalizedPermissionCopy {
    pub kind: PermissionKind,
    pub locale: String,
    pub title: String,
    pub reason: String,
    pub pre_prompt: String,
    pub degraded_strategy: String,
    pub privacy_promise: String,
    pub deep_link: String,
}

/// Strictly validates whether `url` is an allowlisted macOS System Settings deep link.
pub fn is_allowlisted_deep_link(url: &str) -> bool {
    PermissionKind::ALL
        .iter()
        .any(|k| k.macos_deep_link() == url)
}

/// Runtime state of a single OS permission (cold-start safe).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionState {
    Granted,
    #[default]
    NotDetermined,
    Denied,
    Degraded,
}

impl PermissionState {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Granted => "granted",
            Self::NotDetermined => "not_determined",
            Self::Denied => "denied",
            Self::Degraded => "degraded",
        }
    }

    pub const fn status_i18n_key(self) -> &'static str {
        match self {
            Self::Granted => "perm.status.granted",
            Self::NotDetermined => "perm.status.not_determined",
            Self::Denied => "perm.status.denied",
            Self::Degraded => "perm.status.degraded",
        }
    }

    pub const fn is_granted(self) -> bool {
        matches!(self, Self::Granted)
    }
}

/// Cold-start-safe snapshot of observed permission states (`sovereign.permissions.v1`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermissionSnapshot {
    pub schema: String,
    pub cold_start_safe: bool,
    pub checked_at_ms: u64,
    pub states: BTreeMap<PermissionKind, PermissionState>,
}

impl Default for PermissionSnapshot {
    fn default() -> Self {
        Self::new(0)
    }
}

impl PermissionSnapshot {
    /// Creates an empty cold-start-safe snapshot with all permissions initialized to `NotDetermined`.
    pub fn new(checked_at_ms: u64) -> Self {
        let mut states = BTreeMap::new();
        for kind in PermissionKind::ALL {
            states.insert(kind, PermissionState::NotDetermined);
        }
        Self {
            schema: PERMISSIONS_PROTOCOL.to_string(),
            cold_start_safe: true,
            checked_at_ms,
            states,
        }
    }

    /// Creates a snapshot containing only the permissions relevant to a specific app.
    pub fn for_kinds(checked_at_ms: u64, kinds: &[PermissionKind]) -> Self {
        let mut states = BTreeMap::new();
        for &kind in kinds {
            states.insert(kind, PermissionState::NotDetermined);
        }
        Self {
            schema: PERMISSIONS_PROTOCOL.to_string(),
            cold_start_safe: true,
            checked_at_ms,
            states,
        }
    }

    pub fn set_state(&mut self, kind: PermissionKind, state: PermissionState) -> &mut Self {
        self.states.insert(kind, state);
        self
    }

    pub fn state_of(&self, kind: PermissionKind) -> PermissionState {
        self.states
            .get(&kind)
            .copied()
            .unwrap_or(PermissionState::NotDetermined)
    }

    pub fn is_granted(&self, kind: PermissionKind) -> bool {
        self.state_of(kind).is_granted()
    }

    pub fn granted_count(&self) -> usize {
        self.states.values().filter(|s| s.is_granted()).count()
    }

    pub fn all_required_granted(&self, required: &[PermissionKind]) -> bool {
        required.iter().all(|&k| self.is_granted(k))
    }
}
