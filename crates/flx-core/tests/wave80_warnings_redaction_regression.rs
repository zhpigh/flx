//! Wave 80 P1-1 regression tests:
//! - `sanitize_warning_node_name` redacts across the FULL input BEFORE UTF-8 char-boundary truncation
//!   (defeating >64-char prefix bypasses with trailing `@`, `?`, `://`, `=`, `&`, `user:pass`, or raw IPs).
//! - Synthetic `node.name` and `ImportWarning` NEVER leak malformed credentials or SSRF hosts.

use flx_core::config::uri::parse_share_uri;
use flx_core::subscription::{safe_warning_node_name, sanitize_warning_node_name};
use flx_core::{ImportWarningCode, import_subscription_auto};

#[test]
fn wave80_p1_1_sanitize_warning_node_name_redacts_before_utf8_truncation() {
    let long_prefix = "W80_LONG_SECRET_TOKEN_PREFIX_".repeat(3);
    assert!(long_prefix.chars().count() > 64);

    for dangerous in [
        format!("{long_prefix}@evil.example.net:443"),
        format!("{long_prefix}?token=W80_QUERY_SECRET_999"),
        format!("{long_prefix}https://evil.example.net/sub"),
        format!("{long_prefix}api_key=W80_EQ_SECRET&foo=bar"),
        format!("{long_prefix}my_user:my_secret_pw"),
        format!("{long_prefix} 169.254.169.254"),
        format!("{long_prefix} [fe80::1]"),
        "vless-my_user:W80_CRED_TOKEN:443".to_string(),
        "vless-169.254.169.254:443".to_string(),
        "ss-127.0.0.1:8388".to_string(),
        "ss-[::1]:8388".to_string(),
        "http:\r\n//evil.example/sub?token=abc".to_string(),
    ] {
        assert_eq!(
            sanitize_warning_node_name(&dangerous),
            None,
            "dangerous warning name MUST be fully redacted: {dangerous:?}"
        );
    }

    // Safe long multi-byte UTF-8 name truncates cleanly on char boundaries (64 chars, zero panic).
    let long_utf8 = "🇭🇰香港低延迟专线节点-".repeat(12);
    let truncated = sanitize_warning_node_name(&long_utf8).expect("safe utf8 name allowed");
    assert_eq!(truncated.chars().count(), 64);
    assert!(long_utf8.starts_with(&truncated));

    // safe_warning_node_name suppresses SsrfHostRejected, MalformedNode, ControlCharRejected, and server echoes.
    assert_eq!(
        safe_warning_node_name(
            ImportWarningCode::SsrfHostRejected,
            "Bad-SSRF",
            "169.254.169.254"
        ),
        None
    );
    assert_eq!(
        safe_warning_node_name(ImportWarningCode::MalformedNode, "Bad-Node", "bad:host"),
        None
    );
    assert_eq!(
        safe_warning_node_name(
            ImportWarningCode::InvalidPort,
            "ss-198.51.100.10:0",
            "198.51.100.10"
        ),
        None
    );
    assert_eq!(
        safe_warning_node_name(
            ImportWarningCode::InvalidPort,
            "HK-Node-01",
            "198.51.100.10"
        ),
        Some("HK-Node-01")
    );
}

