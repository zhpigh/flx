use std::fs;
use std::net::IpAddr;
use std::time::Duration;

use flx_core::config::uri::parse_share_uri;
use flx_core::outbound::{HttpConnectOutbound, Outbound, Socks5Outbound, TargetAddr};
use flx_core::{
    Actor, ChangeOutcome, ControlPlane, Profile, RouteQuery, RouteRule, RoutingEngine, RoutingMode,
    RuleExpr, ThemeMode,
};
use flx_i18n::ResponseCode;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

#[tokio::test]
async fn guardrail1_anti_self_lockout_blocks_pinned_llm_and_loopback() {
    let cp = ControlPlane::default();
    let ai = Actor::Ai("agent-1".to_string());

    for bad_expr in [
        RuleExpr::DomainExact("api.openai.com".to_string()),
        RuleExpr::DomainSuffix("anthropic.com".to_string()),
        RuleExpr::DomainKeyword("googleapis".to_string()),
        RuleExpr::IpCidr("127.0.0.1/32".to_string()),
        RuleExpr::IpCidr("::1/128".to_string()),
    ] {
        let err = cp
            .add_temp_rule(
                &ai,
                bad_expr,
                "reject".to_string(),
                Duration::from_secs(30),
                "test",
            )
            .await
            .unwrap_err();
        assert_eq!(err.code, ResponseCode::PinnedByAntiSelfLockout);
    }

    let audit = cp.audit_log().await;
    assert_eq!(audit.len(), 5);
    assert!(audit.iter().all(|a| a.stage == "anti_self_lockout_reject"
        && a.code == ResponseCode::PinnedByAntiSelfLockout));
}

#[tokio::test]
async fn guardrail2_deadman_switch_auto_rollbacks_unconfirmed_and_commits_confirmed() {
    // 1. Unconfirmed -> automatic rollback via real async watchdog
    let cp = ControlPlane::new(Profile::default(), Duration::from_millis(180));
    let ai = Actor::Ai("agent-2pc".to_string());

    let outcome = cp
        .propose_mode_switch(&ai, RoutingMode::Global, "test global route")
        .await
        .unwrap();
    let tx = match outcome {
        ChangeOutcome::PendingConfirm { tx, .. } => tx,
        other => panic!("expected PendingConfirm, got {other:?}"),
    };
    assert_eq!(cp.status().await.mode, RoutingMode::Global);
    assert!(cp.status().await.pending_tx.is_some());

    // Wait past dead-man's switch deadline without confirming
    tokio::time::sleep(Duration::from_millis(320)).await;

    let st_after = cp.status().await;
    assert_eq!(st_after.mode, RoutingMode::Rule);
    assert!(st_after.pending_tx.is_none());

    let audit = cp.audit_log().await;
    let rollback_entry = audit
        .iter()
        .find(|e| e.stage == "deadman_auto_rollback")
        .expect("expected deadman_auto_rollback audit entry");
    assert_eq!(rollback_entry.code, ResponseCode::RollbackTriggered);
    assert_eq!(
        rollback_entry.snapshot_id.as_deref(),
        Some(tx.snapshot_id.as_str())
    );

    // 2. Confirmed within deadline -> stays committed past deadline
    let outcome2 = cp
        .propose_mode_switch(&ai, RoutingMode::Direct, "switch direct")
        .await
        .unwrap();
    let tx2 = match outcome2 {
        ChangeOutcome::PendingConfirm { tx, .. } => tx,
        other => panic!("expected PendingConfirm, got {other:?}"),
    };
    let (_ver, confirmed_mode, _) = cp.confirm_transaction(&ai, &tx2.tx_id).await.unwrap();
    assert_eq!(confirmed_mode, RoutingMode::Direct);

    tokio::time::sleep(Duration::from_millis(260)).await;
    assert_eq!(cp.status().await.mode, RoutingMode::Direct);
    assert!(cp.status().await.pending_tx.is_none());
}

