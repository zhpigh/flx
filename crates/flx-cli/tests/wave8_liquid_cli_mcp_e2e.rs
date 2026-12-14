//! Wave 8A CLI (`flxctl liquid status/route`) & MCP (`flx_liquid_status`/`flx_liquid_route`) E2E.

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::time::Duration;

use flx_daemon::{DaemonConfig, start_daemon};
use serde_json::{Value, json};

fn flxctl_bin() -> &'static str {
    env!("CARGO_BIN_EXE_flxctl")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn wave8_cli_and_mcp_liquid_status_and_route_e2e() {
    let dir = std::env::temp_dir().join(format!("flx-w8a-cli-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let cfg = DaemonConfig {
        socket_path: dir.join("flx.sock"),
        token_file: dir.join("flx.token"),
        profile_path: None,
        confirm_window: Duration::from_secs(5),
        token_ttl: Duration::from_secs(3600),
        mixed_listen_addr: None,
    };
    let handle = start_daemon(cfg).await.unwrap();
    let sock = handle.socket_path.to_str().unwrap().to_string();
    let tok = handle.token_file.to_str().unwrap().to_string();

    // 1. CLI `flxctl liquid status --json`
    let st_out = Command::new(flxctl_bin())
        .args([
            "--socket",
            &sock,
            "--token-file",
            &tok,
            "--json",
            "liquid",
            "status",
        ])
        .output()
        .unwrap();
    assert!(
        st_out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&st_out.stderr)
    );
    let st_json: Value = serde_json::from_slice(&st_out.stdout).unwrap();
    assert_eq!(st_json["ok"], true);
    assert_eq!(st_json["code"], "OK");
    assert_eq!(st_json["facts"]["liquid"]["end_state_truth"], "verified");

    // 2. CLI `flxctl liquid route github.com --qos ControlTunnel --json`
    let rt_out = Command::new(flxctl_bin())
        .args([
            "--socket",
            &sock,
            "--token-file",
            &tok,
            "--json",
            "liquid",
            "route",
            "github.com",
            "--qos",
            "ControlTunnel",
        ])
        .output()
        .unwrap();
    assert!(
        rt_out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&rt_out.stderr)
    );
    let rt_json: Value = serde_json::from_slice(&rt_out.stdout).unwrap();
    assert_eq!(rt_json["ok"], true);
    assert_eq!(rt_json["code"], "OK");
    assert_eq!(rt_json["facts"]["decision"]["target"], "github.com");
    assert_eq!(rt_json["facts"]["decision"]["qos_class"], "control_tunnel");
    assert_eq!(
        rt_json["facts"]["decision"]["selected_kind"],
        "local_direct"
    );

    // 3. CLI fail-closed on invalid QoS (exit code 2)
    let bad_qos = Command::new(flxctl_bin())
        .args([
            "--socket",
            &sock,
            "--token-file",
            &tok,
            "--json",
            "liquid",
            "route",
            "github.com",
            "--qos",
            "bad_qos",
        ])
        .output()
        .unwrap();
    assert_eq!(bad_qos.status.code(), Some(2));
    let bad_json: Value = serde_json::from_slice(&bad_qos.stdout).unwrap();
    assert_eq!(bad_json["code"], "INVALID_ARGUMENT");

    // 4. MCP stdio subprocess calling flx_liquid_status & flx_liquid_route
    let mut child = Command::new(flxctl_bin())
        .args([
            "--socket",
            &sock,
            "--token-file",
            &tok,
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
    let mut reader = BufReader::new(child.stdout.take().unwrap());

    let mut call_mcp = |id: u64, name: &str, arguments: Value| -> Value {
        let req = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/call",
            "params": { "name": name, "arguments": arguments }
        });
        writeln!(stdin, "{}", serde_json::to_string(&req).unwrap()).unwrap();
        stdin.flush().unwrap();
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    };

    let m_st = call_mcp(1, "flx_liquid_status", json!({}));
    assert_eq!(m_st["result"]["structuredContent"]["code"], "OK");
    assert_eq!(
        m_st["result"]["structuredContent"]["facts"]["liquid"]["share_egress"],
        "auto"
    );

    let m_rt = call_mcp(
        2,
        "flx_liquid_route",
        json!({
            "target": "github.com",
            "qos_class": "ObjectStream",
            "actor_kind": "human",
            "share_egress": "off"
        }),
    );
    assert_eq!(m_rt["result"]["structuredContent"]["code"], "OK");
    assert_eq!(
        m_rt["result"]["structuredContent"]["facts"]["decision"]["qos_class"],
        "object_stream"
    );

    let m_pinned = call_mcp(
        4,
        "flx_liquid_route",
        json!({ "target": "api.openai.com", "qos_class": "ControlTunnel" }),
    );
    assert_eq!(
        m_pinned["result"]["structuredContent"]["facts"]["decision"]["selected_kind"],
        "pinned_bypass"
    );

    let m_bad = call_mcp(
        3,
        "flx_liquid_route",
        json!({ "target": "https://user\r\n@github.com" }),
    );
    assert_eq!(
        m_bad["result"]["structuredContent"]["code"],
        "INVALID_ARGUMENT"
    );

    drop(stdin);
    let status = child.wait().unwrap();
    assert!(status.success());
    handle.shutdown().await;
}
