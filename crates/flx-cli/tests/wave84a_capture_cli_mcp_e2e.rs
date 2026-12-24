//! Wave 84A CLI & MCP human-AI parity E2E for `flxctl capture ...` and `flx_capture_*` MCP tools.

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flx_core::{CaptureRecordInput, HeaderPair, WaterfallTimings};
use flx_daemon::{DaemonConfig, start_daemon};
use serde_json::{Value, json};

fn unique_tmp_dir(prefix: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("flx-{prefix}-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn run_flxctl(sock: &std::path::Path, tok: &std::path::Path, args: &[&str]) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_flxctl"))
        .arg("--json")
        .arg("--socket")
        .arg(sock)
        .arg("--token-file")
        .arg(tok)
        .args(args)
        .output()
        .expect("run flxctl");
    assert!(
        out.status.success(),
        "flxctl {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).expect("valid JSON envelope")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn wave84a_capture_cli_and_mcp_human_ai_parity_e2e() {
    let dir = unique_tmp_dir("w84a-cli");
    let sock = dir.join("flx.sock");
    let tok = dir.join("flx.token");
    let h = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: tok.clone(),
        profile_path: None,
        confirm_window: Duration::from_secs(2),
        token_ttl: Duration::from_secs(3600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();

    h.runtime.capture.write().await.record(CaptureRecordInput {
        started_at_ms: 1_760_000_000_500,
        method: "GET".to_string(),
        raw_url: "https://api.example.test/v2?token=cli_secret_tok&ok=1".to_string(),
        host: "api.example.test".to_string(),
        scheme: "https".to_string(),
        status: Some(200),
        timings: WaterfallTimings {
            dns_ms: Some(3),
            connect_ms: Some(11),
            tls_ms: Some(19),
            ttfb_ms: Some(28),
            total_ms: Some(42),
        },
        request_bytes: 90,
        response_bytes: 210,
        decrypted: true,
        bypassed_reason: None,
        rewritten: false,
        mocked: false,
        matched_rule_id: None,
        request_headers: vec![HeaderPair::new("Authorization", "Bearer cli_bearer_secret")],
        response_headers: vec![HeaderPair::new("Set-Cookie", "sid=cli_cookie_secret")],
        request_body: vec![],
    });

    // 1. CLI parity: waterfall, rewrite set/list, export-har
    let wf_cli = run_flxctl(&sock, &tok, &["capture", "waterfall", "--limit", "10"]);
    assert_eq!(wf_cli["code"], "OK");
    assert_eq!(wf_cli["facts"]["returned_count"], 1);
    assert_eq!(wf_cli["facts"]["privacy_bypass_enabled"], true);

    let set_cli = run_flxctl(
        &sock,
        &tok,
        &[
            "capture",
            "rewrite",
            "set",
            "--rules-json",
            r#"[{"id":"cli-rw","host":"api.example.test","path_prefix":"/v2","set_request_headers":[{"name":"X-Cli","value":"1"}]}]"#,
        ],
    );
    assert_eq!(set_cli["code"], "OK");
    assert_eq!(set_cli["facts"]["rule_count"], 1);

    let list_cli = run_flxctl(&sock, &tok, &["capture", "rewrite", "list"]);
    assert_eq!(list_cli["code"], "OK");
    assert_eq!(list_cli["facts"]["rule_count"], 1);

    let har_cli = run_flxctl(&sock, &tok, &["capture", "export-har", "--limit", "10"]);
    assert_eq!(har_cli["code"], "OK");
    let har_str = har_cli["facts"]["har_json"].as_str().unwrap();
    assert!(!har_str.contains("cli_secret_tok"));
    assert!(!har_str.contains("cli_bearer_secret"));
    assert!(!har_str.contains("cli_cookie_secret"));

    // 2. MCP stdio parity: flx_capture_waterfall, flx_capture_rewrite_list, flx_capture_export_har
    let mut child = Command::new(env!("CARGO_BIN_EXE_flxctl"))
        .arg("--socket")
        .arg(&sock)
        .arg("--token-file")
        .arg(&tok)
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn flxctl mcp");
    let mut stdin = child.stdin.take().unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());

    let mut send_recv = |req: Value| -> Value {
        writeln!(stdin, "{}", serde_json::to_string(&req).unwrap()).unwrap();
        stdin.flush().unwrap();
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        serde_json::from_str(line.trim()).expect("valid MCP JSON")
    };

    let _ = send_recv(json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }));

    let wf_mcp = send_recv(json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": { "name": "flx_capture_waterfall", "arguments": { "limit": 10 } }
    }));
    assert_eq!(wf_mcp["result"]["structuredContent"]["code"], "OK");
    assert_eq!(
        wf_mcp["result"]["structuredContent"]["facts"]["returned_count"],
        1
    );

    let rw_mcp = send_recv(json!({
        "jsonrpc": "2.0",
        "id": 3,
        "method": "tools/call",
        "params": { "name": "flx_capture_rewrite_list", "arguments": {} }
    }));
    assert_eq!(rw_mcp["result"]["structuredContent"]["code"], "OK");
    assert_eq!(
        rw_mcp["result"]["structuredContent"]["facts"]["rule_count"],
        1
    );

    let har_mcp = send_recv(json!({
        "jsonrpc": "2.0",
        "id": 4,
        "method": "tools/call",
        "params": { "name": "flx_capture_export_har", "arguments": { "limit": 10 } }
    }));
    assert_eq!(har_mcp["result"]["structuredContent"]["code"], "OK");
    let har_mcp_str = har_mcp["result"]["structuredContent"]["facts"]["har_json"]
        .as_str()
        .unwrap();
    assert!(!har_mcp_str.contains("cli_bearer_secret"));
    assert!(har_mcp_str.contains("[REDACTED]"));

    drop(stdin);
    let _ = child.wait();
    h.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