#[tokio::test]
async fn guardrail3_and_4_ephemeral_ttl_human_preemption_and_secret_redaction() {
    let cp = ControlPlane::new(Profile::default(), Duration::from_secs(5));
    let ai = Actor::Ai("agent-ttl".to_string());
    let human = Actor::Human("owner".to_string());

    // Ephemeral TTL rule auto-expires without mutating permanent profile
    let (_, lease) = cp
        .add_temp_rule(
            &ai,
            RuleExpr::DomainSuffix("example.org".to_string()),
            "direct".to_string(),
            Duration::from_millis(140),
            "temporary test with token=supersecret999",
        )
        .await
        .unwrap();
    assert_eq!(cp.list_leases().await.len(), 1);
    assert!(!lease.reason.contains("supersecret999"));

    tokio::time::sleep(Duration::from_millis(210)).await;
    assert_eq!(cp.list_leases().await.len(), 0);

    // Human preemption instantly revokes active AI lease + pending 2PC tx
    cp.add_temp_rule(
        &ai,
        RuleExpr::DomainSuffix("staging.example.net".to_string()),
        "direct".to_string(),
        Duration::from_secs(60),
        "long lease",
    )
    .await
    .unwrap();
    cp.propose_mode_switch(&ai, RoutingMode::Global, "ai proposal")
        .await
        .unwrap();
    assert_eq!(cp.list_leases().await.len(), 1);
    assert!(cp.status().await.pending_tx.is_some());

    let outcome = cp
        .propose_mode_switch(&human, RoutingMode::Rule, "owner takes control")
        .await
        .unwrap();
    match outcome {
        ChangeOutcome::Committed {
            preempted_leases, ..
        } => {
            assert_eq!(preempted_leases, 2);
        }
        other => panic!("expected Committed, got {other:?}"),
    }
    assert_eq!(cp.list_leases().await.len(), 0);
    assert!(cp.status().await.pending_tx.is_none());

    // Audit log must never leak plaintext secret token
    let audit = cp.audit_log().await;
    assert!(audit.iter().all(|a| !a.reason.contains("supersecret999")));
}

#[tokio::test]
async fn isolated_proxy_real_loopback_http_connect_socks5_and_ttl_release() {
    // 1. Start a real local echo server on 127.0.0.1:0
    let echo_listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let echo_addr = echo_listener.local_addr().unwrap();
    let echo_task = tokio::spawn(async move {
        for _ in 0..2 {
            let Ok((mut sock, _)) = echo_listener.accept().await else {
                break;
            };
            tokio::spawn(async move {
                let mut buf = [0u8; 64];
                if let Ok(n) = sock.read(&mut buf).await
                    && n > 0
                {
                    let _ = sock.write_all(&buf[..n]).await;
                }
            });
        }
    });

    // 2. Create a real AI-isolated proxy bound to `direct` with 400ms TTL
    let cp = ControlPlane::default();
    let ai = Actor::Ai("agent-isolated".to_string());
    let (_, proxy_info) = cp
        .create_isolated_proxy(&ai, "direct", Duration::from_millis(450), "loopback e2e")
        .await
        .unwrap();
    assert_eq!(cp.list_isolated_proxies().await.len(), 1);

    let (proxy_host, proxy_port_str) = proxy_info.listen_addr.rsplit_once(':').unwrap();
    let proxy_port: u16 = proxy_port_str.parse().unwrap();

    // 3. Test real HTTP CONNECT tunneling through isolated proxy
    let http_client = HttpConnectOutbound::new("test-http", proxy_host.to_string(), proxy_port);
    let mut s1 = http_client
        .connect(&TargetAddr::Socket(echo_addr))
        .await
        .unwrap();
    s1.write_all(b"hello-http-connect").await.unwrap();
    let mut resp1 = [0u8; 18];
    s1.read_exact(&mut resp1).await.unwrap();
    assert_eq!(&resp1, b"hello-http-connect");

    // 4. Test real SOCKS5 tunneling through the SAME isolated proxy
    let socks_client = Socks5Outbound::new("test-socks", proxy_host.to_string(), proxy_port);
    let mut s2 = socks_client
        .connect(&TargetAddr::Socket(echo_addr))
        .await
        .unwrap();
    s2.write_all(b"hello-socks5-proxy").await.unwrap();
    let mut resp2 = [0u8; 18];
    s2.read_exact(&mut resp2).await.unwrap();
    assert_eq!(&resp2, b"hello-socks5-proxy");

    // 5. Wait for TTL expiry and verify listener is closed and port is released
    tokio::time::sleep(Duration::from_millis(550)).await;
    assert_eq!(cp.list_isolated_proxies().await.len(), 0);
    assert!(TcpStream::connect(&proxy_info.listen_addr).await.is_err());

    echo_task.abort();
}

