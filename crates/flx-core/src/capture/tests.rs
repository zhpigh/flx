use std::time::Duration;

use super::*;

#[test]
fn sensitive_domains_fail_closed_bypass() {
    for (host, expected) in [
        ("online.icbc.com.cn", BypassReason::BankingFinance),
        ("www.bankofchina.com", BypassReason::BankingFinance),
        ("api.stripe.com", BypassReason::BankingFinance),
        ("pay.example.org", BypassReason::BankingFinance),
        ("idmsa.apple.com", BypassReason::AppleSystem),
        ("gateway.icloud.com", BypassReason::AppleSystem),
        ("accounts.google.com", BypassReason::OAuthIdentity),
        ("login.microsoftonline.com", BypassReason::OAuthIdentity),
        ("oauth.github.example", BypassReason::OAuthIdentity),
        ("vault.1password.com", BypassReason::PasswordVault),
        ("app.bitwarden.com", BypassReason::PasswordVault),
        ("localhost", BypassReason::LoopbackOrPrivate),
        ("sub.localhost", BypassReason::LoopbackOrPrivate),
        ("printer.local", BypassReason::LoopbackOrPrivate),
        ("127.0.0.1", BypassReason::LoopbackOrPrivate),
        ("10.0.0.5", BypassReason::LoopbackOrPrivate),
        ("172.16.1.2", BypassReason::LoopbackOrPrivate),
        ("192.168.1.10", BypassReason::LoopbackOrPrivate),
        ("169.254.169.254", BypassReason::LoopbackOrPrivate),
        ("::1", BypassReason::LoopbackOrPrivate),
        ("fe80::1", BypassReason::LoopbackOrPrivate),
        ("", BypassReason::InvalidHost),
        ("bad\r\nhost.com", BypassReason::InvalidHost),
    ] {
        assert_eq!(
            check_sensitive_bypass(host, &[]),
            Some(expected),
            "host '{host}' must bypass with {expected:?}"
        );
    }
    assert_eq!(check_sensitive_bypass("api.example.org", &[]), None);
    assert_eq!(
        check_sensitive_bypass("secret.corp.example", &["corp.example".to_string()]),
        Some(BypassReason::CustomBypassList)
    );
}

#[test]
fn rewrite_and_mock_never_apply_to_sensitive_domains() {
    let mut engine = CaptureEngine::new(32);
    engine
        .set_rewrite_rules(vec![RewriteRule {
            id: "rw-all".to_string(),
            enabled: true,
            host: "*".to_string(),
            path_prefix: Some("/".to_string()),
            method: None,
            set_request_headers: vec![HeaderPair::new("X-Injected", "yes")],
            remove_request_headers: vec!["User-Agent".to_string()],
            set_response_headers: vec![HeaderPair::new("X-Resp", "1")],
            remove_response_headers: vec![],
            rewrite_url: Some("/rewritten".to_string()),
            mock_response: Some(MockResponseSpec {
                status: 201,
                headers: vec![HeaderPair::new("Content-Type", "application/json")],
                body: r#"{"mock":true}"#.to_string(),
            }),
        }])
        .unwrap();

    // Normal domain IS rewritten/mocked
    let ok = engine.evaluate_request(
        "api.example.test",
        "GET",
        "http://api.example.test/v1/items?page=1",
        &[HeaderPair::new("User-Agent", "test")],
    );
    assert!(ok.applied);
    assert_eq!(ok.bypassed_reason, None);
    assert_eq!(ok.url, "http://api.example.test/rewritten?page=1");
    assert!(ok.mock_response.is_some());
    assert!(ok.request_headers.iter().any(|h| h.name == "X-Injected"));
    assert!(!ok.request_headers.iter().any(|h| h.name == "User-Agent"));

    // Sensitive domains ALWAYS fail-closed bypass even under wildcard "*" rule
    for host in [
        "bankofchina.com",
        "idmsa.apple.com",
        "accounts.google.com",
        "localhost",
        "127.0.0.1",
    ] {
        let out = engine.evaluate_request(
            host,
            "GET",
            &format!("https://{host}/login"),
            &[HeaderPair::new("User-Agent", "test")],
        );
        assert!(
            !out.applied,
            "sensitive host {host} must never be rewritten"
        );
        assert!(out.bypassed_reason.is_some());
        assert!(out.mock_response.is_none());
        assert_eq!(out.url, format!("https://{host}/login"));
        assert!(!out.request_headers.iter().any(|h| h.name == "X-Injected"));
    }
}

