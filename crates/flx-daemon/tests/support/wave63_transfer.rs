#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flx_core::Actor;
use flx_daemon::link_core::{LinkCoreClient, TransferChunkParams};
use flx_daemon::{
    ChunkMacFields, DaemonClient, DaemonConfig, DaemonHandle, OfferMacFields,
    encode_standard_base64, sha256_hex, sign_chunk_mac, sign_offer_mac, start_daemon,
};
use flx_mesh::encode_hex;

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub async fn spawn_daemon(tag: &str) -> (DaemonHandle, DaemonClient, LinkCoreClient, PathBuf) {
    let dir =
        std::env::temp_dir().join(format!("flx-w63-{tag}-{}-{}", std::process::id(), now_ms()));
    let _ = fs::remove_dir_all(&dir);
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
    let client = DaemonClient::new(&sock, handle.token.clone(), Some("en".to_string()));
    let link = LinkCoreClient::new(&sock, handle.token.clone(), Some("en".to_string()));
    (handle, client, link, dir)
}

pub async fn add_peer(h: &DaemonHandle, circle_id: &str, peer_id: &str, name: &str) {
    let human = Actor::Human("owner".into());
    h.runtime
        .wave31
        .circles
        .write()
        .await
        .add_peer(circle_id, peer_id, name, &human)
        .unwrap();
}

pub async fn make_chunk_params(
    h: &DaemonHandle,
    ctx: (&str, &str, &str),
    chunk_index: u32,
    offset: u64,
    data: &[u8],
    expires_at_ms: u64,
) -> TransferChunkParams {
    let (circle_id, transfer_id, sender_peer_id) = ctx;
    let chunk_sha256 = sha256_hex(data);
    let mac = {
        let circles = h.runtime.wave31.circles.read().await;
        sign_chunk_mac(
            &circles,
            &ChunkMacFields {
                circle_id,
                transfer_id,
                sender_peer_id,
                chunk_index,
                offset,
                len: data.len() as u32,
                chunk_sha256: &chunk_sha256,
                expires_at_ms,
            },
        )
        .unwrap()
    };
    TransferChunkParams {
        transfer_id: transfer_id.to_string(),
        chunk_index,
        offset,
        data_b64: encode_standard_base64(data),
        chunk_sha256,
        circle_mac: encode_hex(&mac),
        sender_peer_id: Some(sender_peer_id.to_string()),
        expires_at_ms: Some(expires_at_ms),
    }
}

pub async fn sign_offer_hex(h: &DaemonHandle, fields: &OfferMacFields<'_>) -> String {
    let circles = h.runtime.wave31.circles.read().await;
    encode_hex(&sign_offer_mac(&circles, fields).unwrap())
}

pub fn has_part_files(dir: &Path) -> bool {
    fs::read_dir(dir)
        .unwrap()
        .filter_map(Result::ok)
        .any(|e| e.file_name().to_string_lossy().starts_with(".flx-part."))
}