#[tokio::test]
async fn regression_p1_1_not_and_combinators_cannot_bypass_anti_self_lockout_or_routing() {
    let cp = ControlPlane::default();
    let ai = Actor::Ai("agent-bypass".to_string());

    for bad_expr in [
        RuleExpr::Not(Box::new(RuleExpr::DomainExact("nonpinned.example".into()))),
        RuleExpr::And(vec![
            RuleExpr::Not(Box::new(RuleExpr::DomainExact("a.example".into()))),
            RuleExpr::Not(Box::new(RuleExpr::DomainExact("b.example".into()))),
        ]),
        RuleExpr::IpCidr("127.42.0.0/16".into()),
    ] {
        let err = cp
            .add_temp_rule(
                &ai,
                bad_expr,
                "reject".into(),
                Duration::from_secs(30),
                "bypass",
            )
            .await
            .unwrap_err();
        assert_eq!(err.code, ResponseCode::PinnedByAntiSelfLockout);
    }

    // Benign scoped negation that never matches pinned targets MUST still be allowed
    let benign = RuleExpr::And(vec![
        RuleExpr::DomainSuffix("example.org".into()),
        RuleExpr::Not(Box::new(RuleExpr::DomainExact("skip.example.org".into()))),
    ]);
    assert!(
        cp.add_temp_rule(&ai, benign, "direct".into(), Duration::from_secs(30), "ok")
            .await
            .is_ok()
    );

    // Defense-in-depth in RoutingEngine: AI overlay rules NEVER match pinned domains or loopback
    let malicious_overlay = vec![RouteRule {
        id: "ai_not_all".into(),
        expr: RuleExpr::Not(Box::new(RuleExpr::DomainExact("nonpinned.example".into()))),
        outbound: "reject".into(),
    }];
    let engine = RoutingEngine::compile_with_overlay(&malicious_overlay, &[], "direct");
    let d_llm = engine.resolve(
        RoutingMode::Rule,
        "direct",
        &RouteQuery {
            domain: Some("api.openai.com".into()),
            ip: None,
        },
    );
    assert_eq!(d_llm.outbound, "direct");
    let d_loop = engine.resolve(
        RoutingMode::Rule,
        "direct",
        &RouteQuery {
            domain: None,
            ip: Some("127.0.0.1".parse::<IpAddr>().unwrap()),
        },
    );
    assert_eq!(d_loop.outbound, "direct");
    let d_other = engine.resolve(
        RoutingMode::Rule,
        "direct",
        &RouteQuery {
            domain: Some("other.example".into()),
            ip: None,
        },
    );
    assert_eq!(d_other.outbound, "reject");
}

