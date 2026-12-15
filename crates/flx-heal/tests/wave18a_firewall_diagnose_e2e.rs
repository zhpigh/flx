//! Wave 18A-Core cross-OS read-only firewall diagnosis & localization E2E tests (`flx-heal`).

use std::path::Path;

use flx_heal::{
    FirewallOs, FirewallStatus, build_firewall_diagnosis, diagnose_firewall,
    parse_linux_firewall_output, parse_macos_socketfilterfw_output, parse_windows_netsh_output,
};
use flx_i18n::LocaleCatalog;

#[test]
fn firewall_readonly_probe_all_6_os_and_localized_guidance_steps() {
    let mut catalog = LocaleCatalog::new();
    let locales_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../locales");
    catalog.load_external_dir(&locales_dir).unwrap();

    // 1. Live host read-only probe never mutates host state
    let host_diag = diagnose_firewall(FirewallOs::current(), &catalog, "zh-Hans", 0);
    assert!(host_diag.read_only_probe);
    assert!((1..=3).contains(&host_diag.guidance_steps.len()));
    assert!(!host_diag.summary.is_empty());

    // 2. Verify all 6 OSes, deep links, one-click capability, and localization (en / zh-Hans / ja / ar)
    for os in FirewallOs::ALL {
        let en =
            build_firewall_diagnosis(os, FirewallStatus::Blocked, "test_probe", &catalog, "en", 1);
        let zh = build_firewall_diagnosis(
            os,
            FirewallStatus::Blocked,
            "test_probe",
            &catalog,
            "zh-Hans",
            1,
        );
        let ja =
            build_firewall_diagnosis(os, FirewallStatus::Unknown, "test_probe", &catalog, "ja", 2);
        let ar =
            build_firewall_diagnosis(os, FirewallStatus::Open, "test_probe", &catalog, "ar", 3);

        assert!(en.read_only_probe);
        assert!((1..=3).contains(&en.guidance_steps.len()));
        assert_eq!(en.guidance_steps.len(), zh.guidance_steps.len());
        assert_ne!(en.summary, zh.summary);
        assert_ne!(en.summary, ja.summary);
        assert_eq!(ar.guidance_steps.len(), 1);
        assert!(en.settings_deep_link.is_some());

        for (e_step, z_step) in en.guidance_steps.iter().zip(zh.guidance_steps.iter()) {
            assert_ne!(
                e_step.text, z_step.text,
                "zh-Hans must not hardcode English"
            );
            assert!(
                z_step
                    .text
                    .chars()
                    .any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c)),
                "zh-Hans guidance must contain Chinese: {}",
                z_step.text
            );
        }

        match os {
            FirewallOs::Macos => {
                assert!(!en.supports_one_click_fix);
                assert_eq!(
                    en.settings_deep_link.as_deref(),
                    Some("x-apple.systempreferences:com.apple.Network-Settings.extension")
                );
            }
            FirewallOs::Windows | FirewallOs::Linux => {
                assert!(en.supports_one_click_fix);
            }
            FirewallOs::Ios | FirewallOs::Android | FirewallOs::Harmonyos => {
                assert!(!en.supports_one_click_fix);
            }
        }
    }

    // 3. Pure OS output parsers
    assert_eq!(
        parse_macos_socketfilterfw_output("Firewall is disabled. (State = 0)", ""),
        FirewallStatus::Open
    );
    assert_eq!(
        parse_macos_socketfilterfw_output(
            "Firewall is enabled. (State = 1)",
            "Block all incoming connections is enabled"
        ),
        FirewallStatus::Blocked
    );
    assert_eq!(
        parse_macos_socketfilterfw_output(
            "Firewall is enabled. (State = 1)",
            "Block all incoming connections is disabled"
        ),
        FirewallStatus::Open
    );
    assert_eq!(
        parse_linux_firewall_output("Status: active\nDefault: deny (incoming)"),
        FirewallStatus::Blocked
    );
    assert_eq!(
        parse_linux_firewall_output("Status: inactive"),
        FirewallStatus::Open
    );
    assert_eq!(
        parse_windows_netsh_output(
            "Domain Profile Settings:\nState                                 ON\n"
        ),
        FirewallStatus::Blocked
    );
    assert_eq!(
        parse_windows_netsh_output(
            "Domain Profile Settings:\nState                                 OFF\n"
        ),
        FirewallStatus::Open
    );
}