#[test]
fn wave80_p1_1_synthetic_node_name_and_import_warnings_never_leak_creds_or_ssrf() {
    let raw_cred = "W80_MALFORMED_USER:W80_MALFORMED_SECRET_PASS";
    let malformed_uri = format!("vless://{raw_cred}");
    let parsed_malformed = parse_share_uri(&malformed_uri).expect("uri parses before validation");
    assert_eq!(parsed_malformed.name, "vless-node:443");
    assert!(!parsed_malformed.name.contains("W80_MALFORMED"));

    let ssrf_uri = "vless://550e8400-e29b-41d4-a716-446655440000@169.254.169.254:443";
    let parsed_ssrf = parse_share_uri(ssrf_uri).expect("uri parses before validation");
    assert_eq!(parsed_ssrf.name, "vless-node:443");
    assert!(!parsed_ssrf.name.contains("169.254.169.254"));

    // 1. URI bundle with malformed credential URI + fragmentless SSRF URI + valid node.
    let bundle = format!(
        "vless://550e8400-e29b-41d4-a716-446655440000@198.51.100.10:443#Valid-Edge\n\
         {malformed_uri}\n\
         {ssrf_uri}\n"
    );
    let uri_res = import_subscription_auto(&bundle).expect("valid node survives");
    assert_eq!(uri_res.nodes.len(), 1);
    assert_eq!(uri_res.skipped_count, 2);
    assert!(
        uri_res
            .structured_warnings
            .iter()
            .all(|w| w.node_name.is_none()),
        "malformed & SSRF warnings must omit node_name: {:?}",
        uri_res.structured_warnings
    );

    // 2. SIP008 remarkless SSRF entry + valid server.
    let sip008 = r#"{"version":1,"servers":[
        {"server":"169.254.169.254","server_port":8388,"method":"aes-256-gcm","password":"W80_SIP_SECRET"},
        {"remarks":"OK-SS","server":"198.51.100.20","server_port":8388,"method":"2022-blake3-aes-128-gcm","password":"W80_SIP_OK_PW"}
    ]}"#;
    let sip_res = import_subscription_auto(sip008).expect("sip008 valid node survives");
    assert_eq!(sip_res.nodes.len(), 1);
    assert_eq!(sip_res.skipped_count, 1);
    assert_eq!(
        sip_res.structured_warnings[0].code,
        ImportWarningCode::SsrfHostRejected
    );
    assert_eq!(sip_res.structured_warnings[0].node_name, None);

    // 3. Clash YAML with >64-char token-bearing node names failing InvalidPort.
    let overlong_token_prefix =
        "W80_OVERLONG_CLASH_CRED_PREFIX_0123456789_0123456789_0123456789_XXXX";
    assert!(overlong_token_prefix.len() > 64);
    let clash_yaml = format!(
        "proxies:\n\
         \x20 - {{ name: \"Good-HK\", type: vless, server: 198.51.100.30, port: 443, uuid: 550e8400-e29b-41d4-a716-446655440000 }}\n\
         \x20 - {{ name: \"{overlong_token_prefix}?token=W80_TRAIL_SECRET\", type: trojan, server: 198.51.100.31, port: 0, password: pw }}\n\
         \x20 - {{ name: \"{overlong_token_prefix}@evil.example\", type: trojan, server: 198.51.100.32, port: 0, password: pw }}\n"
    );
    let clash_res = import_subscription_auto(&clash_yaml).expect("clash valid node survives");
    assert_eq!(clash_res.nodes.len(), 1);
    assert_eq!(clash_res.skipped_count, 2);
    assert!(
        clash_res
            .structured_warnings
            .iter()
            .all(|w| w.node_name.is_none()),
        "overlong secret names must be fully redacted before truncation: {:?}",
        clash_res.structured_warnings
    );

    let serialized = [
        serde_json::to_string(&uri_res).unwrap(),
        serde_json::to_string(&sip_res).unwrap(),
        serde_json::to_string(&clash_res).unwrap(),
    ]
    .join("\n");
    for forbidden in [
        "W80_MALFORMED_USER",
        "W80_MALFORMED_SECRET_PASS",
        "169.254.169.254",
        "W80_SIP_SECRET",
        "W80_SIP_OK_PW",
        "W80_OVERLONG_CLASH_CRED_PREFIX",
        "W80_TRAIL_SECRET",
    ] {
        assert!(
            !serialized.contains(forbidden),
            "forbidden secret/host `{forbidden}` leaked in serialized output: {serialized}"
        );
    }
}
