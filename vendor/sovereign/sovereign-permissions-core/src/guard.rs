//! Unified silent Preflight specification and reusable static `tcc-guard` rules for all 6 apps'
//! `gate.sh` (`sovereign.permissions.v1`).

use crate::catalog::{is_allowlisted_deep_link, PermissionKind};
use serde::{Deserialize, Serialize};

/// Cold-launch TCC prompt APIs strictly forbidden anywhere in startup / unguarded native code.
pub const FORBIDDEN_COLD_LAUNCH_TCC_APIS: &[&str] = &[
    "kAXTrustedCheckOptionPrompt",
    "AXIsProcessTrustedWithOptions",
    "CGRequestScreenCaptureAccess",
    "CGRequestListenEventAccess",
    "CGEventTapCreate",
    "CGEvent.tapCreate",
    "AVCaptureDevice.requestAccess",
    "SMLoginItemSetEnabled",
    "SMAppService.mainApp.register",
];

/// Engineering terms strictly forbidden inside user-facing permission copy.
pub const FORBIDDEN_PERMISSION_JARGON: &[&str] = &[
    "tcc",
    "cgeventtap",
    "axuielement",
    "cgpreflight",
    "cgrequest",
    "axisprocesstrusted",
    "avcapturedevice",
    "unusernotificationcenter",
    "entitlement",
    "syscall",
    "句柄",
];

/// Authoritative silent preflight specification for a [`PermissionKind`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct SilentPreflightSpec {
    pub kind: PermissionKind,
    pub silent_preflight_api: &'static str,
    pub forbidden_prompt_apis: &'static [&'static str],
    pub hot_mount_hook: &'static str,
    pub macos_deep_link: &'static str,
}

/// Single rule item exported for all 6 sovereign apps' `gate.sh` `tcc-guard` scripts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct TccGuardRule {
    pub id: &'static str,
    pub summary: &'static str,
    pub check_pattern: &'static str,
}

/// Violation reported by [`scan_source_for_tcc_violations`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TccGuardViolation {
    pub rule_id: String,
    pub file_path: String,
    pub line: usize,
    pub detail: String,
}

/// Returns the unified silent preflight matrix across all 7 canonical permissions.
pub fn silent_preflight_specs() -> Vec<SilentPreflightSpec> {
    vec![
        SilentPreflightSpec {
            kind: PermissionKind::InputMonitoring,
            silent_preflight_api: PermissionKind::InputMonitoring
                .metadata()
                .silent_preflight_api,
            forbidden_prompt_apis: &[
                "CGRequestListenEventAccess",
                "CGEventTapCreate",
                "addGlobalMonitorForEventsMatchingMask (unguarded)",
            ],
            hot_mount_hook: "applicationDidBecomeActive:",
            macos_deep_link: PermissionKind::InputMonitoring.macos_deep_link(),
        },
        SilentPreflightSpec {
            kind: PermissionKind::Accessibility,
            silent_preflight_api: PermissionKind::Accessibility
                .metadata()
                .silent_preflight_api,
            forbidden_prompt_apis: &[
                "kAXTrustedCheckOptionPrompt",
                "AXIsProcessTrustedWithOptions",
            ],
            hot_mount_hook: "applicationDidBecomeActive:",
            macos_deep_link: PermissionKind::Accessibility.macos_deep_link(),
        },
        SilentPreflightSpec {
            kind: PermissionKind::ScreenRecording,
            silent_preflight_api: PermissionKind::ScreenRecording
                .metadata()
                .silent_preflight_api,
            forbidden_prompt_apis: &["CGRequestScreenCaptureAccess", "SCShareableContent"],
            hot_mount_hook: "applicationDidBecomeActive:",
            macos_deep_link: PermissionKind::ScreenRecording.macos_deep_link(),
        },
        SilentPreflightSpec {
            kind: PermissionKind::Microphone,
            silent_preflight_api: PermissionKind::Microphone.metadata().silent_preflight_api,
            forbidden_prompt_apis: &[
                "AVCaptureDevice.requestAccess",
                "AVAudioEngine (cold start)",
            ],
            hot_mount_hook: "applicationDidBecomeActive:",
            macos_deep_link: PermissionKind::Microphone.macos_deep_link(),
        },
        SilentPreflightSpec {
            kind: PermissionKind::FullDiskAccess,
            silent_preflight_api: PermissionKind::FullDiskAccess
                .metadata()
                .silent_preflight_api,
            forbidden_prompt_apis: &["unprompted protected directory traversal on launch"],
            hot_mount_hook: "applicationDidBecomeActive:",
            macos_deep_link: PermissionKind::FullDiskAccess.macos_deep_link(),
        },
        SilentPreflightSpec {
            kind: PermissionKind::Automation,
            silent_preflight_api: PermissionKind::Automation.metadata().silent_preflight_api,
            forbidden_prompt_apis: &[
                "AEDeterminePermissionToAutomateTarget(..., askUserIfNeeded: true)",
            ],
            hot_mount_hook: "applicationDidBecomeActive:",
            macos_deep_link: PermissionKind::Automation.macos_deep_link(),
        },
        SilentPreflightSpec {
            kind: PermissionKind::Notifications,
            silent_preflight_api: PermissionKind::Notifications
                .metadata()
                .silent_preflight_api,
            forbidden_prompt_apis: &["UNUserNotificationCenter.requestAuthorization (cold start)"],
            hot_mount_hook: "applicationDidBecomeActive:",
            macos_deep_link: PermissionKind::Notifications.macos_deep_link(),
        },
    ]
}

