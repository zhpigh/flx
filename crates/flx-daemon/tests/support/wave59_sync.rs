use std::path::PathBuf;
use std::time::Duration;

use flx_daemon::link_core::LinkCoreClient;
use flx_daemon::{
    DaemonClient, DaemonConfig, DaemonHandle, EnvelopeMacFields, RemoteSyncEnvelope,
    compute_envelope_mac_input, start_daemon,
};
use flx_i18n::ResponseCode;
use serde_json::Value;

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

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
    let now = now_ms();
    RemoteSyncEnvelope {
        topic: topic.into(),
        circle_id: "personal".into(),
        sender_peer_id: sender.into(),
        msg_id: id.into(),
        epoch,
        ciphertext_b64: b64.into(),
        ttl_sec: Some(300),
        received_at_ms: Some(now),
        expires_at_ms: Some(now.saturating_add(300_000)),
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
    let expires_at_ms = env.expires_at_ms.unwrap_or_else(|| {
        let base = env.received_at_ms.unwrap_or_else(now_ms);
        let ttl = env.ttl_sec.unwrap_or(flx_daemon::DEFAULT_SYNC_TTL_SECS);
        base.saturating_add(ttl.saturating_mul(1000))
    });
    let input = compute_envelope_mac_input(&EnvelopeMacFields {
        circle_id: &env.circle_id,
        topic: &env.topic,
        sender_peer_id: &env.sender_peer_id,
        msg_id: &env.msg_id,
        epoch: env.epoch,
        wire_seq: env.wire_seq,
        expires_at_ms,
        ciphertext_b64: &env.ciphertext_b64,
    });
    h.runtime
        .wave31
        .circles
        .read()
        .await
        .authenticate_circle_frame(sign_circle, &input)
        .unwrap()
}

pub async fn sign_env(
    h: &DaemonHandle,
    sign_circle: &str,
    mut env: RemoteSyncEnvelope,
) -> RemoteSyncEnvelope {
    env.circle_mac = Some(auth_mac(h, sign_circle, &env).await);
    env
}
