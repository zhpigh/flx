//! Wave 2 Slice A E2E Test Part 1:
//! - Remote Rule-Sets CRUD (`ruleset.list/upsert/remove/refresh/set_geosite`, `rulesets.json`)
//! - Subscription fetch options (`fetch_via: auto|direct|proxy`, `user_agent`, `sync_error`, `sub.upsert`)
//! - Single-node `nodes.upsert` with `dialer_proxy` persistence & cycle detection

use std::fs;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use flx_daemon::{DaemonClient, DaemonConfig, start_daemon};
use flx_i18n::ResponseCode;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn unique_dir(tag: &str) -> PathBuf {
    let mut rnd = [0u8; 4];
    let _ = getrandom::fill(&mut rnd);
    let hex: String = rnd.iter().map(|b| format!("{b:02x}")).collect();
    let dir = std::env::temp_dir().join(format!("flx-v1-a1-{tag}-{hex}"));
    let _ = fs::create_dir_all(&dir);
    dir
}

async fn spawn_http_fixture(
    body: &'static str,
) -> (SocketAddr, Arc<Mutex<Vec<String>>>, Arc<Mutex<bool>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let seen_uas = Arc::new(Mutex::new(Vec::<String>::new()));
    let fail_mode = Arc::new(Mutex::new(false));
    let uas_clone = Arc::clone(&seen_uas);
    let fail_clone = Arc::clone(&fail_mode);

    tokio::spawn(async move {
        while let Ok((mut s, _)) = listener.accept().await {
            let uas = Arc::clone(&uas_clone);
            let fail = Arc::clone(&fail_clone);
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                if let Ok(n) = s.read(&mut buf).await {
                    let req = String::from_utf8_lossy(&buf[..n]);
                    for line in req.lines() {
                        if let Some((k, v)) = line.split_once(':')
                            && k.trim().eq_ignore_ascii_case("user-agent")
                        {
                            uas.lock().unwrap().push(v.trim().to_string());
                        }
                    }
                    let should_fail = *fail.lock().unwrap();
                    let resp = if should_fail {
                        "HTTP/1.1 500 Error\r\nContent-Length: 4\r\nConnection: close\r\n\r\nfail"
                            .to_string()
                    } else {
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        )
                    };
                    let _ = s.write_all(resp.as_bytes()).await;
                    let _ = s.shutdown().await;
                }
            });
        }
    });
    (addr, seen_uas, fail_mode)
}