/// Static `tcc-guard` checklist exported for all 6 sovereign apps' `gate.sh`.
pub fn tcc_guard_checklist() -> &'static [TccGuardRule] {
    &[
        TccGuardRule {
            id: "TCC-001",
            summary: "Forbid cold-launch TCC prompt APIs in native/startup sources",
            check_pattern: "kAXTrustedCheckOptionPrompt|AXIsProcessTrustedWithOptions|CGRequestScreenCaptureAccess|CGRequestListenEventAccess|CGEventTapCreate",
        },
        TccGuardRule {
            id: "TCC-002",
            summary: "Gate addGlobalMonitorForEventsMatchingMask strictly behind CGPreflightListenEventAccess()",
            check_pattern: "CGPreflightListenEventAccess() before addGlobalMonitorForEventsMatchingMask",
        },
        TccGuardRule {
            id: "TCC-003",
            summary: "Allow only strictly allowlisted x-apple.systempreferences: deep links",
            check_pattern: "x-apple.systempreferences:* allowlist",
        },
        TccGuardRule {
            id: "TCC-004",
            summary: "Forbid engineering jargon in user-facing permission copy",
            check_pattern: "TCC|CGEventTap|AXUIElement|CGPreflight|CGRequest|句柄",
        },
        TccGuardRule {
            id: "TCC-005",
            summary: "Re-evaluate silent preflight & hot-mount on applicationDidBecomeActive:",
            check_pattern: "applicationDidBecomeActive: -> HotMountTracker",
        },
    ]
}

/// Strips `//` and `/* ... */` comments while preserving line numbers.
fn strip_c_like_comments(source: &str) -> String {
    let bytes = source.as_bytes();
    let mut out = String::with_capacity(source.len());
    let mut i = 0;
    let mut in_str = false;

    while i < bytes.len() {
        if in_str {
            let ch = source[i..].chars().next().expect("valid utf8");
            out.push(ch);
            if ch == '\\' && i + 1 < bytes.len() {
                let next = source[i + 1..].chars().next().expect("valid utf8");
                out.push(next);
                i += 1 + next.len_utf8();
                continue;
            }
            if ch == '"' {
                in_str = false;
            }
            i += ch.len_utf8();
            continue;
        }
        if bytes[i] == b'"' {
            in_str = true;
            out.push('"');
            i += 1;
            continue;
        }
        if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                if bytes[i] == b'\n' {
                    out.push('\n');
                }
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            continue;
        }
        let ch = source[i..].chars().next().expect("valid utf8");
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Pure-Rust static `tcc-guard` scanner usable inside any app's tests or CLI gate.
///
/// Checks:
/// - `TCC-001`: Forbidden cold-launch TCC prompt APIs
/// - `TCC-002`: Unguarded `addGlobalMonitorForEventsMatchingMask` without prior `CGPreflightListenEventAccess()`
/// - `TCC-003`: Unlisted `x-apple.systempreferences:` deep links
pub fn scan_source_for_tcc_violations(file_path: &str, source: &str) -> Vec<TccGuardViolation> {
    let cleaned = strip_c_like_comments(source);
    let mut violations = Vec::new();
    let mut saw_listen_preflight = false;

    for (idx, line) in cleaned.lines().enumerate() {
        let lineno = idx + 1;

        if line.contains("CGPreflightListenEventAccess()") {
            saw_listen_preflight = true;
        }

        for &api in FORBIDDEN_COLD_LAUNCH_TCC_APIS {
            if line.contains(api) {
                violations.push(TccGuardViolation {
                    rule_id: "TCC-001".to_string(),
                    file_path: file_path.to_string(),
                    line: lineno,
                    detail: format!("forbidden cold-launch TCC prompt API `{api}`"),
                });
            }
        }

        if line.contains("addGlobalMonitorForEventsMatchingMask") && !saw_listen_preflight {
            violations.push(TccGuardViolation {
                rule_id: "TCC-002".to_string(),
                file_path: file_path.to_string(),
                line: lineno,
                detail: "addGlobalMonitorForEventsMatchingMask is not gated behind CGPreflightListenEventAccess()".to_string(),
            });
        }

        // Check every `x-apple.systempreferences:` literal in the line against the strict allowlist.
        let mut cursor = 0;
        while let Some(rel) = line[cursor..].find("x-apple.systempreferences:") {
            let start = cursor + rel;
            let rest = &line[start..];
            let end = rest
                .find(['"', '\'', ' ', '\t', ')', ']', '}'])
                .unwrap_or(rest.len());
            let candidate = &rest[..end];
            if !is_allowlisted_deep_link(candidate) {
                violations.push(TccGuardViolation {
                    rule_id: "TCC-003".to_string(),
                    file_path: file_path.to_string(),
                    line: lineno,
                    detail: format!("unlisted System Settings deep link `{candidate}`"),
                });
            }
            cursor = start + end;
        }
    }

    violations
}
