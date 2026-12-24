//! Wave 30A zero-mock CLI (`flxctl feedback preview|bundle|friction`) and real stdio MCP E2E tests.

mod wave30a_cli_mcp_sec;

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flx_core::FEEDBACK_SCHEMA_VERSION;
use flx_daemon::{DaemonConfig, start_daemon};
use serde_json::{Value, json};

fn unique_temp_dir(label: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "f30f-{label}-{:x}-{:x}",
        std::process::id(),
        nanos & 0xffff_ffff
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn flxctl_bin() -> &'static str {
    env!("CARGO_BIN_EXE_flxctl")
}

#[test]
fn cli_feedback_offline_preview_and_consent_guarded_bundle() {
    let dir = unique_temp_dir("cli-offline");

    // 1. Offline preview redacts secrets and never sends outbound
    let out = Command::new(flxctl_bin())
        .args([
            "--json",
            "feedback",
            "preview",
            "--offline",
            "--kind",
            "bug",
            "--summary",
            "Sub failed https://sub.secret.example/sub?token=tok_cli_123 from 203.0.113.9 /Users/alice_cli/cfg",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let env: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(env["code"], "OK");
    assert_eq!(env["facts"]["schema"], FEEDBACK_SCHEMA_VERSION);
    assert_eq!(env["facts"]["outbound_sent"], false);
    assert_eq!(
        env["facts"]["preview"]["payload"]["redaction_verified"],
        true
    );
    assert!(!stdout.contains("tok_cli_123"));
    assert!(!stdout.contains("203.0.113.9"));
    assert!(!stdout.contains("alice_cli"));

    // 2. Negative control: bundle without --consent MUST exit 4 (UNAUTHORIZED) & write zero files
    let denied = Command::new(flxctl_bin())
        .args([
            "--json",
            "feedback",
            "bundle",
            "--offline",
            "--out-dir",
            dir.to_str().unwrap(),
            "--summary",
            "No consent must fail",
        ])
        .output()
        .unwrap();
    assert_eq!(denied.status.code(), Some(4));
    let denied_env: Value = serde_json::from_slice(&denied.stdout).unwrap();
    assert_eq!(denied_env["code"], "UNAUTHORIZED");
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);

    // 3. Positive control: bundle with --consent writes sanitized JSON & Markdown files
    let ok = Command::new(flxctl_bin())
        .args([
            "--json",
            "feedback",
            "bundle",
            "--offline",
            "--consent",
            "--out-dir",
            dir.to_str().unwrap(),
            "--summary",
            "Timeout reaching 198.51.100.44",
        ])
        .output()
        .unwrap();
    assert!(ok.status.success());
    let ok_env: Value = serde_json::from_slice(&ok.stdout).unwrap();
    assert_eq!(ok_env["code"], "OK");
    assert_eq!(ok_env["facts"]["user_consented"], true);
    let json_path = ok_env["facts"]["bundle_files"]["json_path"]
        .as_str()
        .unwrap();
    let md_path = ok_env["facts"]["bundle_files"]["markdown_path"]
        .as_str()
        .unwrap();
    let json_disk = fs::read_to_string(json_path).unwrap();
    let md_disk = fs::read_to_string(md_path).unwrap();
    assert!(!json_disk.contains("198.51.100.44"));
    assert!(!md_disk.contains("198.51.100.44"));

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cli_feedback_friction_and_mcp_stdio_roundtrip() {
    let dir = unique_temp_dir("cli-mcp");
    let sock = dir.join("flx.sock");
    let tok_file = dir.join("flx.token");
    let handle = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: tok_file.clone(),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_secs(5),
        token_ttl: Duration::from_secs(3600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();

    // 1. CLI friction record & list against live daemon
    let rec = Command::new(flxctl_bin())
        .args([
            "--json",
            "--socket",
            sock.to_str().unwrap(),
            "--token-file",
            tok_file.to_str().unwrap(),
            "feedback",
            "friction",
            "--tool",
            "flx_heal",
            "--category",
            "timeout",
            "--error-code",
            "E_TIMEOUT",
            "--latency-ms",
            "3200",
            "--retries",
            "2",
            "--summary",
            "Heal timed out on 203.0.113.71",
        ])
        .output()
        .unwrap();
    assert!(rec.status.success());
    let rec_env: Value = serde_json::from_slice(&rec.stdout).unwrap();
    assert_eq!(rec_env["code"], "OK");
    assert_eq!(rec_env["facts"]["recorded"], true);
    assert_eq!(rec_env["facts"]["outbound_sent"], false);
    assert!(!String::from_utf8_lossy(&rec.stdout).contains("203.0.113.71"));

    // 2. Real stdio MCP subprocess calling Wave 30A feedback tools
    let mut child = Command::new(flxctl_bin())
        .args([
            "--socket",
            sock.to_str().unwrap(),
            "--token-file",
            tok_file.to_str().unwrap(),
            "mcp",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());

    let mut send_recv = |req: Value| -> Value {
        writeln!(stdin, "{req}").unwrap();
        stdin.flush().unwrap();
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    };

    let pv = send_recv(json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {
            "name": "flx_feedback_preview",
            "arguments": { "summary": "MCP preview with Bearer secret_mcp_tok_99 and 198.51.100.8" }
        }
    }));
    assert_eq!(pv["result"]["structuredContent"]["code"], "OK");
    let pv_str = serde_json::to_string(&pv).unwrap();
    assert!(!pv_str.contains("secret_mcp_tok_99"));
    assert!(!pv_str.contains("198.51.100.8"));

    // MCP submit with user_consented=false MUST fail with UNAUTHORIZED
    let denied = send_recv(json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": {
            "name": "flx_feedback_submit",
            "arguments": { "user_consented": false, "summary": "blocked" }
        }
    }));
    assert_eq!(denied["result"]["isError"], true);
    assert_eq!(
        denied["result"]["structuredContent"]["code"],
        "UNAUTHORIZED"
    );

    // MCP submit with user_consented=true dry-run succeeds
    let dry = send_recv(json!({
        "jsonrpc": "2.0",
        "id": 3,
        "method": "tools/call",
        "params": {
            "name": "flx_feedback_submit",
            "arguments": { "user_consented": true, "channel": "dry-run", "summary": "consented dry-run" }
        }
    }));
    assert_eq!(dry["result"]["structuredContent"]["code"], "OK");
    assert_eq!(
        dry["result"]["structuredContent"]["facts"]["outbound_sent"],
        false
    );

    // MCP friction list includes earlier CLI entry + new MCP entry
    let fr = send_recv(json!({
        "jsonrpc": "2.0",
        "id": 4,
        "method": "tools/call",
        "params": {
            "name": "flx_feedback_report_friction",
            "arguments": {
                "tool_or_cmd": "flx_diagnose",
                "category": "capability_gap",
                "summary": "Need QUIC loss breakdown"
            }
        }
    }));
    assert_eq!(fr["result"]["structuredContent"]["code"], "OK");
    assert_eq!(fr["result"]["structuredContent"]["facts"]["ring_len"], 2);
    assert_eq!(
        fr["result"]["structuredContent"]["facts"]["outbound_sent"],
        false
    );

    // MCP crash pending / dismiss read-only check
    let cp = send_recv(json!({
        "jsonrpc": "2.0",
        "id": 5,
        "method": "tools/call",
        "params": { "name": "flx_feedback_crash_pending", "arguments": {} }
    }));
    assert_eq!(cp["result"]["structuredContent"]["code"], "OK");
    assert_eq!(
        cp["result"]["structuredContent"]["facts"]["has_pending"],
        false
    );

    drop(stdin);
    let _ = child.wait();
    handle.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}