#[tokio::test]
async fn wave2_slice_a_rulesets_sub_fetch_and_chain_upsert() {
    let dir = unique_dir("rs-sub");
    let cfg = DaemonConfig {
        socket_path: dir.join("flx.sock"),
        token_file: dir.join("flx.token"),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_secs(2),
        token_ttl: Duration::from_secs(3600),
        mixed_listen_addr: Some("127.0.0.1:0".parse().unwrap()),
    };
    let handle = start_daemon(cfg).await.expect("start daemon");
    handle.runtime.set_allow_loopback_sub_fetch_for_test(true);
    let client = DaemonClient::new(&handle.socket_path, handle.token.clone(), Some("en".into()));

    // 1. Remote Rule-Sets CRUD + real HTTP refresh + GeoSite config
    let rs_yaml = "payload:\n  - DOMAIN-SUFFIX,example.com\n  - DOMAIN,api.test\n  - IP-CIDR,198.51.100.0/24\n";
    let (rs_addr, _, _) = spawn_http_fixture(rs_yaml).await;
    let rs_url = format!("http://{rs_addr}/custom.yaml");

    let r_up = client
        .call(
            "ruleset.upsert",
            json!({ "name": "Work Rules", "url": rs_url, "behavior": "classical", "format": "yaml" }),
        )
        .await;
    assert_eq!(r_up.code, ResponseCode::Ok);
    let rs_id = r_up.facts["ruleset"]["id"].as_str().unwrap().to_string();

    let r_ref = client.call("ruleset.refresh", json!({ "id": rs_id })).await;
    assert_eq!(r_ref.code, ResponseCode::Ok);
    assert_eq!(r_ref.facts["refreshed"].as_u64(), Some(1));
    assert_eq!(r_ref.facts["failed"].as_u64(), Some(0));

    let r_geo = client
        .call(
            "ruleset.set_geosite",
            json!({ "url": "https://mirror.example.com/geosite.dat", "auto_update": "weekly" }),
        )
        .await;
    assert_eq!(r_geo.code, ResponseCode::Ok);
    assert_eq!(r_geo.facts["auto_update"].as_str(), Some("weekly"));

    let r_list = client.call("ruleset.list", json!({})).await;
    assert_eq!(r_list.code, ResponseCode::Ok);
    let sets = r_list.facts["remote_sets"].as_array().unwrap();
    assert_eq!(sets.len(), 1);
    assert_eq!(sets[0]["entry_count"].as_u64(), Some(3));
    assert!(sets[0]["updated_at"].as_u64().unwrap_or(0) > 0);
    assert!(sets[0]["sync_error"].is_null());
    assert!(dir.join("rulesets.json").exists());

    let r_del = client.call("ruleset.remove", json!({ "id": rs_id })).await;
    assert_eq!(r_del.code, ResponseCode::Ok);
    assert_eq!(r_del.facts["count"].as_u64(), Some(0));

    // 2. Subscription fetch options (`fetch_via`, `user_agent`, `sync_error`, `sub.upsert`)
    let sub_body =
        "vless://11111111-1111-1111-1111-111111111111@198.51.100.20:443?security=tls#HK-Sub-1\n";
    let (sub_addr, seen_uas, sub_fail) = spawn_http_fixture(sub_body).await;
    let sub_url = format!("http://{sub_addr}/sub");

    let sf = client
        .call(
            "sub.fetch",
            json!({
                "url": sub_url,
                "group": "airport-a",
                "fetch_via": "direct",
                "user_agent": "clash"
            }),
        )
        .await;
    assert_eq!(sf.code, ResponseCode::Ok);
    assert_eq!(
        sf.facts["subscription"]["fetch_via"].as_str(),
        Some("direct")
    );
    assert_eq!(
        sf.facts["subscription"]["user_agent"].as_str(),
        Some("clash")
    );
    assert_eq!(
        seen_uas.lock().unwrap().last().map(String::as_str),
        Some("clash-verge/v2")
    );

    let su = client
        .call(
            "sub.upsert",
            json!({
                "group": "airport-a",
                "fetch_via": "proxy",
                "user_agent": "shadowrocket"
            }),
        )
        .await;
    assert_eq!(su.code, ResponseCode::Ok);
    assert_eq!(
        su.facts["subscription"]["fetch_via"].as_str(),
        Some("proxy")
    );
    assert_eq!(
        su.facts["subscription"]["user_agent"].as_str(),
        Some("shadowrocket")
    );

    let sr = client
        .call("sub.refresh", json!({ "group": "airport-a" }))
        .await;
    assert_eq!(sr.code, ResponseCode::Ok);
    assert_eq!(
        seen_uas.lock().unwrap().last().map(String::as_str),
        Some("Shadowrocket/2200")
    );

    // Simulate HTTP 500 -> `sync_error` persisted WITHOUT wiping cached nodes.
    *sub_fail.lock().unwrap() = true;
    let sr_fail = client
        .call("sub.refresh", json!({ "group": "airport-a" }))
        .await;
    assert_ne!(sr_fail.code, ResponseCode::Ok);
    let sl = client.call("sub.list", json!({})).await;
    assert_eq!(sl.code, ResponseCode::Ok);
    let sub0 = &sl.facts["subscriptions"].as_array().unwrap()[0];
    assert!(sub0["sync_error"].as_str().is_some());
    assert_eq!(sub0["node_count"].as_u64(), Some(1));

    // 3. Single-node `nodes.upsert` with `dialer_proxy` persistence & cycle rejection
    let n1 = client
        .call(
            "nodes.upsert",
            json!({
                "name": "hop-entry",
                "protocol": "socks5",
                "server": "198.51.100.30",
                "port": 1080
            }),
        )
        .await;
    assert_eq!(n1.code, ResponseCode::Ok);

    let n2 = client
        .call(
            "nodes.upsert",
            json!({
                "name": "hop-exit",
                "protocol": "vless",
                "server": "198.51.100.31",
                "port": 443,
                "credential_ref": "22222222-2222-2222-2222-222222222222",
                "dialer_proxy": "hop-entry"
            }),
        )
        .await;
    assert_eq!(n2.code, ResponseCode::Ok);
    assert_eq!(n2.facts["dialer_proxy"].as_str(), Some("hop-entry"));

    let cyc = client
        .call(
            "nodes.upsert",
            json!({
                "name": "hop-entry",
                "protocol": "socks5",
                "server": "198.51.100.30",
                "port": 1080,
                "dialer_proxy": "hop-exit"
            }),
        )
        .await;
    assert_eq!(cyc.code, ResponseCode::InvalidArgument);

    handle.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}
