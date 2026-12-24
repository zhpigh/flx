use std::fs;
use std::time::Duration;

use flx_daemon::{DaemonClient, DaemonConfig, start_daemon};
use flx_i18n::ResponseCode;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

#[tokio::test]
async fn daemon_wave2_rpcs_mixed_inbound_and_2pc_rollback_selective_invalidation() {
    let tmp = std::env::temp_dir().join(format!("flx-wave2-daemon-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let sock_path = tmp.join("flx.sock");
    let token_path = tmp.join("flx.token");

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
    let mixed_addr = handle.mixed_listen_addr.expect("mixed inbound bound");
    let client = DaemonClient::new(&sock_path, handle.token.clone(), Some("en".into()));

    // 1. protocols.list returns full P0 protocol + transport + encrypted DNS inventory
    let protos = client.call("protocols.list", json!({})).await;
    assert_eq!(protos.code, ResponseCode::Ok);
    let plist = protos.facts["protocols"].as_array().unwrap();
    assert!(plist.iter().any(|v| v == "shadowsocks_2022"));
    assert!(plist.iter().any(|v| v == "hysteria2"));
    assert!(plist.iter().any(|v| v == "tuic"));
    assert!(plist.iter().any(|v| v == "wireguard"));
    let dns_list = protos.facts["dns_protocols"].as_array().unwrap();
    assert!(dns_list.iter().any(|v| v == "doq"));

    // 2. ewma.probe against a live local listener + ewma.status
    let echo = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let echo_addr = echo.local_addr().unwrap();
    let echo_task = tokio::spawn(async move {
        while let Ok((mut sock, _)) = echo.accept().await {
            tokio::spawn(async move {
                let mut buf = [0u8; 1024];
                while let Ok(n) = sock.read(&mut buf).await {
                    if n == 0 || sock.write_all(&buf[..n]).await.is_err() {
                        break;
                    }
                }
            });
        }
    });

    let probe = client
        .call(
            "ewma.probe",
            json!({
                "targets": [
                    { "name": "live-node", "host": "127.0.0.1", "port": echo_addr.port() }
                ]
            }),
        )
        .await;
    assert_eq!(probe.code, ResponseCode::Ok);
    assert_eq!(probe.facts["active_node"], "live-node");
    let ewma_st = client.call("ewma.status", json!({})).await;
    assert_eq!(ewma_st.code, ResponseCode::Ok);
    assert_eq!(ewma_st.facts["nodes"].as_array().unwrap().len(), 1);

    // 3. killswitch.status & killswitch.set
    let ks_set = client
        .call(
            "killswitch.set",
            json!({ "armed": true, "tunnel_healthy": false }),
        )
        .await;
    assert_eq!(ks_set.code, ResponseCode::Ok);
    assert_eq!(ks_set.facts["kill_switch"]["blocking_active"], true);
    let _ = client
        .call(
            "killswitch.set",
            json!({ "armed": true, "tunnel_healthy": true }),
        )
        .await;

    // 4. scene.evaluate switches mode on SSID match
    let scene_eval = client
        .call(
            "scene.evaluate",
            json!({ "ssid": "HomeDirect", "interface": "wifi", "apply": true }),
        )
        .await;
    assert_eq!(scene_eval.code, ResponseCode::Ok);
    assert_eq!(scene_eval.facts["transition"]["target_mode"], "direct");
    let st_after_scene = client.call("status", json!({})).await;
    assert_eq!(st_after_scene.facts["mode"], "direct");

    // 5. Open a real non-loopback stream via Mixed inbound (loopback is unconditionally pinned to direct),
    //    then AI proposes selecting `reject` (2PC) & Dead-Man's Switch auto-rolls back!
    let upstream_listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let upstream_addr = upstream_listener.local_addr().unwrap();
    let upstream_task = tokio::spawn(async move {
        while let Ok((mut s, _)) = upstream_listener.accept().await {
            tokio::spawn(async move {
                let mut hdr = Vec::new();
                let mut b = [0u8; 1];
                while !hdr.ends_with(b"\r\n\r\n") && hdr.len() < 4096 {
                    if s.read_exact(&mut b).await.is_err() {
                        return;
                    }
                    hdr.push(b[0]);
                }
                let _ = s
                    .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                    .await;
                if let Ok(mut target) = TcpStream::connect(echo_addr).await {
                    let _ = tokio::io::copy_bidirectional(&mut s, &mut target).await;
                }
            });
        }
    });
    let _ = client
        .call(
            "nodes.import",
            json!({
                "payload": format!("http://127.0.0.1:{}#local-edge", upstream_addr.port()),
                "actor_kind": "human",
                "actor_id": "owner"
            }),
        )
        .await;
    let _ = client
        .call(
            "node.select",
            json!({ "outbound": "local-edge", "actor_kind": "human", "actor_id": "owner" }),
        )
        .await;
    let _ = client
        .call(
            "mode.set",
            json!({ "mode": "rule", "actor_kind": "human", "actor_id": "owner" }),
        )
        .await;
    let mut mixed_stream = TcpStream::connect(mixed_addr).await.unwrap();
    let req = "CONNECT stream.example.test:443 HTTP/1.1\r\nHost: stream.example.test:443\r\n\r\n";
    mixed_stream.write_all(req.as_bytes()).await.unwrap();
    let mut hdr = Vec::new();
    let mut b = [0u8; 1];
    while !hdr.ends_with(b"\r\n\r\n") {
        mixed_stream.read_exact(&mut b).await.unwrap();
        hdr.push(b[0]);
    }
    mixed_stream.write_all(b"hello").await.unwrap();
    let mut got = [0u8; 5];
    mixed_stream.read_exact(&mut got).await.unwrap();
    assert_eq!(&got, b"hello");

    let inbound_st = client.call("inbound.status", json!({})).await;
    assert_eq!(inbound_st.code, ResponseCode::Ok);
    assert_eq!(inbound_st.facts["active"], true);
    assert_eq!(inbound_st.facts["active_connections"], 1);

    // AI proposes selecting `reject` node -> stream routing changes `local-edge` -> `reject` -> invalidated!
    let pending = client
        .call(
            "node.select",
            json!({ "outbound": "reject", "actor_kind": "ai", "actor_id": "agent-1", "reason": "test 2pc" }),
        )
        .await;
    assert_eq!(pending.code, ResponseCode::ApprovalRequired);

    // Active stream MUST be disconnected by selective invalidation
    let mut eof_buf = [0u8; 8];
    let res = tokio::time::timeout(Duration::from_secs(2), mixed_stream.read(&mut eof_buf))
        .await
        .unwrap();
    assert!(matches!(res, Ok(0) | Err(_)));

    // Wait for Dead-Man's Switch auto-rollback to restore `local-edge` automatically
    tokio::time::sleep(Duration::from_millis(300)).await;
    let st_rolled = client.call("status", json!({})).await;
    assert_eq!(st_rolled.facts["selected_outbound"], "local-edge");

    upstream_task.abort();
    echo_task.abort();
    handle.shutdown().await;
    let _ = fs::remove_dir_all(&tmp);
}

#[tokio::test]
async fn regression_p1_1_and_p1_5_loopback_guard_scene_2pc_and_audited_killswitch() {
    let tmp = std::env::temp_dir().join(format!("flx-wave2-sec-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let sock_path = tmp.join("flx.sock");
    let token_path = tmp.join("flx.token");
    let profile_path = tmp.join("profile.json");

    // P1-1: Daemon MUST refuse non-loopback mixed_listen_addr (`0.0.0.0:0`)
    let bad_daemon = start_daemon(DaemonConfig {
        socket_path: sock_path.clone(),
        token_file: token_path.clone(),
        profile_path: Some(profile_path.clone()),
        confirm_window: Duration::from_millis(200),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: Some("0.0.0.0:0".parse().unwrap()),
    })
    .await;
    assert!(bad_daemon.is_err());

    // Start valid loopback daemon
    let handle = start_daemon(DaemonConfig {
        socket_path: sock_path.clone(),
        token_file: token_path.clone(),
        profile_path: Some(profile_path.clone()),
        confirm_window: Duration::from_millis(200),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: Some("127.0.0.1:0".parse().unwrap()),
    })
    .await
    .unwrap();
    let client = DaemonClient::new(&sock_path, handle.token.clone(), Some("en".into()));

    // P1-5a: AI actor calling scene.evaluate(apply: true) MUST enter 2PC APPROVAL_REQUIRED (no bypass!)
    let ai_scene = client
        .call(
            "scene.evaluate",
            json!({
                "actor_kind": "ai",
                "actor_id": "agent-scene",
                "ssid": "CafeFreeWiFi",
                "interface": "wifi",
                "apply": true,
                "reason": "ai wifi switch"
            }),
        )
        .await;
    assert!(ai_scene.ok);
    assert_eq!(ai_scene.code, ResponseCode::ApprovalRequired);
    assert_eq!(ai_scene.facts["committed"], false);
    assert!(ai_scene.facts["pending_tx"]["tx_id"].as_str().is_some());

    // Unconfirmed AI 2PC mode MUST NOT leak to persisted profile.json, and MUST auto-rollback
    tokio::time::sleep(Duration::from_millis(300)).await;
    let st_after_rb = client.call("status", json!({})).await;
    assert_eq!(st_after_rb.facts["mode"], "rule");

    // P1-5b: AI actor attempting to disarm Kill Switch MUST be rejected and audited
    let ai_disarm = client
        .call(
            "killswitch.set",
            json!({
                "actor_kind": "ai",
                "actor_id": "agent-ks",
                "armed": false,
                "reason": "attempt disable killswitch"
            }),
        )
        .await;
    assert!(!ai_disarm.ok);
    assert_eq!(ai_disarm.code, ResponseCode::PinnedByAntiSelfLockout);

    // Human actor disarming Kill Switch goes through ControlPlane, persists across mode.set/reconcile, and is audited
    let human_disarm = client
        .call(
            "killswitch.set",
            json!({
                "actor_kind": "human",
                "actor_id": "owner",
                "armed": false,
                "reason": "maintenance window"
            }),
        )
        .await;
    assert!(human_disarm.ok);
    assert_eq!(human_disarm.facts["kill_switch"]["armed"], false);

    // Trigger mode.set -> reconcile_mixed_routing MUST NOT silently overwrite armed back to true!
    let mode_sw = client
        .call(
            "mode.set",
            json!({ "actor_kind": "human", "actor_id": "owner", "mode": "direct" }),
        )
        .await;
    assert!(mode_sw.ok);
    let ks_after_reconcile = client.call("killswitch.status", json!({})).await;
    assert_eq!(ks_after_reconcile.facts["kill_switch"]["armed"], false);

    // Audit log contains both the rejected AI attempt and the committed human killswitch_set
    let audit = client.call("audit.list", json!({})).await;
    let entries = audit.facts["entries"].as_array().unwrap();
    assert!(
        entries
            .iter()
            .any(|e| e["stage"] == "killswitch_ai_disarm_reject")
    );
    assert!(entries.iter().any(|e| e["stage"] == "killswitch_set"));

    handle.shutdown().await;
    let _ = fs::remove_dir_all(&tmp);
}
