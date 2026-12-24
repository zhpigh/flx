use sovereign_permissions_core::{
    is_allowlisted_deep_link, scan_source_for_tcc_violations, silent_preflight_specs,
    tcc_guard_checklist, DegradeReason, HotMountTracker, PermissionKind, PermissionSnapshot,
    PermissionState, PrePromptDecision, PrePromptPolicy, PrePromptRequest, DEEP_LINK_ACCESSIBILITY,
    DEEP_LINK_AUTOMATION, DEEP_LINK_FULL_DISK_ACCESS, DEEP_LINK_INPUT_MONITORING,
    DEEP_LINK_MICROPHONE, DEEP_LINK_NOTIFICATIONS, DEEP_LINK_SCREEN_RECORDING,
    FORBIDDEN_PERMISSION_JARGON, PERMISSIONS_PROTOCOL,
};
use std::str::FromStr;

#[test]
fn cold_launch_always_returns_skip_silent_degrade_zero_popups() {
    let policy = PrePromptPolicy::new();

    for kind in PermissionKind::ALL {
        for state in [
            PermissionState::NotDetermined,
            PermissionState::Denied,
            PermissionState::Degraded,
            PermissionState::Granted,
        ] {
            for user_initiated in [false, true] {
                let req = PrePromptRequest {
                    kind,
                    is_cold_launch: true,
                    user_initiated,
                    current_state: state,
                    locale: "zh-CN".to_string(),
                };
                let decision = policy.evaluate(&req);
                match decision {
                    PrePromptDecision::SkipSilentDegrade {
                        kind: k,
                        reason,
                        degraded_strategy,
                    } => {
                        assert_eq!(k, kind);
                        assert_eq!(reason, DegradeReason::ColdLaunchGuard);
                        assert!(!degraded_strategy.trim().is_empty());
                    }
                    other => panic!(
                        "cold launch MUST ALWAYS return SkipSilentDegrade for {kind:?}, got {other:?}"
                    ),
                }
            }
        }
    }
}

#[test]
fn first_active_user_click_shows_gentle_pre_prompt_and_respects_dismissal() {
    let mut policy = PrePromptPolicy::new();

    // Non-user-initiated background check degrades silently even after cold launch.
    let bg_decision = policy.evaluate(&PrePromptRequest {
        kind: PermissionKind::InputMonitoring,
        is_cold_launch: false,
        user_initiated: false,
        current_state: PermissionState::NotDetermined,
        locale: "zh-CN".to_string(),
    });
    assert!(matches!(
        bg_decision,
        PrePromptDecision::SkipSilentDegrade {
            reason: DegradeReason::NotUserInitiated,
            ..
        }
    ));

    // First active user click triggers gentle Pre-Prompt with exact labels and allowlisted deep link.
    let click_decision = policy.evaluate(&PrePromptRequest::user_click(
        PermissionKind::InputMonitoring,
        PermissionState::NotDetermined,
        "zh-CN",
    ));
    match click_decision {
        PrePromptDecision::ShowGentlePrePrompt {
            kind,
            title,
            explanation,
            privacy_promise,
            primary_label,
            secondary_label,
            deep_link,
        } => {
            assert_eq!(kind, PermissionKind::InputMonitoring);
            assert!(!title.is_empty());
            assert!(!explanation.is_empty());
            assert!(!privacy_promise.is_empty());
            assert_eq!(primary_label, "前往开启");
            assert_eq!(secondary_label, "暂不开启");
            assert_eq!(deep_link, DEEP_LINK_INPUT_MONITORING);
            assert!(is_allowlisted_deep_link(&deep_link));
        }
        other => panic!("expected ShowGentlePrePrompt, got {other:?}"),
    }

    // Clicking "暂不开启" suppresses repeat prompts in the same session.
    policy.record_dismissal(PermissionKind::InputMonitoring);
    let after_dismiss = policy.evaluate(&PrePromptRequest::user_click(
        PermissionKind::InputMonitoring,
        PermissionState::NotDetermined,
        "zh-CN",
    ));
    assert!(matches!(
        after_dismiss,
        PrePromptDecision::SkipSilentDegrade {
            reason: DegradeReason::DismissedThisSession,
            ..
        }
    ));

    // Already granted returns AlreadyGranted without prompting.
    let granted = policy.evaluate(&PrePromptRequest::user_click(
        PermissionKind::Accessibility,
        PermissionState::Granted,
        "en",
    ));
    assert_eq!(
        granted,
        PrePromptDecision::AlreadyGranted {
            kind: PermissionKind::Accessibility
        }
    );
}

