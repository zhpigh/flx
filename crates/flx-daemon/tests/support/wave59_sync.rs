use std::path::PathBuf;
use std::time::Duration;

use flx_daemon::link_core::LinkCoreClient;
use flx_daemon::{
    DaemonClient, DaemonConfig, DaemonHandle, RemoteSyncEnvelope, compute_envelope_mac_input,
    start_daemon,
};
use flx_i18n::ResponseCode;
use serde_json::Value;

pub async fn spawn_daemon(tag: &str) -> (DaemonHandle, DaemonClient, LinkCoreClient, PathBuf) {
    let dir = std::env::temp_dir().join(format!(
        "flx-w59-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let (sock, tok_file) = (dir.join("flx.sock"), dir.join("flx.token"));
    let handle = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: tok_file.clone(),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_secs(10),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();
    let tok = std::fs::read_to_string(&tok_file)
        .unwrap()
        .trim()
        .to_string();
    let client = DaemonClient::new(&sock, tok.clone(), Some("en".into()));
    let link = LinkCoreClient::new(&sock, tok, Some("en".into()));
    (handle, client, link, dir)
}

pub fn mk_env(topic: &str, sender: &str, id: &str, epoch: u64, b64: &str) -> RemoteSyncEnvelope {
    RemoteSyncEnvelope {
        topic: topic.into(),
        circle_id: "personal".into(),
        sender_peer_id: sender.into(),
        msg_id: id.into(),
        epoch,
        ciphertext_b64: b64.into(),
        ttl_sec: Some(300),
        received_at_ms: None,
        expires_at_ms: None,
        wire_seq: None,
        circle_mac: None,
    }
}

pub async fn ingest(h: &DaemonHandle, env: RemoteSyncEnvelope) -> Result<u64, ResponseCode> {
    let circles = h.runtime.wave31.circles.read().await;
    h.runtime
        .sync_pipe
        .ingest_remote_envelope(&circles, env)
        .await
        .map(|v| v.seq)
        .map_err(|e| e.code)
}

pub async fn rpc_code(c: &DaemonClient, method: &str, p: Value) -> ResponseCode {
    c.call(method, p).await.code
}

pub async fn auth_mac(h: &DaemonHandle, sign_circle: &str, env: &RemoteSyncEnvelope) -> [u8; 32] {
    let input = compute_envelope_mac_input(
        &env.circle_id,
        &env.topic,
        &env.sender_peer_id,
        &env.msg_id,
        env.epoch,
        &env.ciphertext_b64,
    );
    h.runtime
        .wave31
        .circles
        .read()
        .await
        .authenticate_circle_frame(sign_circle, &input)
        .unwrap()
}
