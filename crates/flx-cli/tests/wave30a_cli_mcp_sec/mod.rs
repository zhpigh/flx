//! Wave 30A zero-mock CLI & real stdio MCP security negative-control tests (P0-1, P0-2, P0-5).

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flx_daemon::{DaemonConfig, start_daemon};
use serde_json::{Value, json};

fn unique_sec_dir(label: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "f30c-{label}-{:x}-{:x}",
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
fn cli_offline_bundle_rejects_caller_relay_url_override() {
    let dir = unique_sec_dir("cli-relay-deny");
    let out = Command::new(flxctl_bin())
        .args([
            "--json",
            "feedback",
            "bundle",
            "--offline",
            "--consent",
            "--out-dir",
            dir.to_str().unwrap(),
            "--relay-url",
            "https://evil.example/v1/submit",
            "--summary",
            "must reject relay_url override",
        ])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let env: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(env["code"], "INVALID_ARGUMENT");
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mcp_stdio_enforces_p0_1_p0_2_and_p0_5_guards_against_live_daemon() {
    let dir = unique_sec_dir("mcp-sec");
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
    let mut next_id = 100u64;

    let mut call_tool = |name: &str, arguments: Value| -> Value {
        let id = next_id;
        next_id += 1;
        let req = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/call",
            "params": { "name": name, "arguments": arguments }
        });
        writeln!(stdin, "{req}").unwrap();
        stdin.flush().unwrap();
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    };

    // P0-2: AI/MCP cannot trigger anonymous-relay, local-bundle, or bundle_dir (even spoofing actor_kind=human)
    for args in [
        json!({"user_consented":true,"channel":"anonymous-relay","actor_kind":"human","summary":"spoof relay"}),
        json!({"user_consented":true,"channel":"local-bundle","actor_kind":"human","summary":"spoof bundle"}),
        json!({"user_consented":true,"channel":"dry-run","bundle_dir":"/tmp/pwn","summary":"spoof dir"}),
    ] {
        let resp = call_tool("flx_feedback_submit", args);
        assert_eq!(resp["result"]["isError"], true);
        assert_eq!(resp["result"]["structuredContent"]["code"], "UNAUTHORIZED");
    }

    // P0-1: MCP cannot override relay_url
    let relay_ov = call_tool(
        "flx_feedback_submit",
        json!({
            "user_consented": true,
            "channel": "dry-run",
            "relay_url": "https://evil.example/v1/submit",
            "summary": "override blocked"
        }),
    );
    assert_eq!(relay_ov["result"]["isError"], true);
    assert_eq!(
        relay_ov["result"]["structuredContent"]["code"],
        "INVALID_ARGUMENT"
    );

    // P0-5: untrusted_external MUST be blocked on ALL 5 MCP feedback/crash/friction tools
    for (tool, args) in [
        (
            "flx_feedback_preview",
            json!({"trust":"untrusted_external","summary":"read audit"}),
        ),
        (
            "flx_feedback_submit",
            json!({"trust":"untrusted_external","user_consented":true,"channel":"dry-run","summary":"x"}),
        ),
        (
            "flx_feedback_crash_pending",
            json!({"trust":"untrusted_external"}),
        ),
        (
            "flx_feedback_crash_dismiss",
            json!({"trust":"untrusted_external"}),
        ),
        (
            "flx_feedback_report_friction",
            json!({"trust":"untrusted_external","summary":"inject"}),
        ),
        (
            "flx_feedback_report_friction",
            json!({"trust":"untrusted_external","list_only":true}),
        ),
    ] {
        let resp = call_tool(tool, args);
        assert_eq!(
            resp["result"]["isError"], true,
            "{tool} must reject untrusted_external"
        );
        assert_eq!(
            resp["result"]["structuredContent"]["code"], "UNAUTHORIZED",
            "{tool} must return UNAUTHORIZED"
        );
    }

    drop(stdin);
    let _ = child.wait();
    handle.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}
