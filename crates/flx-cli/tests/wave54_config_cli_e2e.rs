//! Wave 54A zero-mock CLI E2E test for `flxctl config ...` against a live UDS daemon.

use std::process::Command;
use std::time::Duration;

use flx_daemon::{DaemonConfig, start_daemon};
use serde_json::Value;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn flxctl_config_subcommands_end_to_end() {
    let dir = std::env::temp_dir().join(format!(
        "flx-w54-cli-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let sov_root = dir.join("sovereign");
    let sock = dir.join("flx.sock");
    let tok = dir.join("flx.token");

    let handle = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: tok.clone(),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_secs(15),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();
    handle
        .runtime
        .iceberg
        .configure_sovereign_root(sov_root.clone())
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

    // 1. config schema + search
    let (rc1, r1) = run(&["config", "schema", "--query", "端口"]);
    assert_eq!(rc1, 0, "{r1:?}");
    assert_eq!(r1["code"], "OK");
    assert_eq!(r1["facts"]["app_id"], "flx");
    assert_eq!(r1["facts"]["search_hits"][0]["key"], "inbound.mixed_port");

    // 2. config set + get + overrides (R1 Instant)
    let (rc2, r2) = run(&["config", "set", "mode", "global", "--reason", "cli_pilot"]);
    assert_eq!(rc2, 0, "{r2:?}");
    assert_eq!(r2["code"], "OK");
    let mode_tx = r2["facts"]["receipt"]["tx_id"]
        .as_str()
        .unwrap()
        .to_string();

    let (rc3, r3) = run(&["config", "get", "mode"]);
    assert_eq!(rc3, 0, "{r3:?}");
    assert_eq!(r3["facts"]["value"], "global");
    assert_eq!(r3["facts"]["is_modified"], true);

    let (rc4, r4) = run(&["config", "overrides"]);
    assert_eq!(rc4, 0, "{r4:?}");
    assert_eq!(r4["facts"]["count"], 1);

    // 3. AI self-confirm on R3 kill_switch is HARD-REJECTED (exit 4 / UNAUTHORIZED)
    let (rc_deny, r_deny) = run(&[
        "config",
        "set",
        "kill_switch",
        "false",
        "--actor",
        "ai",
        "--force",
    ]);
    assert_eq!(rc_deny, 4, "{r_deny:?}");
    assert_eq!(r_deny["code"], "UNAUTHORIZED");
    assert_eq!(r_deny["facts"]["error_code"], "REMOTE_CONFIRM_FORBIDDEN");

    // 4. Local human preview -> token -> R3 set -> audit -> undo -> reset
    let (rc_p, r_p) = run(&["config", "preview", "kill_switch", "false"]);
    assert_eq!(rc_p, 0, "{r_p:?}");
    let ops_hash = r_p["facts"]["preview"]["ops_hash"]
        .as_str()
        .unwrap()
        .to_string();

    let (rc_t, r_t) = run(&["config", "token", "--ops-hash", &ops_hash, "--risk", "R3"]);
    assert_eq!(rc_t, 0, "{r_t:?}");
    let ctok = r_t["facts"]["confirm_token"]["token"]
        .as_str()
        .unwrap()
        .to_string();

    let (rc_s, r_s) = run(&[
        "config",
        "set",
        "kill_switch",
        "false",
        "--confirm-token",
        &ctok,
    ]);
    assert_eq!(rc_s, 0, "{r_s:?}");

    let (rc_a, r_a) = run(&["config", "audit", "--limit", "10"]);
    assert_eq!(rc_a, 0, "{r_a:?}");
    assert!(r_a["facts"]["count"].as_u64().unwrap() >= 3);

    let (rc_u, r_u) = run(&["config", "undo", &mode_tx]);
    assert_eq!(rc_u, 0, "{r_u:?}");
    assert_eq!(r_u["code"], "OK");

    let (rc_g, r_g) = run(&["config", "get", "mode"]);
    assert_eq!(rc_g, 0, "{r_g:?}");
    assert_eq!(r_g["facts"]["value"], "rule");

    // Isolation check: apps/flx/ only, zero prefs.json or sibling apps
    assert!(sov_root.join("apps/flx/config.json").is_file());
    assert!(sov_root.join("apps/flx/audit.jsonl").is_file());
    assert!(!sov_root.join("prefs.json").exists());

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