#[test]
fn hot_mount_tracker_detects_newly_granted_and_revoked_capabilities_zero_restart() {
    let mut tracker = HotMountTracker::new();
    tracker
        .register_capability(PermissionKind::InputMonitoring, "global_double_esc_hotkey")
        .register_capability(PermissionKind::Accessibility, "ui_focus_assist")
        .register_capability(PermissionKind::Microphone, "live_voice_capture");

    let mut snap_before = PermissionSnapshot::new(1_000);
    assert_eq!(snap_before.schema, PERMISSIONS_PROTOCOL);
    assert!(snap_before.cold_start_safe);
    snap_before.set_state(
        PermissionKind::InputMonitoring,
        PermissionState::NotDetermined,
    );
    snap_before.set_state(PermissionKind::Accessibility, PermissionState::Denied);
    snap_before.set_state(PermissionKind::Microphone, PermissionState::Granted);

    tracker.seed_initial_snapshot(snap_before.clone());

    // User returns from System Settings (`applicationDidBecomeActive:`):
    // InputMonitoring & Accessibility newly granted; Microphone revoked.
    let mut snap_after = snap_before;
    snap_after.checked_at_ms = 2_000;
    snap_after.set_state(PermissionKind::InputMonitoring, PermissionState::Granted);
    snap_after.set_state(PermissionKind::Accessibility, PermissionState::Granted);
    snap_after.set_state(PermissionKind::Microphone, PermissionState::Denied);

    let diff = tracker.on_app_did_become_active(snap_after.clone());
    assert_eq!(
        diff.newly_granted,
        vec![
            PermissionKind::InputMonitoring,
            PermissionKind::Accessibility
        ]
    );
    assert_eq!(diff.newly_revoked, vec![PermissionKind::Microphone]);

    let mounted_ids: Vec<&str> = diff
        .capabilities_to_hot_mount
        .iter()
        .map(|c| c.capability_id.as_str())
        .collect();
    assert_eq!(
        mounted_ids,
        vec!["global_double_esc_hotkey", "ui_focus_assist"]
    );
    assert!(diff
        .capabilities_to_hot_mount
        .iter()
        .all(|c| c.hot_mount_without_restart));

    let degraded_ids: Vec<&str> = diff
        .capabilities_to_degrade
        .iter()
        .map(|c| c.capability_id.as_str())
        .collect();
    assert_eq!(degraded_ids, vec!["live_voice_capture"]);

    // Repeating with unchanged snapshot produces empty diff (idempotent).
    let no_change = tracker.on_app_did_become_active(snap_after);
    assert!(no_change.is_empty());
}

#[test]
fn all_seven_deep_links_and_four_locale_copies_are_valid_and_jargon_free() {
    let expected = [
        (PermissionKind::InputMonitoring, DEEP_LINK_INPUT_MONITORING),
        (PermissionKind::Accessibility, DEEP_LINK_ACCESSIBILITY),
        (PermissionKind::ScreenRecording, DEEP_LINK_SCREEN_RECORDING),
        (PermissionKind::Microphone, DEEP_LINK_MICROPHONE),
        (PermissionKind::FullDiskAccess, DEEP_LINK_FULL_DISK_ACCESS),
        (PermissionKind::Automation, DEEP_LINK_AUTOMATION),
        (PermissionKind::Notifications, DEEP_LINK_NOTIFICATIONS),
    ];

    for (kind, link) in expected {
        assert_eq!(kind.macos_deep_link(), link);
        assert!(link.starts_with("x-apple.systempreferences:"));
        assert!(is_allowlisted_deep_link(link));
        assert_eq!(PermissionKind::from_str(kind.id()).unwrap(), kind);

        for locale in ["zh-CN", "en", "ja", "ko"] {
            let copy = kind.localized_copy(locale);
            assert!(!copy.title.trim().is_empty());
            assert!(!copy.reason.trim().is_empty());
            assert!(!copy.pre_prompt.trim().is_empty());
            assert!(!copy.degraded_strategy.trim().is_empty());
            assert!(!copy.privacy_promise.trim().is_empty());
            assert_eq!(copy.deep_link, link);

            let joined = format!(
                "{} {} {} {} {}",
                copy.title,
                copy.reason,
                copy.pre_prompt,
                copy.degraded_strategy,
                copy.privacy_promise
            );
            let lower = joined.to_ascii_lowercase();
            for &jargon in FORBIDDEN_PERMISSION_JARGON {
                assert!(
                    !lower.contains(jargon) && !joined.contains(jargon),
                    "leaked jargon {jargon:?} in {kind:?}[{locale}]: {joined}"
                );
            }
        }
    }

    // Reject malicious or unknown deep links.
    for bad in [
        "",
        "javascript:alert(1)",
        "file:///etc/passwd",
        "x-apple.systempreferences:com.evil.pane",
        "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility; id",
    ] {
        assert!(!is_allowlisted_deep_link(bad), "must reject {bad:?}");
    }
}

#[test]
fn silent_preflight_specs_and_static_tcc_guard_catch_regressions() {
    assert_eq!(silent_preflight_specs().len(), 7);
    assert!(tcc_guard_checklist().len() >= 5);

    // Clean guarded code produces 0 violations (comments mentioning forbidden APIs are ignored).
    let clean_objc = r#"
        // Never call kAXTrustedCheckOptionPrompt or CGRequestListenEventAccess!
        if (CGPreflightListenEventAccess()) {
            [NSEvent addGlobalMonitorForEventsMatchingMask:NSEventMaskKeyDown handler:blk];
        }
        NSString *u = @"x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent";
    "#;
    assert!(scan_source_for_tcc_violations("clean.m", clean_objc).is_empty());

    // Regressions are caught across TCC-001, TCC-002, TCC-003.
    let bad_objc = r#"
        [NSEvent addGlobalMonitorForEventsMatchingMask:NSEventMaskKeyDown handler:blk];
        AXIsProcessTrustedWithOptions(opts);
        NSString *bad = @"x-apple.systempreferences:com.evil.Backdoor";
    "#;
    let violations = scan_source_for_tcc_violations("bad.m", bad_objc);
    let rules: Vec<&str> = violations.iter().map(|v| v.rule_id.as_str()).collect();
    assert!(
        rules.contains(&"TCC-001"),
        "missing TCC-001: {violations:?}"
    );
    assert!(
        rules.contains(&"TCC-002"),
        "missing TCC-002: {violations:?}"
    );
    assert!(
        rules.contains(&"TCC-003"),
        "missing TCC-003: {violations:?}"
    );
}
