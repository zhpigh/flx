//! Wave 8A negative-control unit tests for L-011 / L-014 host parsing hardening.
//! Verifies ASCII control bytes, CRLF, NUL, Unicode line/space/invisible controls,
//! and leading/trailing whitespace mixed with `userinfo@host` are rejected fail-closed
//! BEFORE any trim() or userinfo@ stripping occurs.

use flx_core::diagnose::parse_diagnose_url;
use flx_core::{
    AntiSelfLockoutPins, IntentRoute, KeyExchangeSuite, PlaneContext, QosClass, TransportMedium,
    extract_canonical_host, plan_intent_route,
};
use flx_i18n::ResponseCode;

fn assert_host_rejected(raw: &str, label: &str) {
    let err = extract_canonical_host(raw).expect_err(&format!(
        "expected extract_canonical_host to reject {label}: {raw:?}"
    ));
    assert_eq!(err.code, ResponseCode::InvalidArgument, "case {label}");
    assert!(
        parse_diagnose_url(raw).is_err(),
        "expected parse_diagnose_url to reject {label}: {raw:?}"
    );
}

#[test]
fn rejects_crlf_and_nul_before_trim_and_userinfo() {
    for (label, raw) in [
        ("leading_cr", "\rhttps://api.openai.com/v1"),
        ("trailing_lf", "https://api.openai.com/v1\n"),
        ("trailing_crlf", "example.com:443\r\n"),
        ("userinfo_crlf", "https://user\r\n@api.openai.com/v1"),
        ("userinfo_nul", "https://user\0@api.openai.com/v1"),
        ("host_nul", "api.openai.com\0.evil.test"),
        ("path_crlf", "https://example.com/a\r\nX-Injected: 1"),
    ] {
        assert_host_rejected(raw, label);
    }
}

#[test]
fn rejects_all_ascii_control_bytes_zero_through_1f_and_7f() {
    for b in 0x00u8..=0x1Fu8 {
        let ch = b as char;
        let leading = format!("{ch}example.com");
        let in_userinfo = format!("https://u{ch}s@example.com/path");
        let trailing = format!("example.com{ch}");
        assert_host_rejected(&leading, &format!("ascii_ctrl_lead_0x{b:02X}"));
        assert_host_rejected(&in_userinfo, &format!("ascii_ctrl_userinfo_0x{b:02X}"));
        assert_host_rejected(&trailing, &format!("ascii_ctrl_trail_0x{b:02X}"));
    }
    assert_host_rejected("example.com\x7F", "ascii_del_0x7F");
    assert_host_rejected("https://user\x7F@example.com", "ascii_del_userinfo");
}

#[test]
fn rejects_unicode_whitespace_line_separators_and_invisible_controls() {
    for (label, raw) in [
        ("nel_u0085_lead", "\u{0085}example.com"),
        ("nel_u0085_userinfo", "https://user\u{0085}@example.com"),
        ("line_sep_u2028_lead", "\u{2028}https://example.com"),
        ("para_sep_u2029_trail", "https://example.com\u{2029}"),
        ("bom_ufeff_lead", "\u{FEFF}example.com"),
        ("bom_ufeff_userinfo", "https://user\u{FEFF}@example.com"),
        ("nbsp_u00a0", "https://user\u{00A0}@example.com"),
        ("zwsp_u200b", "ex\u{200B}ample.com"),
        ("ideographic_space_u3000", "\u{3000}example.com"),
        ("c1_ctrl_u009b", "https://example.com/\u{009B}31m"),
    ] {
        assert_host_rejected(raw, label);
    }
}

#[test]
fn rejects_leading_trailing_and_embedded_spaces_around_userinfo_and_host() {
    for (label, raw) in [
        ("leading_space", " example.com"),
        ("trailing_space", "example.com "),
        ("space_before_userinfo", " https://user@api.openai.com"),
        ("space_in_userinfo", "https://us er@api.openai.com"),
        ("space_after_at", "https://user@ api.openai.com"),
        ("tab_in_host", "https://user@\texample.com"),
    ] {
        assert_host_rejected(raw, label);
    }
}

#[test]
fn plan_intent_route_fail_closes_control_chars_without_pre_trim_bypass() {
    let pins = AntiSelfLockoutPins::default();
    let outbounds = vec!["direct".to_string(), "us-edge".to_string()];

    for raw in [
        "\r\nhttps://api.openai.com/v1",
        "\u{2028}user@example.com",
        "https://user\0@example.com",
        " https://user@example.com ",
        "\u{FEFF}example.com",
    ] {
        let intent = IntentRoute {
            target: raw.to_string(),
            capability: None,
            preferred_region: None,
            qos_class: Some(QosClass::ControlTunnel),
            max_latency_ms: None,
            ttl_secs: 60,
            preferred_medium: TransportMedium::IpInternet,
            preferred_kex: KeyExchangeSuite::HybridX25519MlKem768,
            plane_context: PlaneContext::default(),
        };
        let err = plan_intent_route(&intent, &outbounds, &pins)
            .expect_err(&format!("plan_intent_route must reject {raw:?}"));
        assert_eq!(err.code, ResponseCode::InvalidArgument);
    }
}

#[test]
fn valid_canonical_hosts_and_qos_aliases_still_parse_cleanly() {
    assert_eq!(
        extract_canonical_host("https://user@api.openai.com:443/v1?q=1#x").unwrap(),
        "api.openai.com"
    );
    assert_eq!(extract_canonical_host("github.com.").unwrap(), "github.com");
    assert_eq!(
        extract_canonical_host("[2001:db8::1]:443").unwrap(),
        "2001:db8::1"
    );
    assert_eq!(extract_canonical_host("::1").unwrap(), "::1");

    assert_eq!(
        QosClass::parse("ControlTunnel"),
        Some(QosClass::ControlTunnel)
    );
    assert_eq!(
        QosClass::parse("control_tunnel"),
        Some(QosClass::ControlTunnel)
    );
    assert_eq!(QosClass::parse("RealtimeAv"), Some(QosClass::RealtimeAv));
    assert_eq!(
        QosClass::parse("ObjectStream"),
        Some(QosClass::ObjectStream)
    );
    assert_eq!(QosClass::parse("unknown_qos"), None);
}
