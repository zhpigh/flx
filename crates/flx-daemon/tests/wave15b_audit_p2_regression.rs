//! Wave 15B-Core Audit P2 Remediation Regression Suite (Zero-Mock, Negative Controls):
//! - P2-1: `sub.fetch` passes `--noproxy *` and clears proxy env vars so ambient `HTTP_PROXY`
//!   never intercepts or bypasses `--resolve`.
//! - P2-2: `is_info_placeholder_node` preserves real UK/GB nodes (`"GB | London 01"`) while still
//!   flagging real numeric traffic quota banners (`"26.59 GB | 200 GB"`).
//! - P2-3: `heal.run` rejects `> 16` custom candidates, enforces wall-clock `total_budget` on custom
//!   candidates, and caps single tarpit attempts strictly to `attempt_timeout`.

use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use flx_core::{
    OutboundNode, OutboundProtocol, filter_routable_proxy_nodes, is_info_placeholder_name,
    is_info_placeholder_node, resolve_policy_target,
};
use flx_daemon::{DaemonClient, DaemonConfig, DaemonHandle, start_daemon};
use flx_heal::{EscalationCandidate, HealRequest, SelfHealEngine};
use flx_i18n::ResponseCode;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

async fn spawn_test_daemon(tag: &str) -> (PathBuf, DaemonHandle, DaemonClient) {
    let dir = std::env::temp_dir().join(format!("flx-w15b-p2-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sock_path = dir.join("flx.sock");
    let handle = start_daemon(DaemonConfig {
        socket_path: sock_path.clone(),
        token_file: dir.join("flx.token"),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_secs(10),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();
    let client = DaemonClient::new(&sock_path, handle.token.clone(), Some("en".to_string()));
    (dir, handle, client)
}

async fn spawn_counting_http_server(
    body: String,
    status_line: &'static str,
) -> (SocketAddr, Arc<AtomicUsize>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_c = hits.clone();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = listener.accept().await {
            hits_c.fetch_add(1, Ordering::SeqCst);
            let b = body.clone();
            tokio::spawn(async move {
                let mut req = [0u8; 1024];
                let _ = s.read(&mut req).await;
                let resp = format!(
                    "HTTP/1.1 {status_line}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{b}",
                    b.len()
                );
                let _ = s.write_all(resp.as_bytes()).await;
            });
        }
    });
    (addr, hits)
}

#[tokio::test]
async fn p2_1_sub_fetch_ignores_ambient_http_proxy_env_via_noproxy() {
    let body = "proxies:\n  - { name: Direct-NoProxy-Node, type: ss, server: 198.51.100.50, port: 8388, cipher: aes-256-gcm, password: pw }\n".to_string();
    let (sub_addr, sub_hits) = spawn_counting_http_server(body, "200 OK").await;
    let (trap_addr, trap_hits) =
        spawn_counting_http_server(String::new(), "500 Trap Proxy Hit").await;

    let exe = std::env::current_exe().unwrap();
    let trap_url = format!("http://{trap_addr}");
    let out = tokio::process::Command::new(exe)
        .args(["--exact", "p2_1_sub_fetch_noproxy_child", "--ignored"])
        .env("HTTP_PROXY", &trap_url)
        .env("HTTPS_PROXY", &trap_url)
        .env("ALL_PROXY", &trap_url)
        .env("http_proxy", &trap_url)
        .env("https_proxy", &trap_url)
        .env("all_proxy", &trap_url)
        .env("FLX_P21_SUB_URL", format!("http://{sub_addr}/sub"))
        .output()
        .await
        .unwrap();

    assert!(
        out.status.success(),
        "child sub.fetch failed: stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(sub_hits.load(Ordering::SeqCst) >= 1);
    assert_eq!(trap_hits.load(Ordering::SeqCst), 0);
}

#[tokio::test]
#[ignore]
async fn p2_1_sub_fetch_noproxy_child() {
    let url = std::env::var("FLX_P21_SUB_URL").expect("FLX_P21_SUB_URL must be set");
    assert!(std::env::var("HTTP_PROXY").is_ok());
    let (dir, handle, client) = spawn_test_daemon("noproxy-child").await;
    handle.runtime.set_allow_loopback_sub_fetch_for_test(true);
    let resp = client
        .call(
            "sub.fetch",
            json!({ "url": url, "group": "noproxy-grp", "actor_kind": "human" }),
        )
        .await;
    assert!(
        resp.ok,
        "sub.fetch with ambient HTTP_PROXY failed: {resp:?}"
    );
    assert_eq!(resp.facts["imported_count"], 1);
    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn p2_2_placeholder_preserves_uk_gb_nodes_and_flags_real_quotas() {
    let make = |name: &str, rtt: u64| OutboundNode {
        name: name.to_string(),
        protocol: OutboundProtocol::Shadowsocks,
        server: "198.51.100.77".to_string(),
        port: 8388,
        credential_ref: None,
        transport_options: Default::default(),
        group: None,
        last_rtt_ms: Some(rtt),
    };

    for real_uk in [
        "GB | London 01",
        "🇬🇧 GB | 英国 伦敦 01",
        "UK-GB | 01",
        "GB/London 02",
    ] {
        assert!(!is_info_placeholder_name(real_uk), "node={real_uk}");
        assert!(!is_info_placeholder_node(&make(real_uk, 45)));
    }

    for banner in [
        "26.59 GB | 200 GB",
        "26.59 GB / 200 GB",
        "1.5TB|2TB",
        "500 MB | 10 GB",
        "Traffic Reset: 29 Days Left",
    ] {
        assert!(is_info_placeholder_name(banner), "banner={banner}");
        assert!(is_info_placeholder_node(&make(banner, 1)));
    }

    let nodes = vec![make("26.59 GB | 200 GB", 1), make("GB | London 01", 45)];
    let routable = filter_routable_proxy_nodes(&nodes);
    assert_eq!(routable.len(), 1);
    assert_eq!(routable[0].name, "GB | London 01");
    let empty_lat = HashMap::new();
    let empty_fail = HashSet::new();
    assert_eq!(
        resolve_policy_target("auto:UK", &nodes, &empty_lat, &empty_fail)
            .resolved_outbound
            .as_deref(),
        Some("GB | London 01")
    );
    assert_eq!(
        resolve_policy_target("auto:fastest", &nodes, &empty_lat, &empty_fail)
            .resolved_outbound
            .as_deref(),
        Some("GB | London 01")
    );
}

#[tokio::test]
async fn p2_3_heal_run_caps_custom_candidates_and_tarpit_wall_clock() {
    let tarpit = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let tarpit_addr = tarpit.local_addr().unwrap();
    tokio::spawn(async move {
        let mut held = Vec::new();
        while let Ok((stream, _)) = tarpit.accept().await {
            held.push(stream);
        }
    });

    let mut engine = SelfHealEngine::default();
    let mut single_req = HealRequest::simple(
        "tarpit",
        vec![EscalationCandidate::direct("tarpit-1", tarpit_addr)],
    );
    single_req.probe_timeout = Duration::from_millis(200);
    let t0 = Instant::now();
    let single_rep = engine.run_heal(&single_req, None).await;
    assert!(!single_rep.attempts[0].ok);
    assert!(
        t0.elapsed() < Duration::from_millis(550),
        "single tarpit attempt exceeded cap: {:?}",
        t0.elapsed()
    );

    let (dir, handle, client) = spawn_test_daemon("heal").await;
    let too_many: Vec<Value> = (0..17)
        .map(|i| json!({ "name": format!("c-{i}"), "addr": tarpit_addr.to_string(), "tier": "direct" }))
        .collect();
    let rej = client
        .call(
            "heal.run",
            json!({ "target": "tarpit", "candidates": too_many, "timeout_ms": 200, "actor_kind": "human" }),
        )
        .await;
    assert_eq!(rej.code, ResponseCode::InvalidArgument);

    let twelve: Vec<Value> = (0..12)
        .map(|i| json!({ "name": format!("tarpit-{i}"), "addr": tarpit_addr.to_string(), "tier": "direct" }))
        .collect();
    let t1 = Instant::now();
    let resp = client
        .call(
            "heal.run",
            json!({ "target": "tarpit", "candidates": twelve, "timeout_ms": 250, "actor_kind": "human" }),
        )
        .await;
    let elapsed = t1.elapsed();
    assert!(resp.ok, "heal.run failed: {resp:?}");
    let attempts = resp.facts["report"]["attempts"].as_array().unwrap();
    assert!(attempts.len() < 12, "got {} attempts", attempts.len());
    assert!(elapsed < Duration::from_secs(3), "took {elapsed:?}");

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