#[test]
fn har_1_2_export_strictly_redacts_secrets_and_preserves_real_timings() {
    let mut engine = CaptureEngine::new(4);
    let e1 = engine.record(CaptureRecordInput {
        started_at_ms: 1_760_000_000_123,
        method: "GET".to_string(),
        raw_url: "https://user:pass@api.example.test/v1?token=tok_secret_1&api_key=k_secret_2&page=2#access_token=frag_sec"
            .to_string(),
        host: "api.example.test".to_string(),
        scheme: "https".to_string(),
        status: Some(200),
        timings: WaterfallTimings {
            dns_ms: Some(measured_stage_ms(Duration::from_micros(200))),
            connect_ms: Some(12),
            tls_ms: Some(18),
            ttfb_ms: Some(25),
            total_ms: Some(40),
        },
        request_bytes: 128,
        response_bytes: 512,
        decrypted: true,
        bypassed_reason: None,
        rewritten: true,
        mocked: false,
        matched_rule_id: Some("rw-1".to_string()),
        request_headers: vec![
            HeaderPair::new("Authorization", "Bearer super_secret_bearer"),
            HeaderPair::new("Proxy-Authorization", "Basic dXNlcjpwYXNz"),
            HeaderPair::new("Cookie", "sid=cookie_secret_99"),
            HeaderPair::new("X-Api-Key", "apikey_secret_88"),
            HeaderPair::new("X-Custom-Token", "tok_hdr_77"),
            HeaderPair::new("Accept", "application/json"),
        ],
        response_headers: vec![
            HeaderPair::new("Set-Cookie", "sid=resp_cookie_secret; HttpOnly"),
            HeaderPair::new("Content-Type", "application/json"),
        ],
        request_body: Vec::new(),
    });
    assert_eq!(e1.dns_ms, Some(1));
    assert_eq!(e1.bytes, 640);
    assert!(!e1.url.contains("tok_secret_1"));
    assert!(!e1.url.contains("k_secret_2"));
    assert!(!e1.url.contains("frag_sec"));
    assert!(!e1.url.contains("user:pass"));
    assert!(e1.url.contains("page=2"));

    let (har_json, count) = engine.export_har(50, None, None);
    assert_eq!(count, 1);
    for leaked in [
        "super_secret_bearer",
        "dXNlcjpwYXNz",
        "cookie_secret_99",
        "apikey_secret_88",
        "tok_hdr_77",
        "resp_cookie_secret",
        "tok_secret_1",
        "k_secret_2",
        "frag_sec",
        "user:pass",
    ] {
        assert!(!har_json.contains(leaked), "HAR leaked secret '{leaked}'");
    }

    let parsed: serde_json::Value = serde_json::from_str(&har_json).unwrap();
    assert_eq!(parsed["log"]["version"], "1.2");
    assert_eq!(parsed["log"]["creator"]["name"], "flx");
    let ent = &parsed["log"]["entries"][0];
    assert_eq!(ent["timings"]["dns"], 1);
    assert_eq!(ent["timings"]["connect"], 12);
    assert_eq!(ent["timings"]["ssl"], 18);
    assert_eq!(ent["timings"]["wait"], 25);
    assert_eq!(ent["time"], 40);
    assert_eq!(ent["request"]["headers"][0]["value"], "[REDACTED]");
    assert_eq!(ent["request"]["headers"][5]["value"], "application/json");
    assert_eq!(ent["response"]["headers"][0]["value"], "[REDACTED]");
}

#[test]
fn ring_buffer_evicts_oldest_and_validates_rules_strictly() {
    let mut engine = CaptureEngine::new(2);
    for i in 0..4 {
        engine.record(CaptureRecordInput {
            started_at_ms: 1000 + i,
            method: "GET".to_string(),
            raw_url: format!("http://api.example.test/{i}"),
            host: "api.example.test".to_string(),
            scheme: "http".to_string(),
            status: Some(200),
            timings: WaterfallTimings {
                total_ms: Some(5),
                ..Default::default()
            },
            request_bytes: 10,
            response_bytes: 20,
            decrypted: true,
            bypassed_reason: None,
            rewritten: false,
            mocked: false,
            matched_rule_id: None,
            request_headers: vec![],
            response_headers: vec![],
            request_body: vec![],
        });
    }
    let page = engine.query_waterfall(&WaterfallQuery::default());
    assert_eq!(page.total_count, 2);
    assert_eq!(page.entries[0].id, "cap-4");
    assert_eq!(page.entries[1].id, "cap-3");

    // Reject CRLF header smuggling
    let bad_rule = RewriteRule {
        id: "bad-crlf".to_string(),
        enabled: true,
        host: "api.example.test".to_string(),
        path_prefix: None,
        method: None,
        set_request_headers: vec![HeaderPair::new("X-Test", "ok\r\nEvil: 1")],
        remove_request_headers: vec![],
        set_response_headers: vec![],
        remove_response_headers: vec![],
        rewrite_url: None,
        mock_response: None,
    };
    assert!(engine.set_rewrite_rules(vec![bad_rule]).is_err());
}
