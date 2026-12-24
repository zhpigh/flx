//! Wave 39 zero-mock CLI E2E test for `flxctl route ladder-status` against a live daemon.

use std::process::Command;
use std::time::{Duration, Instant};

use flx_core::{LadderFailureSignal, ProtocolTier};
use flx_daemon::{DaemonConfig, start_daemon};
use serde_json::Value;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn flxctl_route_ladder_status_reads_live_demotion_and_enforces_strict_trim() {
    let dir = std::env::temp_dir().join(format!(
        "flx-w39-cli-{}-{}",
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

    // 1. Seed Sing-box JSON nodes via `flxctl import`
    let sb_path = dir.join("singbox.json");
    std::fs::write(
        &sb_path,
        r#"{
            "outbounds": [
                { "type": "hysteria2", "tag": "CLI-Hy2", "server": "198.51.100.10", "server_port": 443, "password": "pw" },
                { "type": "vless", "tag": "CLI-Reality", "server": "198.51.100.11", "server_port": 443, "uuid": "550e8400-e29b-41d4-a716-446655440000", "tls": { "enabled": true, "reality": { "enabled": true, "public_key": "PK" } } }
            ]
        }"#,
    )
    .unwrap();
    let (rc_imp, imp_env) = run(&["import", sb_path.to_str().unwrap()]);
    assert_eq!(rc_imp, 0, "{imp_env:?}");
    assert_eq!(imp_env["facts"]["format"], "singbox_json");

    // 2. Healthy `flxctl route ladder-status --json`
    let (rc0, st0) = run(&["route", "ladder-status"]);
    assert_eq!(rc0, 0, "{st0:?}");
    assert_eq!(st0["code"], "OK");
    assert_eq!(
        st0["facts"]["ladder"]["active_tier"],
        "quic_high_throughput"
    );
    assert_eq!(st0["facts"]["ladder"]["selected_node"], "CLI-Hy2");

    // 3. Trigger QuicBlocked -> `flxctl route ladder-status` reflects smooth Reality downgrade
    handle.runtime.protocol_ladder.record_signal_at(
        "global",
        ProtocolTier::QuicHighThroughput,
        LadderFailureSignal::QuicBlocked,
        Instant::now(),
    );
    let (rc1, st1) = run(&["route", "ladder-status", "--scope", "global"]);
    assert_eq!(rc1, 0, "{st1:?}");
    assert_eq!(st1["facts"]["ladder"]["active_tier"], "stealth_tcp_utls");
    assert_eq!(st1["facts"]["ladder"]["degraded"], true);
    assert_eq!(
        st1["facts"]["ladder"]["last_demotion_reason"],
        "quic_blocked"
    );
    assert_eq!(st1["facts"]["ladder"]["selected_node"], "CLI-Reality");

    // 4. Negative control: untrimmed `--scope " global "` rejected by daemon strict trim guard
    let (rc_bad, st_bad) = run(&["route", "ladder-status", "--scope", " global "]);
    assert_eq!(rc_bad, 2, "{st_bad:?}");
    assert_eq!(st_bad["code"], "INVALID_ARGUMENT");

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
