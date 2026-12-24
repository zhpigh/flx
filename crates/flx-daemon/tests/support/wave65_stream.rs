//! Shared zero-mock daemon/UDS harness helpers for Wave 65 `sovereign.stream.v1` E2E tests.

#![allow(dead_code)]

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flx_core::Actor;
use flx_daemon::link_core::LinkCoreClient;
use flx_daemon::{
    DaemonClient, DaemonConfig, DaemonHandle, StreamFrameMacFields, sign_stream_frame_mac,
    start_daemon,
};
use flx_mesh::encode_hex;

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

pub async fn spawn_daemon(tag: &str) -> (DaemonHandle, DaemonClient, LinkCoreClient, PathBuf) {
    let dir = std::env::temp_dir().join(format!(
        "flx-w65-{tag}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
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
    let token = fs::read_to_string(&tok).unwrap().trim().to_string();
    let client = DaemonClient::new(&sock, token.clone(), Some("en-US".into()));
    let link = LinkCoreClient::new(&sock, token, Some("en-US".into()));
    (handle, client, link, dir)
}

pub async fn add_peer(h: &DaemonHandle, circle: &str, peer_id: &str, name: &str) {
    let owner = Actor::Human("owner".into());
    h.runtime
        .wave31
        .circles
        .write()
        .await
        .add_peer(circle, peer_id, name, &owner)
        .unwrap();
}

pub async fn sign_frame_hex(h: &DaemonHandle, fields: &StreamFrameMacFields<'_>) -> String {
    let circles = h.runtime.wave31.circles.read().await;
    let mac = sign_stream_frame_mac(&circles, fields).unwrap();
    encode_hex(&mac)
}
