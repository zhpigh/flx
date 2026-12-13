use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

use serde_json::{Value, json};
use tokio::net::TcpListener;

fn flxctl_bin() -> &'static str {
    env!("CARGO_BIN_EXE_flxctl")
}

#[test]
fn cli_offline_status_exit_codes_and_two_layer_envelope() {
    // 1. Offline status returns exit 0 with two-layer JSON envelope
    let out = Command::new(flxctl_bin())
        .args(["status", "--offline", "--json", "--locale", "en"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let env: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(env["ok"], true);
    assert_eq!(env["code"], "OK");
    assert_eq!(env["facts"]["mode"], "rule");
    assert_eq!(env["facts"]["theme"], "system");
    assert_eq!(env["facts"]["locale"], "system");
    assert_eq!(env["active_locale"], "en");

    // 2. Unreachable daemon socket returns exit code 3 + DAEMON_UNREACHABLE
    let unreachable = Command::new(flxctl_bin())
        .args([
            "--socket",
            "/tmp/flx-nonexistent-test-99999.sock",
            "status",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(unreachable.status.code(), Some(3));
    let u_env: Value = serde_json::from_slice(&unreachable.stdout).unwrap();
    assert_eq!(u_env["ok"], false);
    assert_eq!(u_env["code"], "DAEMON_UNREACHABLE");

    // 3. Invalid CLI argument returns exit code 2
    let bad = Command::new(flxctl_bin())
        .args(["unknown-subcommand"])
        .output()
        .unwrap();
    assert_eq!(bad.status.code(), Some(2));
}

#[tokio::test]
async fn mcp_stdio_subprocess_full_9_tool_e2e() {
    // Start a real local TCP listener for flx_probe_target & flx_diagnose
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let target_addr = listener.local_addr().unwrap();
    let accept_task = tokio::spawn(async move {
        for _ in 0..3 {
            let _ = listener.accept().await;
        }
    });

    let mut child = Command::new(flxctl_bin())
        .args([
            "--socket",
            "/tmp/flx-mcp-standalone-no-daemon.sock",
            "--locale",
            "en",
            "mcp",
            "--confirm-ms",
            "5000",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let mut reader = BufReader::new(stdout);

    let mut send_recv = |req: Value| -> Value {
        let line = serde_json::to_string(&req).unwrap();
        writeln!(stdin, "{line}").unwrap();
        stdin.flush().unwrap();
        let mut resp_line = String::new();
        reader.read_line(&mut resp_line).unwrap();
        serde_json::from_str(&resp_line).unwrap()
    };

    // 1. initialize
    let init = send_recv(json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {}
    }));
    assert_eq!(init["result"]["serverInfo"]["name"], "flxctl-mcp");

    // 2. tools/list must expose all 9 required tools
    let list = send_recv(json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/list",
        "params": {}
    }));
    let tools = list["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 9);
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    for expected in [
        "flx_status",
        "flx_list_nodes",
        "flx_probe_target",
        "flx_diagnose",
        "flx_switch_mode",
        "flx_select_node",
        "flx_add_temp_rule",
        "flx_create_isolated_proxy",
        "flx_rollback",
    ] {
        assert!(names.contains(&expected), "missing MCP tool {expected}");
    }

    // 3. flx_status
    let st = send_recv(json!({
        "jsonrpc": "2.0",
        "id": 3,
        "method": "tools/call",
        "params": { "name": "flx_status", "arguments": {} }
    }));
    assert_eq!(st["result"]["structuredContent"]["code"], "OK");
    assert_eq!(st["result"]["structuredContent"]["facts"]["mode"], "rule");

    // 4. flx_probe_target against real local listener
    let probe = send_recv(json!({
        "jsonrpc": "2.0",
        "id": 4,
        "method": "tools/call",
        "params": {
            "name": "flx_probe_target",
            "arguments": { "host": "127.0.0.1", "port": target_addr.port() }
        }
    }));
    assert_eq!(probe["result"]["structuredContent"]["code"], "OK");
    assert_eq!(
        probe["result"]["structuredContent"]["facts"]["reachable"],
        true
    );

    // 5. flx_diagnose against real local listener
    let diag = send_recv(json!({
        "jsonrpc": "2.0",
        "id": 5,
        "method": "tools/call",
        "params": {
            "name": "flx_diagnose",
            "arguments": { "url": format!("http://{target_addr}/check") }
        }
    }));
    assert_eq!(diag["result"]["structuredContent"]["code"], "OK");
    assert_eq!(
        diag["result"]["structuredContent"]["facts"]["outcome"],
        "HEALTHY"
    );

    // 6. flx_add_temp_rule blocked by Anti-Self-Lockout pin
    let pinned = send_recv(json!({
        "jsonrpc": "2.0",
        "id": 6,
        "method": "tools/call",
        "params": {
            "name": "flx_add_temp_rule",
            "arguments": {
                "match_type": "domain_exact",
                "value": "api.anthropic.com",
                "outbound": "reject",
                "ttl_secs": 30
            }
        }
    }));
    assert_eq!(
        pinned["result"]["structuredContent"]["code"],
        "PINNED_BY_ANTI_SELF_LOCKOUT"
    );

    // 7. flx_switch_mode enters 2PC APPROVAL_REQUIRED, then flx_rollback reverts
    let sw = send_recv(json!({
        "jsonrpc": "2.0",
        "id": 7,
        "method": "tools/call",
        "params": {
            "name": "flx_switch_mode",
            "arguments": { "mode": "global", "reason": "mcp test" }
        }
    }));
    assert_eq!(
        sw["result"]["structuredContent"]["code"],
        "APPROVAL_REQUIRED"
    );

    let rb = send_recv(json!({
        "jsonrpc": "2.0",
        "id": 8,
        "method": "tools/call",
        "params": { "name": "flx_rollback", "arguments": { "reason": "revert" } }
    }));
    assert_eq!(
        rb["result"]["structuredContent"]["code"],
        "ROLLBACK_TRIGGERED"
    );
    assert_eq!(rb["result"]["structuredContent"]["facts"]["mode"], "rule");

    // 8. flx_create_isolated_proxy spawns real ephemeral listener
    let px = send_recv(json!({
        "jsonrpc": "2.0",
        "id": 9,
        "method": "tools/call",
        "params": {
            "name": "flx_create_isolated_proxy",
            "arguments": { "outbound": "direct", "ttl_secs": 30, "reason": "mcp probe" }
        }
    }));
    assert_eq!(px["result"]["structuredContent"]["code"], "OK");
    assert!(
        px["result"]["structuredContent"]["facts"]["proxy"]["listen_addr"]
            .as_str()
            .unwrap()
            .starts_with("127.0.0.1:")
    );

    // Clean EOF shutdown
    drop(stdin);
    let status = child.wait().unwrap();
    assert!(status.success());
    accept_task.abort();
}