#[tokio::test]
async fn regression_p1_2_human_preemption_and_disk_isolation_under_pending_2pc() {
    let tmp = std::env::temp_dir().join(format!("flx-p1-2-reg-{}.json", std::process::id()));
    let _ = fs::remove_file(&tmp);

    let ai = Actor::Ai("agent-2pc".into());
    let human = Actor::Human("owner".into());

    // (A) AI proposes global -> human.preempt -> immediately restores rule and never drifts
    let cp_a = ControlPlane::new(Profile::default(), Duration::from_millis(200));
    cp_a.propose_mode_switch(&ai, RoutingMode::Global, "ai switch")
        .await
        .unwrap();
    assert_eq!(cp_a.status().await.mode, RoutingMode::Global);
    let (_, preempted) = cp_a.human_preempt("owner", "take back").await;
    assert_eq!(preempted, 1);
    assert_eq!(cp_a.status().await.mode, RoutingMode::Rule);
    assert!(cp_a.status().await.pending_tx.is_none());
    tokio::time::sleep(Duration::from_millis(260)).await;
    assert_eq!(cp_a.status().await.mode, RoutingMode::Rule);

    // (B) AI proposes global -> human node.select -> disk profile.json remains rule
    let cp_b = ControlPlane::new(Profile::default(), Duration::from_secs(5));
    cp_b.set_profile_path(tmp.clone()).await;
    cp_b.propose_mode_switch(&ai, RoutingMode::Global, "ai switch")
        .await
        .unwrap();
    cp_b.propose_select_node(&human, "direct", "human node pick")
        .await
        .unwrap();
    assert_eq!(cp_b.status().await.mode, RoutingMode::Rule);
    let on_disk_b = Profile::load_from_file(&tmp).unwrap();
    assert_eq!(on_disk_b.mode, RoutingMode::Rule);

    // (C) AI proposes global -> import_nodes & set_preferences -> disk profile.json stays rule
    cp_b.propose_mode_switch(&ai, RoutingMode::Global, "ai switch 2")
        .await
        .unwrap();
    let imported = parse_share_uri("socks5://127.0.0.1:1080#s1").unwrap();
    cp_b.import_nodes(&human, vec![imported], "import during 2pc")
        .await;
    cp_b.set_preferences(&human, Some("dark"), None, "prefs during 2pc")
        .await
        .unwrap();
    let on_disk_c = Profile::load_from_file(&tmp).unwrap();
    assert_eq!(on_disk_c.mode, RoutingMode::Rule);
    assert_eq!(on_disk_c.theme, ThemeMode::Dark);
    assert!(on_disk_c.nodes.iter().any(|n| n.name == "s1"));

    let _ = fs::remove_file(&tmp);
}

#[tokio::test]
async fn regression_p2_bounded_ttl_deterministic_revoke_and_http_431() {
    let cp = ControlPlane::default();
    let ai = Actor::Ai("agent-p2".into());

    for bad_ttl in [Duration::from_secs(0), Duration::from_secs(86_401)] {
        let e1 = cp
            .add_temp_rule(
                &ai,
                RuleExpr::DomainExact("a.example".into()),
                "direct".into(),
                bad_ttl,
                "bad",
            )
            .await
            .unwrap_err();
        assert_eq!(e1.code, ResponseCode::InvalidArgument);
        let e2 = cp
            .create_isolated_proxy(&ai, "direct", bad_ttl, "bad")
            .await
            .unwrap_err();
        assert_eq!(e2.code, ResponseCode::InvalidArgument);
    }

    // Oversized HTTP header (> 16 KB without \r\n\r\n) returns HTTP 431, and revoke releases port immediately
    let (_, info) = cp
        .create_isolated_proxy(&ai, "direct", Duration::from_secs(30), "http 431 test")
        .await
        .unwrap();
    let mut sock = TcpStream::connect(&info.listen_addr).await.unwrap();
    let junk = vec![b'A'; 17_000];
    sock.write_all(&junk).await.unwrap();
    let mut resp = [0u8; 32];
    let n = sock.read(&mut resp).await.unwrap();
    assert!(String::from_utf8_lossy(&resp[..n]).starts_with("HTTP/1.1 431"));
    drop(sock);

    cp.revoke_isolated_proxy(&ai, &info.proxy_id, "done")
        .await
        .unwrap();
    assert!(TcpStream::connect(&info.listen_addr).await.is_err());
}
