//! Wave 85A isolated-port zero-mock real dataplane E2E (`127.0.0.1:0` only, ZERO touch to host
//! `networksetup` or Clash Verge):
//! - Real `flx-daemon` mixed proxy (`HTTP GET` + `HTTP CONNECT`) + real loopback HTTP CONNECT
//!   upstream hop + real loopback HTTP target.
//! - `rule` mode: `direct` rule reaches target directly, `proxy` rule forwards via upstream hop,
//!   `block` rule (`outbound: "block"`) explicitly rejected with zero target/upstream hits.
//! - `global` mode: routes all non-loopback traffic through upstream hop (overriding direct rule).
//! - `direct` mode: routes directly to target with zero upstream hits.
//! - Live `conn.list`, `l1.observability` (`upload_bytes > 0` / `download_bytes > 0`), and real
//!   `nodes.test_latency` (`rtt_ms >= 1`, no fake `0 ms`).

use std::fs;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flx_daemon::{DaemonClient, DaemonConfig, start_daemon};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt, copy_bidirectional};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

fn unique_tmp_dir(tag: &str) -> PathBuf {
    let dir = PathBuf::from(format!(
        "/tmp/flx-w85a-{tag}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

async fn read_http_head(stream: &mut TcpStream) -> Option<String> {
    let mut buf = Vec::with_capacity(512);
    let mut b = [0u8; 1];
    while buf.len() < 8192 {
        match stream.read(&mut b).await {
            Ok(0) | Err(_) => return None,
            Ok(_) => {
                buf.push(b[0]);
                if buf.ends_with(b"\r\n\r\n") {
                    return Some(String::from_utf8_lossy(&buf).into_owned());
                }
            }
        }
    }
    None
}

/// Real loopback HTTP/1.1 target server bound strictly to `127.0.0.1:0`.
async fn spawn_real_http_target() -> (SocketAddr, Arc<AtomicUsize>, JoinHandle<()>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_c = Arc::clone(&hits);
    let task = tokio::spawn(async move {
        while let Ok((mut s, _)) = listener.accept().await {
            let h = Arc::clone(&hits_c);
            tokio::spawn(async move {
                let Some(head) = read_http_head(&mut s).await else {
                    return;
                };
                let path = head
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("/");
                h.fetch_add(1, Ordering::Relaxed);
                let body = format!("TARGET_OK:{path}");
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = s.write_all(resp.as_bytes()).await;
                let _ = s.shutdown().await;
            });
        }
    });
    (addr, hits, task)
}

/// Real loopback HTTP CONNECT upstream hop bound strictly to `127.0.0.1:0`.
async fn spawn_real_upstream_connect_hop(
    target_addr: SocketAddr,
) -> (SocketAddr, Arc<AtomicUsize>, JoinHandle<()>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_c = Arc::clone(&hits);
    let task = tokio::spawn(async move {
        while let Ok((mut client, _)) = listener.accept().await {
            let h = Arc::clone(&hits_c);
            tokio::spawn(async move {
                let Some(head) = read_http_head(&mut client).await else {
                    return;
                };
                let mut parts = head.lines().next().unwrap_or("").split_whitespace();
                let (Some(method), Some(authority)) = (parts.next(), parts.next()) else {
                    return;
                };
                if !method.eq_ignore_ascii_case("CONNECT") {
                    let _ = client
                        .write_all(b"HTTP/1.1 405 Method Not Allowed\r\n\r\n")
                        .await;
                    return;
                }
                let req_port = authority
                    .rsplit_once(':')
                    .and_then(|(_, p)| p.parse::<u16>().ok());
                if req_port != Some(target_addr.port()) {
                    let _ = client.write_all(b"HTTP/1.1 502 Bad Gateway\r\n\r\n").await;
                    return;
                }
                let Ok(mut upstream) = TcpStream::connect(target_addr).await else {
                    let _ = client.write_all(b"HTTP/1.1 502 Bad Gateway\r\n\r\n").await;
                    return;
                };
                h.fetch_add(1, Ordering::Relaxed);
                if client
                    .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                    .await
                    .is_err()
                {
                    return;
                }
                let _ = copy_bidirectional(&mut client, &mut upstream).await;
            });
        }
    });
    (addr, hits, task)
}

async fn http_get_via_mixed(mixed: SocketAddr, host: &str, port: u16, path: &str) -> String {
    let mut stream = TcpStream::connect(mixed).await.unwrap();
    let req = format!(
        "GET http://{host}:{port}{path} HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(req.as_bytes()).await.unwrap();
    let mut resp = Vec::new();
    stream.read_to_end(&mut resp).await.unwrap();
    String::from_utf8_lossy(&resp).into_owned()
}

async fn http_connect_via_mixed(
    mixed: SocketAddr,
    host: &str,
    port: u16,
    path: &str,
) -> (String, String) {
    let mut stream = TcpStream::connect(mixed).await.unwrap();
    let connect_req = format!("CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n\r\n");
    stream.write_all(connect_req.as_bytes()).await.unwrap();
    let connect_resp = read_http_head(&mut stream).await.unwrap_or_default();
    if !connect_resp.starts_with("HTTP/1.1 200") {
        return (connect_resp, String::new());
    }
    let inner = format!("GET {path} HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\n\r\n");
    stream.write_all(inner.as_bytes()).await.unwrap();
    let mut body = Vec::new();
    stream.read_to_end(&mut body).await.unwrap();
    (connect_resp, String::from_utf8_lossy(&body).into_owned())
}

async fn set_mode(client: &DaemonClient, mode: &str) {
    let r = client
        .call(
            "mode.set",
            json!({ "actor_kind": "human", "actor_id": "owner", "mode": mode }),
        )
        .await;
    assert!(r.ok, "mode.set {mode} failed: {r:?}");
}

fn hits(c: &AtomicUsize) -> usize {
    c.load(Ordering::Relaxed)
}

#[tokio::test]
async fn wave85a_isolated_real_dataplane_mixed_proxy_tristate_routing_and_observability() {
    let dir = unique_tmp_dir("dataplane");
    let sock = dir.join("flx.sock");
    let tok_file = dir.join("flx.token");

    let (target_addr, target_hits, target_task) = spawn_real_http_target().await;
    let (hop_addr, hop_hits, hop_task) = spawn_real_upstream_connect_hop(target_addr).await;
    let tp = target_addr.port();

    let handle = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: tok_file.clone(),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_secs(10),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: Some(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0)),
    })
    .await
    .unwrap();
    let mixed_addr = handle.mixed_listen_addr.expect("mixed listener active");
    assert!(mixed_addr.ip().is_loopback());

    // Map `direct.wave85.test` -> `0.0.0.0` (non-loopback in pins so rule/global/direct modes
    // genuinely evaluate it, while local POSIX loopback reaches our `127.0.0.1:<port>` target).
    handle
        .runtime
        .dns
        .set_custom_record("direct.wave85.test", IpAddr::V4(Ipv4Addr::UNSPECIFIED))
        .unwrap();
    handle.runtime.set_allow_loopback_sub_fetch_for_test(true);

    let token = fs::read_to_string(&tok_file).unwrap().trim().to_string();
    let client = DaemonClient::new(&sock, token, Some("en".into()));

    // 1. Import real loopback HTTP CONNECT upstream hop & select it as primary outbound.
    let imp = client
        .call(
            "nodes.import",
            json!({
                "actor_kind": "human",
                "actor_id": "owner",
                "payload": format!("http://127.0.0.1:{}#upstream-hop", hop_addr.port()),
            }),
        )
        .await;
    assert!(imp.ok, "nodes.import failed: {:?}", imp);

    let sel = client
        .call(
            "node.select",
            json!({ "actor_kind": "human", "actor_id": "owner", "outbound": "upstream-hop" }),
        )
        .await;
    assert!(sel.ok, "node.select failed: {:?}", sel);

    // 2. Install real user rules: direct, proxy, and `block` (canonicalizes to RejectOutbound).
    for (id, domain, outbound) in [
        ("r-direct", "direct.wave85.test", "direct"),
        ("r-proxy", "proxy.wave85.test", "upstream-hop"),
        ("r-block", "blocked.wave85.test", "block"),
    ] {
        let r = client
            .call(
                "rules.set",
                json!({
                    "actor_kind": "human",
                    "actor_id": "owner",
                    "action": "upsert",
                    "id": id,
                    "condition": { "type": "domain_suffix", "value": domain },
                    "outbound": outbound,
                    "enabled": true,
                }),
            )
            .await;
        assert!(r.ok, "rules.set {id} ({outbound}) failed: {:?}", r);
    }

    set_mode(&client, "rule").await;

    // 3. `rule` mode: direct rule -> hits target directly, 0 upstream hits.
    let resp = http_get_via_mixed(mixed_addr, "direct.wave85.test", tp, "/rule-direct").await;
    assert!(resp.contains("TARGET_OK:/rule-direct"), "resp={resp}");
    assert_eq!((hits(&target_hits), hits(&hop_hits)), (1, 0));

    // 4. `rule` mode: proxy rule -> HTTP GET & HTTP CONNECT both route via upstream hop.
    let resp = http_get_via_mixed(mixed_addr, "proxy.wave85.test", tp, "/rule-proxy-get").await;
    assert!(resp.contains("TARGET_OK:/rule-proxy-get"), "resp={resp}");
    assert_eq!((hits(&target_hits), hits(&hop_hits)), (2, 1));

    let (ch, cb) =
        http_connect_via_mixed(mixed_addr, "proxy.wave85.test", tp, "/rule-proxy-connect").await;
    assert!(ch.starts_with("HTTP/1.1 200") && cb.contains("TARGET_OK:/rule-proxy-connect"));
    assert_eq!((hits(&target_hits), hits(&hop_hits)), (3, 2));

    // 5. `rule` mode: `block` rule -> explicitly rejected on BOTH HTTP GET & CONNECT (0 hits).
    let bg = http_get_via_mixed(mixed_addr, "blocked.wave85.test", tp, "/nope").await;
    let (bc, _) = http_connect_via_mixed(mixed_addr, "blocked.wave85.test", tp, "/nope").await;
    assert!(bg.starts_with("HTTP/1.1 502") && bc.starts_with("HTTP/1.1 502"));
    assert_eq!((hits(&target_hits), hits(&hop_hits)), (3, 2));

    // 6. `global` mode: `direct.wave85.test` now routes through upstream hop (overrides direct rule).
    set_mode(&client, "global").await;
    let gg = http_get_via_mixed(mixed_addr, "direct.wave85.test", tp, "/global-get").await;
    let (gch, gcb) =
        http_connect_via_mixed(mixed_addr, "direct.wave85.test", tp, "/global-connect").await;
    assert!(gg.contains("TARGET_OK:/global-get"));
    assert!(gch.starts_with("HTTP/1.1 200") && gcb.contains("TARGET_OK:/global-connect"));
    assert_eq!((hits(&target_hits), hits(&hop_hits)), (5, 4));

    // 7. `direct` mode: `direct.wave85.test` bypasses upstream hop directly to target.
    set_mode(&client, "direct").await;
    let dg = http_get_via_mixed(mixed_addr, "direct.wave85.test", tp, "/direct-get").await;
    let (dch, dcb) =
        http_connect_via_mixed(mixed_addr, "direct.wave85.test", tp, "/direct-connect").await;
    assert!(dg.contains("TARGET_OK:/direct-get"));
    assert!(dch.starts_with("HTTP/1.1 200") && dcb.contains("TARGET_OK:/direct-connect"));
    assert_eq!((hits(&target_hits), hits(&hop_hits)), (7, 4));

    // 8. Verify live `conn.list` and `l1.observability` record real traffic (`up > 0`, `down > 0`).
    tokio::time::sleep(Duration::from_millis(25)).await;
    let cl = client
        .call("conn.list", json!({ "state": "all", "limit": 50 }))
        .await;
    assert!(cl.ok, "conn.list failed: {cl:?}");
    let conns = cl.facts["connections"].as_array().unwrap();
    assert!(conns.len() >= 7);
    assert!(conns.iter().all(|c| {
        c["upload_bytes"].as_u64().unwrap_or(0) > 0 && c["download_bytes"].as_u64().unwrap_or(0) > 0
    }));
    assert!(conns.iter().any(|c| c["outbound"] == "direct"));
    assert!(conns.iter().any(|c| c["outbound"] == "upstream-hop"));
    assert!(conns.iter().all(|c| c["network"] == "tcp"));
    assert!(conns.iter().any(|c| c["host"] == "proxy.wave85.test"));
    assert!(
        conns
            .iter()
            .any(|c| c["host"] == "0.0.0.0" || c["host"] == "direct.wave85.test")
    );

    let l1 = client.call("l1.observability", json!({})).await;
    assert!(l1.ok, "l1.observability failed: {l1:?}");
    let l1c = &l1.facts["connections"];
    assert!(l1c["total_opened"].as_u64().unwrap_or(0) >= 7);
    assert!(l1c["total_upload_bytes"].as_u64().unwrap_or(0) > 0);
    assert!(l1c["total_download_bytes"].as_u64().unwrap_or(0) > 0);

    // 9. Verify real TCP latency probing produces genuine RTT >= 1 ms (never fake 0 ms).
    let lat = client
        .call(
            "nodes.test_latency",
            json!({ "names": ["upstream-hop"], "timeout_ms": 1500 }),
        )
        .await;
    assert!(lat.ok, "nodes.test_latency failed: {lat:?}");
    let probes = lat.facts["results"].as_array().unwrap();
    let hop_probe = probes.iter().find(|r| r["name"] == "upstream-hop").unwrap();
    assert_eq!(hop_probe["reachable"], true);
    let rtt_ms = hop_probe["rtt_ms"].as_u64().unwrap_or(0);
    assert!(
        rtt_ms >= 1,
        "expected genuine rtt_ms >= 1 (no fake 0 ms), got {rtt_ms}"
    );

    handle.shutdown().await;
    hop_task.abort();
    target_task.abort();
    let _ = fs::remove_dir_all(&dir);
}
