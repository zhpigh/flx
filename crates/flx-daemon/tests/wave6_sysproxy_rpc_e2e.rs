use std::net::SocketAddr;
use std::time::Duration;

use flx_daemon::{DaemonClient, DaemonConfig, start_daemon};
use flx_heal::EscalationTier;
use flx_i18n::ResponseCode;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, UdpSocket};

async fn spawn_tcp_echo() -> SocketAddr {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                while let Ok(n) = sock.read(&mut buf).await {
                    if n == 0 || sock.write_all(&buf[..n]).await.is_err() {
                        break;
                    }
                }
            });
        }
    });
    addr
}

async fn spawn_udp_echo() -> SocketAddr {
    let sock = UdpSocket::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = sock.local_addr().unwrap();
    tokio::spawn(async move {
        let mut buf = [0u8; 2048];
        while let Ok((n, peer)) = sock.recv_from(&mut buf).await {
            let _ = sock.send_to(&buf[..n], peer).await;
        }
    });
    addr
}

#[tokio::test]
async fn daemon_sysproxy_status_restore_taint_guard_and_status_metadata() {
    let dir = std::env::temp_dir().join(format!("flx-wave6-daemon-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sock_path = dir.join("flx.sock");
    let token_path = dir.join("flx.token");

    let handle = start_daemon(DaemonConfig {
        socket_path: sock_path.clone(),
        token_file: token_path.clone(),
        profile_path: None,
        confirm_window: Duration::from_millis(200),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: Some("127.0.0.1:0".parse().unwrap()),
    })
    .await
    .unwrap();

    let client = DaemonClient::new(&sock_path, handle.token.clone(), Some("en".to_string()));

    // 1. status includes 6 themes, >= 200 locales, live mixed_listen, and tun_capability
    let st = client.call("status", json!({})).await;
    assert_eq!(st.code, ResponseCode::Ok);
    assert_eq!(st.facts["available_themes"].as_array().unwrap().len(), 6);
    assert!(st.facts["supported_locales_count"].as_u64().unwrap() >= 200);
    assert!(
        st.facts["mixed_listen"]
            .as_str()
            .unwrap()
            .starts_with("127.0.0.1:")
    );
    assert!(st.facts["tun_capability"]["effective_mode"].is_string());

    // 2. sysproxy.status succeeds read-only without mutating host OS
    let sp = client.call("sysproxy.status", json!({})).await;
    assert_eq!(sp.code, ResponseCode::Ok);
    assert_eq!(sp.facts["managed_active"], json!(false));
    assert_eq!(sp.facts["snapshot_present"], json!(false));

    // 3. UntrustedExternal is rejected fail-closed on sysproxy.restore (L-010)
    let untrusted = client
        .call(
            "sysproxy.restore",
            json!({
                "actor_kind": "ai",
                "actor_id": "ext",
                "trust": "untrusted_external"
            }),
        )
        .await;
    assert_eq!(untrusted.code, ResponseCode::Unauthorized);

    // 4. Trusted restore increments state_version and writes a redacted audit record (L-008)
    let v_before = client.call("status", json!({})).await.facts["state_version"]
        .as_u64()
        .unwrap();
    let restored = client
        .call(
            "sysproxy.restore",
            json!({
                "actor_kind": "human",
                "actor_id": "owner",
                "reason": "manual restore password=super-secret-value"
            }),
        )
        .await;
    assert_eq!(restored.code, ResponseCode::Ok);
    assert_eq!(restored.facts["restored"], json!(false));
    let v_after = restored.facts["state_version"].as_u64().unwrap();
    assert!(
        v_after > v_before,
        "sysproxy.restore must increment state_version ({v_before} -> {v_after})"
    );

    let audit = client.call("audit.list", json!({})).await;
    assert_eq!(audit.code, ResponseCode::Ok);
    let entries = audit.facts["entries"].as_array().unwrap();
    let restore_entry = entries
        .iter()
        .find(|e| e["stage"] == "sysproxy_restore" && e["state_version"] == json!(v_after))
        .expect("audit.list must contain sysproxy_restore entry at new state_version");
    let serialized_entry = serde_json::to_string(restore_entry).unwrap();
    assert!(
        !serialized_entry.contains("super-secret-value"),
        "sysproxy_restore audit entry must redact secrets"
    );

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn regression_heal_run_escalation_tier_serde_roundtrip_and_fail_closed() {
    let tcp_addr = spawn_tcp_echo().await;
    let udp_addr = spawn_udp_echo().await;

    let dir = std::env::temp_dir().join(format!("flx-wave6-heal-tier-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sock_path = dir.join("flx.sock");
    let token_path = dir.join("flx.token");

    let handle = start_daemon(DaemonConfig {
        socket_path: sock_path.clone(),
        token_file: token_path.clone(),
        profile_path: None,
        confirm_window: Duration::from_millis(200),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();
    let client = DaemonClient::new(&sock_path, handle.token.clone(), Some("en".to_string()));

    // 1. Exhaustive round-trip over ALL EscalationTier variants via serde snake_case & as_str()
    for tier in EscalationTier::ALL {
        let serde_val = serde_json::to_value(tier).unwrap();
        let serde_str = serde_val.as_str().expect("tier serializes to JSON string");
        assert_eq!(
            EscalationTier::parse_wire(serde_str),
            Some(tier),
            "parse_wire must round-trip serde string '{serde_str}'"
        );
        assert_eq!(
            EscalationTier::parse_wire(tier.as_str()),
            Some(tier),
            "parse_wire must round-trip as_str '{}'",
            tier.as_str()
        );
        // Verify serde deserialization accepts both canonical serde output and as_str
        let de_canonical: EscalationTier = serde_json::from_value(serde_val.clone()).unwrap();
        let de_as_str: EscalationTier = serde_json::from_value(json!(tier.as_str())).unwrap();
        assert_eq!(de_canonical, tier);
        assert_eq!(de_as_str, tier);

        // Drive real heal.run RPC with the exact serde-serialized tier string
        let cand_addr = if tier == EscalationTier::UdpQuic {
            udp_addr
        } else {
            tcp_addr
        };
        let resp = client
            .call(
                "heal.run",
                json!({
                    "target": cand_addr.to_string(),
                    "timeout_ms": 1000,
                    "min_throughput_kbps": 1,
                    "candidates": [{
                        "name": format!("cand-{serde_str}"),
                        "tier": serde_str,
                        "addr": cand_addr.to_string()
                    }],
                    "actor_kind": "human",
                    "actor_id": "owner"
                }),
            )
            .await;
        assert_eq!(resp.code, ResponseCode::Ok);
        assert_eq!(
            resp.facts["report"]["attempts"][0]["tier"], serde_val,
            "heal.run must preserve tier '{serde_str}' without downgrading to direct"
        );
        assert_eq!(resp.facts["report"]["winning_tier"], serde_val);
    }

    // 2. Verify backward-compatible aliases (`relay_443`, `relay`, `udp`, `tls`) all resolve accurately
    for (alias, expected) in [
        ("relay443", EscalationTier::Relay443),
        ("relay_443", EscalationTier::Relay443),
        ("relay", EscalationTier::Relay443),
        ("udp", EscalationTier::UdpQuic),
        ("tls", EscalationTier::TcpTls),
    ] {
        let cand_addr = if expected == EscalationTier::UdpQuic {
            udp_addr
        } else {
            tcp_addr
        };
        let resp = client
            .call(
                "heal.run",
                json!({
                    "target": cand_addr.to_string(),
                    "timeout_ms": 1000,
                    "min_throughput_kbps": 1,
                    "candidates": [{
                        "name": format!("alias-{alias}"),
                        "tier": alias,
                        "addr": cand_addr.to_string()
                    }],
                    "actor_kind": "human",
                    "actor_id": "owner"
                }),
            )
            .await;
        assert_eq!(resp.code, ResponseCode::Ok);
        assert_eq!(
            resp.facts["report"]["winning_tier"],
            serde_json::to_value(expected).unwrap(),
            "alias '{alias}' must map to {expected:?}"
        );
    }

    // 3. Fail-Closed L-010: unknown tier strings and non-string JSON types MUST return InvalidArgument
    let bad_tiers: [Value; 7] = [
        json!("unknown_tier"),
        json!("relay_999"),
        json!(""),
        json!(123),
        json!(true),
        json!(["relay443"]),
        json!({ "tier": "relay443" }),
    ];
    for bad in bad_tiers {
        let resp = client
            .call(
                "heal.run",
                json!({
                    "target": tcp_addr.to_string(),
                    "candidates": [{
                        "name": "bad-tier-cand",
                        "tier": bad,
                        "addr": tcp_addr.to_string()
                    }],
                    "actor_kind": "human",
                    "actor_id": "owner"
                }),
            )
            .await;
        assert_eq!(
            resp.code,
            ResponseCode::InvalidArgument,
            "invalid tier {bad:?} must fail-closed with InvalidArgument, not silently downgrade"
        );
    }

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
