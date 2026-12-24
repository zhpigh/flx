//! Wave 83A CLI & MCP human-AI parity E2E for `flxctl l1 observability` and `flx_l1_observability`.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flx_daemon::link_core::{LinkCoreClient, TunnelOpenParams, open_tunnel_with};
use flx_daemon::{DaemonConfig, start_daemon};
use flx_i18n::ResponseCode;
use serde_json::{Value, json};
use tokio::net::TcpListener;

fn flxctl_bin() -> &'static str {
    env!("CARGO_BIN_EXE_flxctl")
}

#[tokio::test]
async fn wave83a_cli_and_mcp_l1_observability_human_ai_parity_e2e() {
    let dir = std::path::PathBuf::from(format!(
        "/tmp/flx-w83a-cli-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    let sock = dir.join("flx.sock");
    let tok_file = dir.join("flx.token");

    let handle = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: tok_file.clone(),
        profile_path: None,
        confirm_window: Duration::from_secs(5),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();
    handle.runtime.tunnels.set_allow_loopback_for_test(true);

    let echo = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let echo_addr = echo.local_addr().unwrap();
    let link = LinkCoreClient::new(&sock, handle.token.clone(), Some("en".into()));
    let tun = open_tunnel_with(
        &link,
        &TunnelOpenParams {
            target_host: echo_addr.ip().to_string(),
            target_port: echo_addr.port(),
            via: Some("direct".into()),
            ttl_secs: Some(300),
            owner_app: Some("sen".into()),
            qos_class: Some("database_long_lived".into()),
            reuse_key: Some("cli-parity-db".into()),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(tun.code, ResponseCode::Ok, "{tun:?}");

    // 1. CLI: `flxctl --json l1 observability`
    let sock_s = sock.to_string_lossy().to_string();
    let tok_s = tok_file.to_string_lossy().to_string();
    let out = tokio::task::spawn_blocking(move || {
        Command::new(flxctl_bin())
            .args([
                "--json",
                "--socket",
                &sock_s,
                "--token-file",
                &tok_s,
                "l1",
                "observability",
            ])
            .output()
            .unwrap()
    })
    .await
    .unwrap();
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let cli_env: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(cli_env["code"], "OK");
    assert_eq!(cli_env["facts"]["tunnels"]["active_count"], 1);
    assert_eq!(
        cli_env["facts"]["tunnels"]["by_reuse_key"]["cli-parity-db"]["qos_class"],
        "database_long_lived"
    );

    // 2. MCP: `flxctl mcp` calling `flx_l1_observability` over real stdio JSON-RPC 2.0
    let sock_m = sock.to_string_lossy().to_string();
    let tok_m = tok_file.to_string_lossy().to_string();
    let mcp_env: Value = tokio::task::spawn_blocking(move || {
        let mut child = Command::new(flxctl_bin())
            .args(["--socket", &sock_m, "--token-file", &tok_m, "mcp"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        let mut reader = BufReader::new(child.stdout.take().unwrap());
        let mut rpc = |req: Value| -> Value {
            writeln!(stdin, "{req}").unwrap();
            stdin.flush().unwrap();
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            serde_json::from_str(&line).unwrap()
        };
        let _ = rpc(json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }));
        let resp = rpc(json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": { "name": "flx_l1_observability", "arguments": {} }
        }));
        drop(stdin);
        let _ = child.wait();
        resp
    })
    .await
    .unwrap();

    let sc = &mcp_env["result"]["structuredContent"];
    assert_eq!(sc["code"], "OK");
    assert_eq!(sc["facts"]["tunnels"]["active_count"], 1);
    assert_eq!(
        sc["facts"]["tunnels"]["by_reuse_key"]["cli-parity-db"]["qos_class"],
        "database_long_lived"
    );
    assert_eq!(
        sc["facts"]["failover"]["active_node"],
        cli_env["facts"]["failover"]["active_node"]
    );

    drop(echo);
    handle.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}
