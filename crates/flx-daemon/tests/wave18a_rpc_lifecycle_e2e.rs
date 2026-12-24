//! Wave 18A-Core live UDS daemon E2E: permanent 3-form pairing, first-time human approval,
//! 3-state mesh lifecycle (`disconnect`/`reconnect`/`forget`), sovereign subscription sharing,
//! and restart persistence (`0600` `.bak`).

use std::path::PathBuf;
use std::time::Duration;

use flx_core::unseal_full_sync_bundle;
use flx_daemon::{DaemonClient, DaemonConfig, start_daemon};
use flx_i18n::ResponseCode;
use flx_mesh::PeerIdentity;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn load_vectors() -> Value {
    let p =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../contracts/rpc-contract-vectors.json");
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

fn assert_fact_keys(vectors: &Value, method: &str, facts: &Value) {
    let spec = &vectors["rpc_methods"][method];
    for k in spec["required_fact_keys"].as_array().unwrap() {
        let key = k.as_str().unwrap();
        assert!(
            facts.get(key).is_some(),
            "{method}: missing facts.{key} in {facts}"
        );
    }
}

#[tokio::test]
async fn wave18a_live_uds_pairing_three_state_sub_share_and_restart_persistence() {
    let v = load_vectors();
    let dir = std::env::temp_dir().join(format!("flx-w18a-life-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sock = dir.join("flx.sock");
    let cfg = DaemonConfig {
        socket_path: sock.clone(),
        token_file: dir.join("flx.token"),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_millis(200),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: None,
    };

    let handle = start_daemon(cfg.clone()).await.unwrap();
    let client = DaemonClient::new(&sock, handle.token.clone(), Some("en".to_string()));

    // 1. Default permanent `pair.create` (3 equivalent non-expiring forms) + `pair.inspect`
    let pc = client
        .call("pair.create", json!({ "actor_kind": "human" }))
        .await;
    assert_eq!(pc.code, ResponseCode::Ok);
    assert_eq!(pc.facts["never_expires"], json!(true));
    assert_eq!(pc.facts["expires_at"], json!(0));
    let pair_link = pc.facts["pair_link"].as_str().unwrap().to_string();
    let qr_payload = pc.facts["qr_payload"].as_str().unwrap().to_string();
    let short_code = pc.facts["short_code"].as_str().unwrap().to_string();
    assert!(short_code.starts_with("FLX-"));
    for form in [&pair_link, &qr_payload, &short_code] {
        let insp = client.call("pair.inspect", json!({ "uri": form })).await;
        assert_eq!(insp.code, ResponseCode::Ok);
        assert_eq!(insp.facts["valid"], json!(true));
        assert_eq!(insp.facts["never_expires"], json!(true));
    }

    // 2. First-time pairing -> PendingApproval -> reject & approve -> regenerate preserves trusted
    let peer_friend = PeerIdentity::from_seed(&[51u8; 32]).unwrap();
    let peer_own = PeerIdentity::from_seed(&[52u8; 32]).unwrap();
    let peer_rej = PeerIdentity::from_seed(&[53u8; 32]).unwrap();

    let req_rej = client
        .call(
            "pair.request",
            json!({
                "code": short_code,
                "peer_pubkey_hex": peer_rej.pubkey_hex(),
                "device_name": "Guest"
            }),
        )
        .await;
    assert_eq!(req_rej.code, ResponseCode::Ok);
    assert_fact_keys(&v, "pair.request", &req_rej.facts);
    let rej_id = req_rej.facts["request"]["request_id"]
        .as_str()
        .unwrap()
        .to_string();

    let pend = client
        .call("pair.pending", json!({ "actor_kind": "human" }))
        .await;
    assert_eq!(pend.code, ResponseCode::Ok);
    assert_fact_keys(&v, "pair.pending", &pend.facts);
    assert_eq!(pend.facts["count"], json!(1));

    let rejected = client
        .call(
            "pair.reject",
            json!({ "request_id": rej_id, "actor_kind": "human" }),
        )
        .await;
    assert_eq!(rejected.code, ResponseCode::Ok);
    assert_fact_keys(&v, "pair.reject", &rejected.facts);

    let req_f = client
        .call(
            "pair.request",
            json!({
                "code": qr_payload,
                "peer_pubkey_hex": peer_friend.pubkey_hex(),
                "device_name": "Friend-Mac"
            }),
        )
        .await;
    assert_eq!(req_f.code, ResponseCode::Ok);
    let app_f = client
        .call(
            "pair.approve",
            json!({
                "request_id": req_f.facts["request"]["request_id"],
                "is_own_device": false,
                "actor_kind": "human"
            }),
        )
        .await;
    assert_eq!(app_f.code, ResponseCode::Ok);
    assert_fact_keys(&v, "pair.approve", &app_f.facts);
    let friend_id = app_f.facts["peer"]["peer_id"].as_str().unwrap().to_string();

    let req_o = client
        .call(
            "pair.request",
            json!({
                "code": pair_link,
                "peer_pubkey_hex": peer_own.pubkey_hex(),
                "device_name": "My-iPad"
            }),
        )
        .await;
    let app_o = client
        .call(
            "pair.approve",
            json!({
                "request_id": req_o.facts["request"]["request_id"],
                "is_own_device": true,
                "actor_kind": "human"
            }),
        )
        .await;
    assert_eq!(app_o.code, ResponseCode::Ok);
    let own_id = app_o.facts["peer"]["peer_id"].as_str().unwrap().to_string();

    // Regenerate invalidates old short_code while preserving both trusted peers
    let regen = client
        .call("pair.regenerate", json!({ "actor_kind": "human" }))
        .await;
    assert_eq!(regen.code, ResponseCode::Ok);
    assert_fact_keys(&v, "pair.regenerate", &regen.facts);
    assert_eq!(regen.facts["trusted_peers_preserved"], json!(2));
    let new_short_code = regen.facts["short_code"].as_str().unwrap().to_string();
    assert_ne!(new_short_code, short_code);
    assert_eq!(
        client
            .call(
                "pair.request",
                json!({ "code": short_code, "peer_pubkey_hex": peer_rej.pubkey_hex() }),
            )
            .await
            .code,
        ResponseCode::Unauthorized
    );

    // 3. 3-state mesh lifecycle: disconnect -> reconnect
    let disc = client
        .call(
            "mesh.disconnect",
            json!({ "peer_id": friend_id, "actor_kind": "human" }),
        )
        .await;
    assert_eq!(disc.code, ResponseCode::Ok);
    assert_fact_keys(&v, "mesh.disconnect", &disc.facts);
    assert_eq!(disc.facts["peer"]["lifecycle_state"], json!("disconnected"));
    assert_eq!(disc.facts["peer"]["egress_allowed"], json!(false));

    let recon = client
        .call(
            "mesh.reconnect",
            json!({ "peer_id": friend_id, "actor_kind": "human" }),
        )
        .await;
    assert_eq!(recon.code, ResponseCode::Ok);
    assert_fact_keys(&v, "mesh.reconnect", &recon.facts);
    assert_eq!(recon.facts["peer"]["lifecycle_state"], json!("connected"));
    assert_eq!(recon.facts["rescan_required"], json!(false));

    // 4. Sovereign subscription sharing: real local sub, redacted summaries, nodes_only, full, revoke
    let sub_secret = "SECRET_SUB_TOK_WAVE18A_999";
    let sub_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let sub_addr = sub_listener.local_addr().unwrap();
    let sub_srv = tokio::spawn(async move {
        if let Ok((mut s, _)) = sub_listener.accept().await {
            let _ = s.read(&mut [0u8; 512]).await;
            let body =
                "vless://550e8400-e29b-41d4-a716-446655440000@198.51.100.20:443#US-Share-01\n";
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = s.write_all(resp.as_bytes()).await;
        }
    });
    handle.runtime.set_allow_loopback_sub_fetch_for_test(true);
    let sub_url = format!("http://{sub_addr}/feed?token={sub_secret}");
    let fetched = client
        .call(
            "sub.fetch",
            json!({ "url": sub_url, "group": "MyVIP", "actor_kind": "human" }),
        )
        .await;
    assert_eq!(fetched.code, ResponseCode::Ok);
    sub_srv.await.unwrap();

    let sums = client
        .call("mesh.sub_summaries", json!({ "peer_id": friend_id }))
        .await;
    assert_eq!(sums.code, ResponseCode::Ok);
    assert_fact_keys(&v, "mesh.sub_summaries", &sums.facts);
    let sums_str = serde_json::to_string(&sums.facts).unwrap();
    assert!(!sums_str.contains(sub_secret));
    assert!(!sums_str.contains("http://"));

    let sreq = client
        .call(
            "mesh.sub_sync_request",
            json!({ "peer_id": friend_id, "group": "MyVIP" }),
        )
        .await;
    assert_eq!(sreq.code, ResponseCode::Ok);
    assert_fact_keys(&v, "mesh.sub_sync_request", &sreq.facts);
    assert_eq!(sreq.facts["auto_synced"], json!(false));

    let sresp = client
        .call(
            "mesh.sub_sync_respond",
            json!({
                "request_id": sreq.facts["request"]["request_id"],
                "mode": "nodes_only",
                "actor_kind": "human"
            }),
        )
        .await;
    assert_eq!(sresp.code, ResponseCode::Ok);
    assert_fact_keys(&v, "mesh.sub_sync_respond", &sresp.facts);
    assert_eq!(sresp.facts["delivery"]["url_stripped"], json!(true));
    assert_eq!(
        sresp.facts["delivery"]["subscription_url_included"],
        json!(false)
    );
    assert!(
        !serde_json::to_string(&sresp.facts)
            .unwrap()
            .contains(sub_secret)
    );

    let own_sync = client
        .call(
            "mesh.sub_sync_request",
            json!({ "peer_id": own_id, "group": "MyVIP", "auto_sync": true }),
        )
        .await;
    assert_eq!(own_sync.code, ResponseCode::Ok);
    assert_eq!(own_sync.facts["auto_synced"], json!(true));
    let bundle = own_sync.facts["delivery"]["encrypted_sync_bundle"]
        .as_str()
        .unwrap();
    assert!(!bundle.contains(sub_secret));
    let seal_key = handle
        .runtime
        .mesh
        .read()
        .await
        .sovereign
        .derive_sub_share_seal_key();
    assert_eq!(
        unseal_full_sync_bundle(&seal_key, &own_id, "MyVIP", bundle).unwrap(),
        sub_url
    );

    let grant_id = sresp.facts["delivery"]["grant"]["grant_id"]
        .as_str()
        .unwrap()
        .to_string();
    let rev = client
        .call(
            "mesh.sub_sync_revoke",
            json!({ "grant_id": grant_id, "actor_kind": "human" }),
        )
        .await;
    assert_eq!(rev.code, ResponseCode::Ok);
    assert_fact_keys(&v, "mesh.sub_sync_revoke", &rev.facts);

    // 5. Forget peer revokes trust + subsequent reconnect returns NOT_FOUND
    let fg = client
        .call(
            "mesh.forget",
            json!({ "peer_id": friend_id, "actor_kind": "human" }),
        )
        .await;
    assert_eq!(fg.code, ResponseCode::Ok);
    assert_fact_keys(&v, "mesh.forget", &fg.facts);
    assert_eq!(
        client
            .call(
                "mesh.reconnect",
                json!({ "peer_id": friend_id, "actor_kind": "human" }),
            )
            .await
            .code,
        ResponseCode::NotFound
    );

    // 6. Restart daemon and verify permanent credential & remaining trusted own device survived!
    handle.shutdown().await;
    let handle2 = start_daemon(cfg).await.unwrap();
    let client2 = DaemonClient::new(&sock, handle2.token.clone(), Some("en".to_string()));
    let pc2 = client2
        .call("pair.create", json!({ "actor_kind": "human" }))
        .await;
    assert_eq!(pc2.facts["short_code"], json!(new_short_code));
    assert_eq!(pc2.facts["pair_epoch"], json!(2));
    let peers2 = client2.call("mesh.peers", json!({})).await;
    assert_eq!(peers2.facts["trusted_peers"].as_array().unwrap().len(), 1);
    assert_eq!(peers2.facts["trusted_peers"][0]["peer_id"], json!(own_id));

    handle2.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
