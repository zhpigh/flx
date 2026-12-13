use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

use serde_json::{Value, json};

fn flxctl_bin() -> &'static str {
    env!("CARGO_BIN_EXE_flxctl")
}

#[test]
fn regression_p1_2_and_p2_1_mcp_switch_mode_confirm_forwards_trust_and_fails_closed() {
    let mut child = Command::new(flxctl_bin())
        .args([
            "--socket",
            "/tmp/flx-mcp-taint-reg-nonexistent.sock",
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
        writeln!(stdin, "{}", serde_json::to_string(&req).unwrap()).unwrap();
        stdin.flush().unwrap();
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    };

    // 1. Trusted MCP proposes 2PC mode switch
    let propose = send_recv(json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {
            "name": "flx_switch_mode",
            "arguments": { "mode": "global", "reason": "mcp taint test" }
        }
    }));
    assert_eq!(
        propose["result"]["structuredContent"]["code"],
        "APPROVAL_REQUIRED"
    );
    let tx_id = propose["result"]["structuredContent"]["facts"]["pending_tx"]["tx_id"]
        .as_str()
        .unwrap()
        .to_string();

    // 2. UntrustedExternal attempting confirm_tx_id MUST be rejected UNAUTHORIZED
    let untrusted_confirm = send_recv(json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": {
            "name": "flx_switch_mode",
            "arguments": {
                "confirm_tx_id": tx_id,
                "trust": "untrusted_external",
                "client_plane": "emo"
            }
        }
    }));
    assert_eq!(
        untrusted_confirm["result"]["structuredContent"]["code"],
        "UNAUTHORIZED"
    );

    // 3. Non-string `trust: 123` on confirm_tx_id MUST fail closed with INVALID_ARGUMENT
    let non_string_confirm = send_recv(json!({
        "jsonrpc": "2.0",
        "id": 3,
        "method": "tools/call",
        "params": {
            "name": "flx_switch_mode",
            "arguments": {
                "confirm_tx_id": tx_id,
                "trust": 123
            }
        }
    }));
    assert_eq!(
        non_string_confirm["result"]["structuredContent"]["code"],
        "INVALID_ARGUMENT"
    );

    // 4. Trusted confirm succeeds cleanly
    let ok_confirm = send_recv(json!({
        "jsonrpc": "2.0",
        "id": 4,
        "method": "tools/call",
        "params": {
            "name": "flx_switch_mode",
            "arguments": { "confirm_tx_id": tx_id }
        }
    }));
    assert_eq!(ok_confirm["result"]["structuredContent"]["code"], "OK");

    drop(stdin);
    assert!(child.wait().unwrap().success());
}
