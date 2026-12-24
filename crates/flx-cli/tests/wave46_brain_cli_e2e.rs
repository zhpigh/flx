//! Wave 46 zero-mock CLI E2E test for `flxctl brain ...` against a live UDS daemon.

use std::process::Command;
use std::time::Duration;

use flx_daemon::{DaemonConfig, start_daemon};
use serde_json::Value;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn flxctl_brain_subcommands_end_to_end() {
    let dir = std::env::temp_dir().join(format!(
        "flx-w46-cli-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let sock = dir.join("flx.sock");
    let tok = dir.join("flx.token");

    let handle = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: tok.clone(),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_secs(5),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();

    let bin = env!("CARGO_BIN_EXE_flxctl");
    let run = |extra: &[&str]| -> (i32, Value) {
        let out = Command::new(bin)
            .args([
                "--socket",
                sock.to_str().unwrap(),
                "--token-file",
                tok.to_str().unwrap(),
                "--json",
            ])
            .args(extra)
            .output()
            .expect("spawn flxctl");
        let code = out.status.code().unwrap_or(-1);
        let parsed: Value = serde_json::from_slice(&out.stdout).expect("valid JSON envelope");
        (code, parsed)
    };

    // 1. route-model: CN direct & overseas flx
    let (rc1, r1) = run(&["brain", "route-model", "--model", "deepseek-r1"]);
    assert_eq!(rc1, 0, "{r1:?}");
    assert_eq!(r1["code"], "OK");
    assert_eq!(r1["facts"]["decision"]["target"], "direct");

    let (rc2, r2) = run(&["brain", "route-model", "--model", "gpt-4o"]);
    assert_eq!(rc2, 0, "{r2:?}");
    assert_eq!(r2["facts"]["decision"]["target"], "flx_proxy");

    // 2. lease-issue -> lease-verify -> lease-revoke
    let (rc3, l_iss) = run(&[
        "brain",
        "lease-issue",
        "--kind",
        "pure_inference_sandbox",
        "--subject",
        "friend-cli",
        "--model",
        "qwen-max",
        "--max-calls",
        "2",
        "--ttl-secs",
        "120",
    ]);
    assert_eq!(rc3, 0, "{l_iss:?}");
    let bearer = l_iss["facts"]["token"].as_str().unwrap().to_string();
    let lease_id = l_iss["facts"]["lease"]["lease_id"]
        .as_str()
        .unwrap()
        .to_string();

    // Negative control: sandbox rejects --request-tools
    let (rc_esc, esc) = run(&[
        "brain",
        "lease-verify",
        "--lease-token",
        &bearer,
        "--model",
        "qwen-max",
        "--request-tools",
    ]);
    assert_eq!(rc_esc, 4, "{esc:?}");
    assert_eq!(esc["code"], "UNAUTHORIZED");
    assert_eq!(
        esc["facts"]["brain_error_code"],
        "brain_sandbox_tool_escalation_denied"
    );

    let (rc_ok, v_ok) = run(&[
        "brain",
        "lease-verify",
        "--lease-token",
        &bearer,
        "--model",
        "qwen-max",
    ]);
    assert_eq!(rc_ok, 0, "{v_ok:?}");
    assert_eq!(v_ok["facts"]["verification"]["remaining_calls"], 1);

    let (rc_rev, l_rev) = run(&["brain", "lease-revoke", &lease_id, "--reason", "cli_done"]);
    assert_eq!(rc_rev, 0, "{l_rev:?}");
    assert_eq!(l_rev["facts"]["lease"]["revoked"], true);

    // 3. device-revoke & sync-status
    let (rc_dev, d_rev) = run(&["brain", "device-revoke", "lost-ipad", "--reason", "stolen"]);
    assert_eq!(rc_dev, 0, "{d_rev:?}");
    assert_eq!(d_rev["facts"]["receipt"]["new_epoch"], 2);

    let (rc_st, st) = run(&["brain", "sync-status"]);
    assert_eq!(rc_st, 0, "{st:?}");
    assert_eq!(st["facts"]["sync"]["schema_version"], "sovereign.brain.v1");
    assert_eq!(st["facts"]["sync"]["sync_epoch"], 2);

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
