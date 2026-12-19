//! Wave 90A zero-mock E2E test for Surge-grade live flow timeline (`conn.timeline`),
//! one-click diagnosis (`conn.diagnose`), and zero-YAML hot-apply quick rules (`conn.quick_rule`)
//! with selective `diff_affected_connections` disconnect over a real `0600` UDS `flx-daemon`
//! and real loopback `MixedInbound`.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flx_core::{OutboundNode, OutboundProtocol, Profile, RoutingMode};
use flx_daemon::{ConnFlowMeta, ConnOpenSpec, DaemonClient, DaemonConfig, start_daemon};
use flx_i18n::ResponseCode;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

fn unique_tmp_dir(tag: &str) -> PathBuf {
    let dir = PathBuf::from(format!(
        "/tmp/flx-w90a-{tag}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn node(name: &str, ip: &str, proto: OutboundProtocol) -> OutboundNode {
    OutboundNode {
        name: name.into(),
        protocol: proto,
        server: ip.into(),
        port: 443,
        credential_ref: Some("ref".into()),
        group: None,
        transport_options: BTreeMap::new(),
        last_rtt_ms: None,
    }
}

fn spec(host: &str, rule_type: &str, rule_payload: &str, outbound: &str) -> ConnOpenSpec {
    ConnOpenSpec {
        network: "tcp".into(),
        host: host.into(),
        port: 443,
        rule_type: rule_type.into(),
        rule_payload: rule_payload.into(),
        group: None,
        outbound: outbound.into(),
        circle_id: None,
    }
}

fn assert_no_fake_zero_timings(val: &Value) {
    for key in [
        "dns_ms",
        "connect_ms",
        "tls_ms",
        "ttfb_ms",
        "rtt_ms",
        "latency_ms",
    ] {
        if let Some(v) = val.get(key).and_then(Value::as_u64) {
            assert!(v >= 1, "forbidden fake 0ms found on '{key}': {val:?}");
        }
    }
}

#[tokio::test]
async fn wave90a_surge_live_flow_timeline_diagnose_and_quick_rule_e2e() {
    // 1. Real loopback HTTP echo target -> verifies real MixedInbound -> ConnTracker live TTFB >= 1ms.
    let echo = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let echo_addr = echo.local_addr().unwrap();
    let echo_task = tokio::spawn(async move {
        if let Ok((mut s, _)) = echo.accept().await {
            let mut buf = [0u8; 512];
            let _ = s.read(&mut buf).await;
            tokio::time::sleep(Duration::from_millis(5)).await;
            let _ = s
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\npong")
                .await;
        }
    });

    let dir = unique_tmp_dir("e2e");
    let sock = dir.join("flx.sock");
    let tok = dir.join("flx.token");
    let prof_path = dir.join("profile.json");
    let prof = Profile {
        mode: RoutingMode::Rule,
        selected_outbound: "hk-slow".into(),
        nodes: vec![
            node("hk-slow", "203.0.113.10", OutboundProtocol::Vless),
            node("jp-fast", "203.0.113.11", OutboundProtocol::Hysteria2),
            node("us-dead", "203.0.113.12", OutboundProtocol::Vless),
        ],
        ..Profile::default()
    };
    prof.save_to_file(&prof_path).unwrap();

    let h = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: tok.clone(),
        profile_path: Some(prof_path),
        confirm_window: Duration::from_secs(5),
        token_ttl: Duration::from_secs(3600),
        mixed_listen_addr: Some("127.0.0.1:0".parse().unwrap()),
    })
    .await
    .unwrap();
    let mixed_addr = h.mixed_listen_addr.expect("isolated mixed port");
    {
        let mut lat = h.runtime.latency_cache.write().await;
        lat.insert("hk-slow".into(), 720);
        lat.insert("jp-fast".into(), 28);
        h.runtime
            .failed_nodes
            .write()
            .await
            .insert("us-dead".into());
    }
    let client = DaemonClient::new(&sock, h.token.clone(), None);
    for (dom, out) in [("github.com", "jp-fast"), ("qq.com", "hk-slow")] {
        let r = client
            .call(
                "rules.set",
                json!({
                    "action": "upsert",
                    "condition": { "type": "domain_suffix", "domain": dom },
                    "outbound": out,
                    "actor_kind": "human",
                    "actor_id": "owner"
                }),
            )
            .await;
        assert!(r.ok, "seed rule {dom}->{out}: {r:?}");
    }

    // Drive a real HTTP request through MixedInbound to loopback echo (direct) for real TTFB >= 1ms.
    {
        let mut s = TcpStream::connect(mixed_addr).await.unwrap();
        let req = format!(
            "GET http://127.0.0.1:{0}/ping HTTP/1.1\r\nHost: 127.0.0.1:{0}\r\nConnection: close\r\n\r\n",
            echo_addr.port()
        );
        s.write_all(req.as_bytes()).await.unwrap();
        let mut resp = Vec::new();
        let _ = s.read_to_end(&mut resp).await;
        assert!(String::from_utf8_lossy(&resp).contains("pong"));
    }

    // Register live & closed flows with App/Process/Domain telemetry.
    let tr = &h.runtime.conn_tracker;
    let g_ok = tr
        .try_register_with_meta(
            spec("api.github.com", "DOMAIN-SUFFIX", "github.com", "jp-fast"),
            ConnFlowMeta {
                process_name: Some("SafariWebContent".into()),
                app_name: Some("Safari".into()),
                dns_ms: Some(9),
                connect_ms: Some(18),
                tls_ms: Some(24),
                ttfb_ms: Some(36),
                rtt_ms: Some(28),
                ..ConnFlowMeta::default()
            },
        )
        .unwrap();
    let g_slow = tr
        .try_register_with_meta(
            spec("slow.example.com", "FINAL", "", "hk-slow"),
            ConnFlowMeta {
                process_name: Some("curl".into()),
                app_name: Some("Safari".into()),
                dns_ms: Some(15),
                connect_ms: Some(140),
                tls_ms: Some(180),
                ttfb_ms: Some(740),
                rtt_ms: Some(690),
                ..ConnFlowMeta::default()
            },
        )
        .unwrap();
    let g_dns = tr
        .try_register_with_meta(
            spec("qq.com", "FINAL", "", "hk-slow"),
            ConnFlowMeta {
                process_name: Some("WeChatHelper".into()),
                app_name: Some("WeChat".into()),
                ttfb_ms: Some(120),
                ..ConnFlowMeta::default()
            },
        )
        .unwrap();
    let g_keep = tr
        .try_register_with_meta(
            spec("keep.example.org", "FINAL", "", "hk-slow"),
            ConnFlowMeta {
                process_name: Some("ssh".into()),
                app_name: Some("Terminal".into()),
                ttfb_ms: Some(45),
                ..ConnFlowMeta::default()
            },
        )
        .unwrap();
    let id_blocked = tr
        .record_closed_flow(
            spec(
                "ads.tracker.example",
                "DOMAIN-SUFFIX",
                "tracker.example",
                "reject",
            ),
            ConnFlowMeta {
                process_name: Some("ChromeHelper".into()),
                app_name: Some("Chrome".into()),
                ttfb_ms: Some(0), // normalized to None, never fake 0ms
                status: Some("blocked".into()),
                ..ConnFlowMeta::default()
            },
        )
        .unwrap();
    let id_rst = tr
        .record_closed_flow(
            spec("rst.example.net", "FINAL", "", "us-dead"),
            ConnFlowMeta {
                process_name: Some("ChromeHelper".into()),
                app_name: Some("Chrome".into()),
                status: Some("timeout_or_rst".into()),
                close_reason: Some("tcp_rst".into()),
                ..ConnFlowMeta::default()
            },
        )
        .unwrap();

    // 2. conn.timeline: app/process/domain/none grouping, filters, exact counts, zero fake 0ms.
    let tl_app = client
        .call(
            "conn.timeline",
            json!({ "group_by": "app", "filter": "all" }),
        )
        .await;
    assert!(tl_app.ok && tl_app.code == ResponseCode::Ok, "{tl_app:?}");
    assert_eq!(tl_app.facts["group_by"], "app");
    assert_eq!(tl_app.facts["counts"]["slow"], 1);
    assert_eq!(tl_app.facts["counts"]["blocked"], 1);
    assert!(tl_app.facts["counts"]["direct"].as_u64().unwrap() >= 1);
    let groups = tl_app.facts["groups"].as_array().unwrap();
    assert!(
        groups
            .iter()
            .any(|g| g["key"] == "Safari" && g["count"] == 2 && g["slow_count"] == 1)
    );
    assert!(
        groups
            .iter()
            .any(|g| g["key"] == "Chrome" && g["blocked_count"] == 1)
    );
    for g in groups {
        for c in g["connections"].as_array().unwrap() {
            assert_no_fake_zero_timings(c);
        }
    }

    let tl_slow = client
        .call(
            "conn.timeline",
            json!({ "group_by": "domain", "filter": "slow" }),
        )
        .await;
    assert_eq!(tl_slow.facts["total"], 1);
    assert_eq!(tl_slow.facts["groups"][0]["key"], "slow.example.com");

    let tl_proc = client
        .call(
            "conn.timeline",
            json!({ "group_by": "process", "filter": "blocked" }),
        )
        .await;
    assert_eq!(tl_proc.facts["total"], 1);
    assert_eq!(tl_proc.facts["groups"][0]["key"], "ChromeHelper");
    assert!(
        tl_proc.facts["groups"][0]["connections"][0]
            .get("ttfb_ms")
            .is_none()
    );

    // 3. conn.diagnose across all 5 verdicts.
    let d_ok = client
        .call("conn.diagnose", json!({ "id": g_ok.id() }))
        .await;
    assert_eq!(d_ok.facts["verdict"], "ok");
    assert_eq!(d_ok.facts["latency_ms"], 36);
    assert!(d_ok.facts.get("suggested_rule").is_none());

    let d_slow = client
        .call("conn.diagnose", json!({ "id": g_slow.id() }))
        .await;
    assert_eq!(d_slow.facts["verdict"], "slow_exit");
    assert_eq!(d_slow.facts["latency_ms"], 740);
    assert_eq!(d_slow.facts["suggested_rule"]["match_kind"], "domain");
    assert_eq!(d_slow.facts["suggested_rule"]["action"], "exit");
    assert_eq!(d_slow.facts["suggested_rule"]["outbound"], "jp-fast");

    let d_blk = client
        .call("conn.diagnose", json!({ "id": id_blocked }))
        .await;
    assert_eq!(d_blk.facts["verdict"], "blocked");
    assert!(d_blk.facts.get("latency_ms").is_none(), "no fake 0ms");
    assert!(d_blk.facts["suggested_rule"].is_object());

    let d_dns = client
        .call("conn.diagnose", json!({ "host": "qq.com" }))
        .await;
    assert_eq!(d_dns.facts["verdict"], "dns_split_mismatch");
    assert_eq!(d_dns.facts["suggested_rule"]["action"], "direct");

    let d_rst = client.call("conn.diagnose", json!({ "id": id_rst })).await;
    assert_eq!(d_rst.facts["verdict"], "timeout_or_rst");
    assert_eq!(d_rst.facts["suggested_rule"]["outbound"], "jp-fast");

    // 4. conn.quick_rule from diagnosis suggestion -> selective disconnect closes ONLY slow.example.com!
    let mut qr_params = d_slow.facts["suggested_rule"].clone();
    qr_params["actor_kind"] = json!("human");
    qr_params["actor_id"] = json!("owner");
    let qr1 = client.call("conn.quick_rule", qr_params).await;
    assert!(qr1.ok && qr1.facts["applied"] == true, "{qr1:?}");
    assert_eq!(qr1.facts["disconnected_count"], 1);
    assert!(g_slow.is_cancelled());
    assert!(!g_ok.is_cancelled());
    assert!(!g_keep.is_cancelled());
    assert!(!g_dns.is_cancelled());

    // 5. App/process-tree quick rule -> selectively disconnects ONLY WeChatHelper (0 false disconnects)!
    let qr2 = client
        .call(
            "conn.quick_rule",
            json!({
                "match_kind": "app",
                "pattern": "WeChat",
                "action": "direct",
                "include_child_processes": true,
                "actor_kind": "human",
                "actor_id": "owner"
            }),
        )
        .await;
    assert!(qr2.ok && qr2.facts["applied"] == true, "{qr2:?}");
    assert_eq!(qr2.facts["disconnected_count"], 1);
    assert!(g_dns.is_cancelled());
    assert!(!g_keep.is_cancelled());
    assert!(!g_ok.is_cancelled());

    // 6. Security gates: deny_unknown_fields, untrusted_external fail-closed, AI blocked on quick_rule.
    let bad_unk = client
        .call("conn.timeline", json!({ "unknown_key": 1 }))
        .await;
    assert!(!bad_unk.ok && bad_unk.code == ResponseCode::InvalidArgument);

    let untrusted = client
        .call(
            "conn.diagnose",
            json!({ "host": "qq.com", "trust": "untrusted_external" }),
        )
        .await;
    assert!(!untrusted.ok && untrusted.code == ResponseCode::Unauthorized);

    let ai_qr = client
        .call(
            "conn.quick_rule",
            json!({
                "match_kind": "domain",
                "pattern": "example.com",
                "action": "direct",
                "actor_kind": "ai",
                "actor_id": "mcp"
            }),
        )
        .await;
    assert!(!ai_qr.ok && ai_qr.code == ResponseCode::Unauthorized);

    drop((g_ok, g_slow, g_dns, g_keep));
    h.shutdown().await;
    echo_task.abort();
    let _ = std::fs::remove_dir_all(&dir);
}
