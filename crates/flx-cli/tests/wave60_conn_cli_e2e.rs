//! Wave 60 zero-mock CLI E2E tests for `flxctl conn` and `flxctl roam` / `flxctl network`.

use std::process::Command;
use std::time::Duration;

use flx_daemon::{ConnOpenSpec, DaemonConfig, start_daemon};
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn flxctl_conn_and_roam_cli_end_to_end() {
    let echo_listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let echo_addr = echo_listener.local_addr().unwrap();
    let echo_task = tokio::spawn(async move {
        while let Ok((mut s, _)) = echo_listener.accept().await {
            tokio::spawn(async move {
                let mut buf = [0u8; 256];
                while let Ok(n) = s.read(&mut buf).await {
                    if n == 0 || s.write_all(&buf[..n]).await.is_err() {
                        break;
                    }
                }
            });
        }
    });

    let dir = std::env::temp_dir().join(format!(
        "flx-w60-cli-{}-{}",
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
        confirm_window: Duration::from_secs(10),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();
    handle.runtime.tunnels.set_allow_loopback_for_test(true);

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

    // 1. Open real tunnel + push live bytes.
    let target = format!("127.0.0.1:{}", echo_addr.port());
    let (rc_open, r_open) = run(&[
        "tunnel", "open", "--target", &target, "--ttl", "60", "--via", "direct", "--app", "mgo",
    ]);
    assert_eq!(rc_open, 0, "{r_open:?}");
    let listen = r_open["facts"]["listen_addr"].as_str().unwrap().to_string();

    let mut conn = TcpStream::connect(&listen).await.unwrap();
    conn.write_all(b"flx-wave60-cli").await.unwrap();
    let mut reply = [0u8; 14];
    conn.read_exact(&mut reply).await.unwrap();
    assert_eq!(&reply, b"flx-wave60-cli");

    // 2. flxctl conn list & stats.
    let (rc_list, r_list) = run(&["conn", "list", "--state", "active", "--outbound", "direct"]);
    assert_eq!(rc_list, 0, "{r_list:?}");
    assert_eq!(r_list["code"], "OK");
    assert_eq!(r_list["facts"]["count"], 1);
    let conn_id = r_list["facts"]["connections"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let (rc_stats, r_stats) = run(&["conn", "stats"]);
    assert_eq!(rc_stats, 0, "{r_stats:?}");
    assert_eq!(r_stats["facts"]["active_count"], 1);
    assert_eq!(r_stats["facts"]["by_outbound"]["direct"]["active_count"], 1);

    // 3. flxctl conn close -> aborts real TCP stream & moves to closed history.
    let (rc_close, r_close) = run(&["conn", "close", "--id", &conn_id]);
    assert_eq!(rc_close, 0, "{r_close:?}");
    assert_eq!(r_close["facts"]["closed"], true);
    let mut eof_buf = [0u8; 4];
    let eof = tokio::time::timeout(Duration::from_secs(2), conn.read(&mut eof_buf))
        .await
        .expect("stream must close after flxctl conn close");
    assert!(matches!(eof, Ok(0) | Err(_)));

    let (rc_hist, r_hist) = run(&["conn", "list", "--state", "closed"]);
    assert_eq!(rc_hist, 0, "{r_hist:?}");
    assert_eq!(r_hist["facts"]["count"], 1);

    // 4. flxctl conn close-all.
    let g_extra = handle
        .runtime
        .conn_tracker
        .try_register(ConnOpenSpec {
            network: "tcp".into(),
            host: "cli.example.com".into(),
            port: 443,
            rule_type: "DOMAIN-SUFFIX".into(),
            rule_payload: "example.com".into(),
            group: None,
            outbound: "node-jp".into(),
            circle_id: None,
        })
        .unwrap();
    let (rc_all, r_all) = run(&["conn", "close-all", "--outbound", "node-jp"]);
    assert_eq!(rc_all, 0, "{r_all:?}");
    assert_eq!(r_all["facts"]["closed_count"], 1);
    assert!(g_extra.is_cancelled());
    drop(g_extra);

    // 5. flxctl roam & roam status & network status.
    let (rc_roam, r_roam) = run(&["roam", "--reason", "manual", "--probe-timeout-ms", "1200"]);
    assert_eq!(rc_roam, 0, "{r_roam:?}");
    assert_eq!(r_roam["code"], "OK");
    assert_eq!(r_roam["facts"]["roam_count"], 1);

    let (rc_rst, r_rst) = run(&["roam", "status"]);
    assert_eq!(rc_rst, 0, "{r_rst:?}");
    assert_eq!(r_rst["facts"]["roam_count"], 1);
    assert_eq!(r_rst["facts"]["last_reason"], "manual");

    let (rc_nst, r_nst) = run(&["network", "status"]);
    assert_eq!(rc_nst, 0, "{r_nst:?}");
    assert_eq!(r_nst["facts"]["roam_count"], 1);

    handle.shutdown().await;
    echo_task.abort();
    let _ = std::fs::remove_dir_all(&dir);
}
