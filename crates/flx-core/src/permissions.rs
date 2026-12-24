//! Thin `flx` bridge over `sovereign-permissions-core` (`sovereign.permissions.v1`).
//!
//! Zero duplicated macOS System Settings allowlists or Pre-Prompt state machines: 100% of
//! permission metadata, allowlisted deep links, 4-language plain-human copy (`perm.*`),
//! zero-cold-launch guards, hot-mount tracking, and static `tcc-guard` checklists are
//! delegated directly to `sovereign-permissions-core`.

use std::str::FromStr;

use serde::Serialize;
pub use sovereign_permissions_core::{
    DEEP_LINK_ACCESSIBILITY, DEEP_LINK_AUTOMATION, DEEP_LINK_FULL_DISK_ACCESS,
    DEEP_LINK_INPUT_MONITORING, DEEP_LINK_MICROPHONE, DEEP_LINK_NOTIFICATIONS,
    DEEP_LINK_SCREEN_RECORDING, DegradeReason, FORBIDDEN_COLD_LAUNCH_TCC_APIS,
    FORBIDDEN_PERMISSION_JARGON, HotMountCapability, HotMountDiff, HotMountTracker,
    LocalizedPermissionCopy, PERMISSIONS_PROTOCOL, PermissionError, PermissionKind,
    PermissionMetadata, PermissionSnapshot, PermissionState, PrePromptDecision, PrePromptPolicy,
    PrePromptRequest, SilentPreflightSpec, TccGuardRule, TccGuardViolation,
    is_allowlisted_deep_link, scan_source_for_tcc_violations, silent_preflight_specs,
    tcc_guard_checklist,
};

/// Read-only permission specification entry serialized for `permissions.spec` RPC callers
/// (e.g. macOS thin bridge validation without duplicating allowlists).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PermissionSpecView {
    pub metadata: PermissionMetadata,
    pub copy: LocalizedPermissionCopy,
}

/// Build the authoritative list of permission specifications and localized copy for `locale`.
pub fn flx_permission_specs(
    locale: &str,
    filter: Option<PermissionKind>,
) -> Vec<PermissionSpecView> {
    let kinds: Vec<PermissionKind> = match filter {
        Some(k) => vec![k],
        None => PermissionKind::ALL.to_vec(),
    };
    kinds
        .into_iter()
        .map(|k| PermissionSpecView {
            metadata: k.metadata(),
            copy: k.localized_copy(locale),
        })
        .collect()
}

/// Resolve a `PermissionKind` slug to its strictly allowlisted macOS System Settings deep link,
/// or fail-closed validate a caller-supplied URL against `is_allowlisted_deep_link`.
pub fn resolve_permission_deeplink(
    kind: Option<&str>,
    url: Option<&str>,
) -> Result<(Option<PermissionKind>, String), PermissionError> {
    if let Some(raw_kind) = kind {
        let parsed = PermissionKind::from_str(raw_kind)?;
        let link = parsed.macos_deep_link().to_string();
        if !is_allowlisted_deep_link(&link) {
            return Err(PermissionError::DisallowedDeepLink(link));
        }
        return Ok((Some(parsed), link));
    }
    let raw_url = url
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| PermissionError::DisallowedDeepLink(String::new()))?;
    if !is_allowlisted_deep_link(raw_url) {
        return Err(PermissionError::DisallowedDeepLink(raw_url.to_string()));
    }
    let matched = PermissionKind::ALL
        .into_iter()
        .find(|k| k.macos_deep_link() == raw_url);
    Ok((matched, raw_url.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cold_launch_always_silently_degrades_and_deeplinks_are_strictly_allowlisted() {
        let policy = PrePromptPolicy::new();
        for kind in PermissionKind::ALL {
            let cold = PrePromptRequest::cold_launch(kind, PermissionState::NotDetermined, "zh-CN");
            assert!(matches!(
                policy.evaluate(&cold),
                PrePromptDecision::SkipSilentDegrade {
                    reason: DegradeReason::ColdLaunchGuard,
                    ..
                }
            ));

            let click = PrePromptRequest::user_click(kind, PermissionState::NotDetermined, "en");
            match policy.evaluate(&click) {
                PrePromptDecision::ShowGentlePrePrompt { deep_link, .. } => {
                    assert!(is_allowlisted_deep_link(&deep_link));
                }
                other => panic!("expected ShowGentlePrePrompt for user click, got {other:?}"),
            }

            let (resolved_kind, link) =
                resolve_permission_deeplink(Some(kind.id()), None).expect("resolve by kind");
            assert_eq!(resolved_kind, Some(kind));
            assert!(is_allowlisted_deep_link(&link));
        }

        // Fail-closed rejection of non-allowlisted URL schemes / System Settings paths
        assert!(resolve_permission_deeplink(None, Some("https://evil.example/settings")).is_err());
        assert!(
            resolve_permission_deeplink(
                None,
                Some("x-apple.systempreferences:com.apple.preference.security?Privacy_Evil")
            )
            .is_err()
        );
        assert_eq!(flx_permission_specs("zh-CN", None).len(), 7);
    }
}
