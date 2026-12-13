use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn flxctl_bin() -> &'static str {
    env!("CARGO_BIN_EXE_flxctl")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mcp_stdio_wave5_heal_mesh_and_intent_tools_e2e() {
    let echo = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let echo_addr = echo.local_addr().unwrap();
    let echo_task = tokio::spawn(async move {
        if let Ok((mut s, _)) = echo.accept().await {
            let mut buf = [0u8; 8192];
            while let Ok(n) = s.read(&mut buf).await {
                if n == 0 {
                    break;
                }
                let _ = s.write_all(&buf[..n]).await;
            }
        }
    });

    let mut child = Command::new(flxctl_bin())
        .args([
            "--socket",
            "/tmp/flx-mcp-wave5-standalone.sock",
            "--locale",
            "en",
            "mcp",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let mut reader = BufReader::new(stdout);

    let mut call = |id: u64, name: &str, arguments: Value| -> Value {
        let req = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/call",
            "params": { "name": name, "arguments": arguments }
        });
        writeln!(stdin, "{}", serde_json::to_string(&req).unwrap()).unwrap();
        stdin.flush().unwrap();
        let mut resp = String::new();
        reader.read_line(&mut resp).unwrap();
        serde_json::from_str(&resp).unwrap()
    };

    // 1. flx_heal rejects UntrustedExternal taint (P1-1) and succeeds for trusted caller
    let tainted_heal = call(
        10,
        "flx_heal",
        json!({
            "target": echo_addr.to_string(),
            "timeout_ms": 500,
            "trust": "untrusted_external"
        }),
    );
    assert_eq!(
        tainted_heal["result"]["structuredContent"]["code"],
        "UNAUTHORIZED"
    );

    let heal = call(
        1,
        "flx_heal",
        json!({ "target": echo_addr.to_string(), "timeout_ms": 500 }),
    );
    assert_eq!(heal["result"]["structuredContent"]["code"], "OK");
    assert_eq!(
        heal["result"]["structuredContent"]["facts"]["report"]["state"],
        "healthy_verified"
    );

    // 2. flx_mesh_expose denies :17320 and denies UntrustedExternal, allows :17322 for trusted caller
    let deny_admin = call(2, "flx_mesh_expose", json!({ "port": 17320 }));
    assert_eq!(
        deny_admin["result"]["structuredContent"]["code"],
        "UNAUTHORIZED"
    );

    let deny_taint = call(
        3,
        "flx_mesh_expose",
        json!({ "port": 17322, "trust": "untrusted_external" }),
    );
    assert_eq!(
        deny_taint["result"]["structuredContent"]["code"],
        "UNAUTHORIZED"
    );

    let ok_exp = call(
        4,
        "flx_mesh_expose",
        json!({ "port": 17322, "label": "mgo-service", "client_plane": "mgo" }),
    );
    assert_eq!(ok_exp["result"]["structuredContent"]["code"], "OK");

    // 3. flx_mesh_status reflects exposed port :17322 across calls in embedded runtime!
    let status = call(5, "flx_mesh_status", json!({}));
    assert_eq!(status["result"]["structuredContent"]["code"], "OK");
    assert_eq!(
        status["result"]["structuredContent"]["facts"]["mesh"]["exposed_ports"][0]["port"],
        17322
    );

    // 4. flx_mesh_peers returns clean peer array
    let peers = call(6, "flx_mesh_peers", json!({}));
    assert_eq!(peers["result"]["structuredContent"]["code"], "OK");
    assert!(
        peers["result"]["structuredContent"]["facts"]["peers"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    // 5. flx_intent_connect enforces taint cap and succeeds with isolated proxy
    let bad_intent = call(
        7,
        "flx_intent_connect",
        json!({
            "target": "svc.example.com:443",
            "ttl_secs": 900,
            "trust": "untrusted_external"
        }),
    );
    assert_eq!(
        bad_intent["result"]["structuredContent"]["code"],
        "UNAUTHORIZED"
    );

    let ok_intent = call(
        8,
        "flx_intent_connect",
        json!({
            "target": "svc.example.com:443",
            "capability": "direct",
            "ttl_secs": 120,
            "client_plane": "ori",
            "qos_class": "realtime_av"
        }),
    );
    assert_eq!(ok_intent["result"]["structuredContent"]["code"], "OK");
    assert_eq!(
        ok_intent["result"]["structuredContent"]["facts"]["plan"]["kex"],
        "hybrid_x25519_ml_kem_768"
    );

    drop(stdin);
    let exit = child.wait().unwrap();
    assert!(exit.success());
    echo_task.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn regression_p1_1_mcp_flx_heal_untrusted_cannot_unlock_blocking_killswitch() {
    use std::fs;
    use std::time::Duration;

    use flx_daemon::{DaemonClient, DaemonConfig, start_daemon};

    let tmp = std::env::temp_dir().join(format!("flx-mcp-p1-1-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();
    let sock_path = tmp.join("flx.sock");
    let tok_path = tmp.join("flx.token");

    let handle = start_daemon(DaemonConfig {
        socket_path: sock_path.clone(),
        token_file: tok_path.clone(),
        profile_path: None,
        confirm_window: Duration::from_secs(5),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();

    let token = fs::read_to_string(&tok_path).unwrap().trim().to_string();
    let client = DaemonClient::new(sock_path.to_str().unwrap(), token, Some("en".to_string()));
    let ks_set = client
        .call(
            "killswitch.set",
            json!({
                "armed": true,
                "tunnel_healthy": false,
                "actor_kind": "human",
                "actor_id": "owner"
            }),
        )
        .await;
    assert_eq!(ks_set.facts["kill_switch"]["blocking_active"], true);

    let echo = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let echo_addr = echo.local_addr().unwrap();
    let echo_task = tokio::spawn(async move {
        if let Ok((mut s, _)) = echo.accept().await {
            let mut buf = [0u8; 8192];
            while let Ok(n) = s.read(&mut buf).await {
                if n == 0 {
                    break;
                }
                let _ = s.write_all(&buf[..n]).await;
            }
        }
    });

    let mut child = Command::new(flxctl_bin())
        .args([
            "--socket",
            sock_path.to_str().unwrap(),
            "--token-file",
            tok_path.to_str().unwrap(),
            "--locale",
            "en",
            "mcp",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let mut reader = BufReader::new(stdout);

    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {
            "name": "flx_heal",
            "arguments": {
                "target": echo_addr.to_string(),
                "trust": "untrusted_external"
            }
        }
    });
    writeln!(stdin, "{}", serde_json::to_string(&req).unwrap()).unwrap();
    stdin.flush().unwrap();
    let mut resp_line = String::new();
    reader.read_line(&mut resp_line).unwrap();
    let resp: Value = serde_json::from_str(&resp_line).unwrap();
    assert_eq!(resp["result"]["structuredContent"]["code"], "UNAUTHORIZED");

    let ks_after = client.call("killswitch.status", json!({})).await;
    assert_eq!(ks_after.facts["kill_switch"]["blocking_active"], true);
    assert_eq!(ks_after.facts["kill_switch"]["tunnel_healthy"], false);

    drop(stdin);
    let exit = child.wait().unwrap();
    assert!(exit.success());
    echo_task.abort();
    handle.shutdown().await;
    let _ = fs::remove_dir_all(&tmp);
}
