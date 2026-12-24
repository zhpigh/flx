//! Wave 55 zero-mock CLI E2E test for `flxctl tunnel open|list|close` against a live UDS daemon.

use std::process::Command;
use std::time::Duration;

use flx_daemon::{DaemonConfig, start_daemon};
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn flxctl_tunnel_cli_end_to_end() {
    let echo_listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let echo_addr = echo_listener.local_addr().unwrap();
    let echo_task = tokio::spawn(async move {
        if let Ok((mut s, _)) = echo_listener.accept().await {
            let mut buf = [0u8; 256];
            if let Ok(n) = s.read(&mut buf).await
                && n > 0
            {
                let _ = s.write_all(&buf[..n]).await;
            }
        }
    });

    let dir = std::env::temp_dir().join(format!(
        "flx-w55-cli-{}-{}",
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

    let target = format!("127.0.0.1:{}", echo_addr.port());
    let (rc1, r1) = run(&[
        "tunnel", "open", "--target", &target, "--ttl", "60", "--via", "direct", "--app", "mgo",
    ]);
    assert_eq!(rc1, 0, "{r1:?}");
    assert_eq!(r1["code"], "OK");
    let tid = r1["facts"]["tunnel_id"].as_str().unwrap().to_string();
    let listen = r1["facts"]["listen_addr"].as_str().unwrap().to_string();

    // Real TCP roundtrip through CLI-opened tunnel.
    let mut conn = TcpStream::connect(&listen).await.unwrap();
    conn.write_all(b"flx-wave55-ping").await.unwrap();
    let mut reply = [0u8; 15];
    conn.read_exact(&mut reply).await.unwrap();
    assert_eq!(&reply, b"flx-wave55-ping");
    drop(conn);

    // List & verify bytes counted.
    let (rc2, r2) = run(&["tunnel", "list"]);
    assert_eq!(rc2, 0, "{r2:?}");
    assert_eq!(r2["facts"]["count"], 1);
    assert_eq!(r2["facts"]["tunnels"][0]["owner_app"], "mgo");
    assert!(r2["facts"]["tunnels"][0]["bytes_tx"].as_u64().unwrap() >= 15);
    assert!(r2["facts"]["tunnels"][0]["bytes_rx"].as_u64().unwrap() >= 15);

    // Close & verify empty.
    let (rc3, r3) = run(&["tunnel", "close", "--id", &tid]);
    assert_eq!(rc3, 0, "{r3:?}");
    assert_eq!(r3["facts"]["closed"], true);

    let (rc4, r4) = run(&["tunnel", "list"]);
    assert_eq!(rc4, 0, "{r4:?}");
    assert_eq!(r4["facts"]["count"], 0);

    handle.shutdown().await;
    echo_task.abort();
    let _ = std::fs::remove_dir_all(&dir);
}
