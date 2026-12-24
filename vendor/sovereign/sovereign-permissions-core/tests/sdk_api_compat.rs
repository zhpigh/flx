//! v1.5 Public SDK API compatibility lock for `sovereign-permissions-core`.
//! Guarantees zero accidental breaking changes for all 5 sibling apps (`ori/emo/flx/mgo/sen`).

use sovereign_permissions_core::{
    is_allowlisted_deep_link, scan_source_for_tcc_violations, silent_preflight_specs,
    tcc_guard_checklist, HotMountTracker, PermissionKind, PermissionSnapshot, PermissionState,
    PrePromptDecision, PrePromptPolicy, PrePromptRequest, DEEP_LINK_ACCESSIBILITY,
    DEEP_LINK_INPUT_MONITORING, DEEP_LINK_SCREEN_RECORDING, FORBIDDEN_COLD_LAUNCH_TCC_APIS,
    PERMISSIONS_PROTOCOL,
};

#[test]
fn sdk_api_compat_permissions_core_contract() {
    assert_eq!(PERMISSIONS_PROTOCOL, "sovereign.permissions.v1");
    assert!(is_allowlisted_deep_link(DEEP_LINK_ACCESSIBILITY));
    assert!(is_allowlisted_deep_link(DEEP_LINK_INPUT_MONITORING));
    assert!(is_allowlisted_deep_link(DEEP_LINK_SCREEN_RECORDING));
    assert!(!is_allowlisted_deep_link("https://evil.example/"));
    assert!(!FORBIDDEN_COLD_LAUNCH_TCC_APIS.is_empty());
    assert!(!silent_preflight_specs().is_empty());
    assert!(!tcc_guard_checklist().is_empty());

    // Cold-launch MUST ALWAYS silently degrade (zero popups).
    let policy = PrePromptPolicy::default();
    let req = PrePromptRequest::cold_launch(
        PermissionKind::InputMonitoring,
        PermissionState::NotDetermined,
        "zh-CN",
    );
    assert!(matches!(
        policy.evaluate(&req),
        PrePromptDecision::SkipSilentDegrade { .. }
    ));

    // Zero-restart live hot-mount tracker diffing.
    let mut tracker = HotMountTracker::new();
    let mut snap = PermissionSnapshot::new(1000);
    snap.states
        .insert(PermissionKind::InputMonitoring, PermissionState::Granted);
    let diff = tracker.on_app_did_become_active(snap);
    assert!(diff
        .newly_granted
        .contains(&PermissionKind::InputMonitoring));

    // Static tcc-guard catches forbidden cold-launch APIs.
    let hits = scan_source_for_tcc_violations("test.m", "CGEventTapCreate(0);");
    assert!(!hits.is_empty());
}
