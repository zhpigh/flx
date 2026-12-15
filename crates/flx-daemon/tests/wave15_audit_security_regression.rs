//! Wave 15A Independent Security Audit Negative-Control Regression Suite (`flx-daemon`):
//! - P1-1 (L-014): Manual redacted `Debug` on `WebShareCreated` & `WebShareState` / `WebShareHandle`.
//! - P1-3: Unauthenticated `GET /` cannot bypass idle self-destruct; concurrent PIN brute-force
//!   locked strictly at 5 attempts; header/JSON quote injection blocked; aborted upload cleans up
//!   `.flxpart` AND destroys listener immediately.
//! - P2-1 / P2-2 / P2-4 / P2-5: `u32::try_from` chunk_size guard, duplicate offer under write lock,
//!   clamped `idle_timeout_secs` on `dry_run`, and loopback-only default with explicit `transport_security`.

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use flx_daemon::web_share_ui::sanitize_content_disposition_filename;
use flx_daemon::{
    DaemonClient, DaemonConfig, DaemonHandle, MAX_WEB_SHARE_IDLE_SECS, MAX_WEB_SHARE_PIN_ATTEMPTS,
    WebShareHandle, WebShareMode, start_daemon,
};
use flx_i18n::ResponseCode;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

async fn spawn_daemon(tag: &str) -> (PathBuf, PathBuf, DaemonHandle, DaemonClient) {
    let dir = std::env::temp_dir().join(format!("flx-w15a-audit-d-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let sandbox = dir.join("transfers");
    fs::create_dir_all(&sandbox).unwrap();
    let sock = dir.join("flx.sock");
    let handle = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: dir.join("flx.token"),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_secs(5),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();
    let client = DaemonClient::new(&sock, handle.token.clone(), Some("en".to_string()));
    (dir, sandbox, handle, client)
}

async fn http_raw(addr: &str, req: &[u8]) -> Option<(String, Vec<u8>)> {
    let mut stream = TcpStream::connect(addr).await.ok()?;
    stream.write_all(req).await.ok()?;
    stream.flush().await.ok()?;
    let mut resp = Vec::new();
    stream.read_to_end(&mut resp).await.ok()?;
    let split = resp.windows(4).position(|w| w == b"\r\n\r\n")?;
    Some((
        String::from_utf8_lossy(&resp[..split]).to_string(),
        resp[split + 4..].to_vec(),
    ))
}

#[tokio::test]
async fn p1_1_l014_web_share_debug_redacts_pin_and_verifier() {
    let dir = std::env::temp_dir().join(format!("flx-w15a-p11-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("f.bin"), b"secret-file").unwrap();

    let (mut handle, created) = WebShareHandle::start(
        dir.clone(),
        WebShareMode::Download,
        Some("f.bin".to_string()),
        60,
        false,
    )
    .await
    .unwrap();

    let created_dbg = format!("{created:?}");
    let handle_dbg = format!("{handle:?}");
    assert!(
        !created_dbg.contains(created.pin.as_str()),
        "P1-1: WebShareCreated Debug leaked plaintext PIN: {created_dbg}"
    );
    assert!(created_dbg.contains("[REDACTED]"));
    assert!(!handle_dbg.contains(created.pin.as_str()));
    assert!(
        handle_dbg.contains("pin_verifier: \"[REDACTED]\""),
        "P1-1: WebShareState Debug must redact pin_verifier: {handle_dbg}"
    );

    handle.stop("test_done").await;
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn p1_3_web_share_unauth_idle_concurrent_pin_race_injection_and_abort_cleanup() {
    let (dir, sandbox, handle, client) = spawn_daemon("p1-3").await;
    fs::write(sandbox.join("item.bin"), b"payload-data").unwrap();

    // 1. Unauthenticated GET / spam MUST NOT extend the 1s idle self-destruct deadline.
    let s1 = client
        .call(
            "transfer.web_share",
            json!({
                "action": "start",
                "mode": "download",
                "rel_path": "item.bin",
                "idle_timeout_secs": 1,
                "actor_kind": "human"
            }),
        )
        .await;
    let addr1 = s1.facts["listen_addr"].as_str().unwrap().to_string();
    for _ in 0..5 {
        let _ = http_raw(&addr1, b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n").await;
        tokio::time::sleep(Duration::from_millis(280)).await;
    }
    assert!(
        TcpStream::connect(&addr1).await.is_err(),
        "unauthenticated GET / must never keep Web Share alive past idle timeout"
    );
    let st1 = client.call("transfer.status", json!({})).await;
    assert_eq!(
        st1.facts["web_share"]["destroy_reason"],
        json!("idle_timeout")
    );

    // 2. Concurrent PIN race: 3 sequential + 4 simultaneous wrong-PIN requests (within
    //    MAX_WEB_SHARE_CONNS_PER_IP=4) MUST cap strictly at 5 attempts (never 6 or 7)!
    let s2 = client
        .call(
            "transfer.web_share",
            json!({
                "action": "start",
                "mode": "download",
                "rel_path": "item.bin",
                "idle_timeout_secs": 60,
                "actor_kind": "human"
            }),
        )
        .await;
    let addr2 = s2.facts["listen_addr"].as_str().unwrap().to_string();
    let pin2 = s2.facts["pin"].as_str().unwrap().to_string();
    let bad_pin = if pin2 == "000000" { "999999" } else { "000000" };
    let bad_req =
        format!("GET /download HTTP/1.1\r\nHost: localhost\r\nX-Flx-Pin: {bad_pin}\r\n\r\n");
    for _ in 0..3 {
        let (h, _) = http_raw(&addr2, bad_req.as_bytes()).await.unwrap();
        assert!(h.starts_with("HTTP/1.1 403 Forbidden"));
    }
    let mut futs = Vec::new();
    for _ in 0..4 {
        let a = addr2.clone();
        let req = bad_req.clone();
        futs.push(tokio::spawn(
            async move { http_raw(&a, req.as_bytes()).await },
        ));
    }
    for f in futs {
        let _ = f.await;
    }
    tokio::time::sleep(Duration::from_millis(80)).await;
    let st2 = client.call("transfer.status", json!({})).await;
    assert_eq!(st2.facts["web_share"]["active"], json!(false));
    assert_eq!(
        st2.facts["web_share"]["failed_pin_attempts"]
            .as_u64()
            .unwrap(),
        MAX_WEB_SHARE_PIN_ATTEMPTS as u64,
        "concurrent PIN race exceeded MAX_WEB_SHARE_PIN_ATTEMPTS"
    );
    assert!(TcpStream::connect(&addr2).await.is_err());

    // 3. Header/JSON quote injection rejected + Content-Disposition sanitizer check.
    assert_eq!(
        sanitize_content_disposition_filename("bad\"; filename=\"evil.exe\r\nX: 1"),
        "bad filename=evil.exeX: 1"
    );
    let s3 = client
        .call(
            "transfer.web_share",
            json!({ "action": "start", "mode": "upload", "actor_kind": "human" }),
        )
        .await;
    let addr3 = s3.facts["listen_addr"].as_str().unwrap().to_string();
    let pin3 = s3.facts["pin"].as_str().unwrap().to_string();
    let inj_req = format!(
        "POST /upload HTTP/1.1\r\nHost: localhost\r\nX-Flx-Pin: {pin3}\r\nX-Flx-Filename: a\",\"injected\":true,\"b.txt\r\nContent-Length: 3\r\n\r\nabc"
    );
    let (h_inj, _) = http_raw(&addr3, inj_req.as_bytes()).await.unwrap();
    assert!(h_inj.starts_with("HTTP/1.1 400 Bad Request"));

    // 4. Truncated upload cleans up `.flxpart` via RAII AND destroys listener immediately!
    let mut trunc = TcpStream::connect(&addr3).await.unwrap();
    let trunc_req = format!(
        "POST /upload HTTP/1.1\r\nHost: localhost\r\nX-Flx-Pin: {pin3}\r\nX-Flx-Filename: partial.bin\r\nContent-Length: 4096\r\n\r\n0123456789"
    );
    trunc.write_all(trunc_req.as_bytes()).await.unwrap();
    trunc.flush().await.unwrap();
    drop(trunc);

    tokio::time::sleep(Duration::from_millis(80)).await;
    assert!(
        TcpStream::connect(&addr3).await.is_err(),
        "aborted upload must immediately destroy single-use Web Share port"
    );
    let st3 = client.call("transfer.status", json!({})).await;
    assert_eq!(
        st3.facts["web_share"]["destroy_reason"],
        json!("transfer_aborted")
    );
    let leftovers: Vec<_> = fs::read_dir(&sandbox)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().ends_with(".flxpart"))
        .collect();
    assert!(
        leftovers.is_empty(),
        "aborted upload leaked .flxpart: {leftovers:?}"
    );

    handle.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn p2_1_p2_2_p2_4_p2_5_daemon_transfer_hardening() {
    let (dir, sandbox, handle, client) = spawn_daemon("p2").await;
    fs::write(sandbox.join("f.bin"), b"hello-p2").unwrap();

    // P2-1: u64 -> u32 truncation (2^32 + 2 MiB = 4297064448) MUST be rejected!
    let trunc_csize = client
        .call(
            "transfer.offer",
            json!({
                "rel_path": "f.bin",
                "chunk_size_bytes": 4_297_064_448u64,
                "actor_kind": "human"
            }),
        )
        .await;
    assert_eq!(trunc_csize.code, ResponseCode::InvalidArgument);
    let bad_type = client
        .call(
            "transfer.offer",
            json!({
                "rel_path": "f.bin",
                "chunk_size_bytes": "2097152",
                "actor_kind": "human"
            }),
        )
        .await;
    assert_eq!(bad_type.code, ResponseCode::InvalidArgument);

    // P2-2: Duplicate transfer_id rejected atomically under write lock.
    let ok1 = client
        .call(
            "transfer.offer",
            json!({ "rel_path": "f.bin", "transfer_id": "p2-dup-0001", "actor_kind": "human" }),
        )
        .await;
    assert_eq!(ok1.code, ResponseCode::Ok);
    let dup = client
        .call(
            "transfer.offer",
            json!({ "rel_path": "f.bin", "transfer_id": "p2-dup-0001", "actor_kind": "human" }),
        )
        .await;
    assert_eq!(dup.code, ResponseCode::InvalidArgument);

    // P2-4 & P2-5: dry_run clamps idle_timeout_secs identically and reports loopback transport_security.
    let dry = client
        .call(
            "transfer.web_share",
            json!({
                "action": "start",
                "mode": "download",
                "rel_path": "f.bin",
                "idle_timeout_secs": 9999,
                "dry_run": true,
                "actor_kind": "human"
            }),
        )
        .await;
    assert_eq!(dry.code, ResponseCode::Ok);
    assert_eq!(
        dry.facts["idle_timeout_secs"],
        json!(MAX_WEB_SHARE_IDLE_SECS)
    );
    assert_eq!(dry.facts["transport_security"], json!("loopback_cleartext"));

    handle.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}
