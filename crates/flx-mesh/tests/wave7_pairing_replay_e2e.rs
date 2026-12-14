use std::io::ErrorKind;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use flx_mesh::{
    LocalMeshRelay, MeshNetworkConfig, MeshRelayClient, PairingError, PeerIdentity,
    RelayTokenRegistry, ReplayError, ReplayWindow, ReplayWindowTable, create_pairing_uri,
    derive_wire_auth, parse_pairing_uri,
};

#[test]
fn pairing_uri_lifecycle_validation_and_zero_plaintext_registry() {
    let id = PeerIdentity::from_seed(&[42u8; 32]).unwrap();
    let now = 1_800_000_000u64;
    let created = create_pairing_uri("https://relay.flx.example:443/ws", &id, 300, now).unwrap();
    assert!(created.uri.starts_with("flx://pair?relay="));
    assert_eq!(created.token_fingerprint_hex.len(), 64);
    assert_eq!(created.routing_tag_hex.len(), 16);
    assert!(format!("{created:?}").contains("<redacted>"));

    // Extract raw token parameter to prove it NEVER appears in ParsedPairing JSON or registry
    let raw_token_param = created
        .uri
        .split('&')
        .find_map(|kv| kv.strip_prefix("token="))
        .unwrap()
        .to_string();
    let raw_token_bytes = URL_SAFE_NO_PAD.decode(raw_token_param.as_bytes()).unwrap();
    assert!(raw_token_param.len() >= 40);

    let parsed = parse_pairing_uri(&created.uri, now + 10).unwrap();
    assert_eq!(parsed.relay_url, "https://relay.flx.example:443/ws");
    assert_eq!(parsed.pubkey_hex, id.pubkey_hex());
    assert_eq!(parsed.token_fingerprint, created.token_fingerprint);
    assert_eq!(parsed.server_verifier, created.server_verifier);
    assert_eq!(parsed.routing_tag, created.routing_tag);
    assert_eq!(parsed.expires_at, now + 300);
    // Domain separation: display fingerprint != wire_auth != server_verifier
    let wire_auth = derive_wire_auth(&raw_token_bytes);
    assert_ne!(parsed.token_fingerprint, wire_auth);
    assert_ne!(parsed.token_fingerprint, parsed.server_verifier);
    assert_ne!(wire_auth, parsed.server_verifier);
    let serialized = serde_json::to_string(&parsed).unwrap();
    assert!(
        !serialized.contains(&raw_token_param),
        "plaintext token must never be retained or serialized"
    );

    // One-time consumption in RelayTokenRegistry (rejects display fingerprint & server_verifier!)
    let mut reg = RelayTokenRegistry::default();
    reg.register(&parsed);
    assert_eq!(reg.len(), 1);
    assert!(
        reg.consume_wire_auth(&parsed.token_fingerprint, now + 20)
            .is_none()
    );
    assert!(
        reg.consume_wire_auth(&parsed.server_verifier, now + 20)
            .is_none()
    );
    let rec = reg.consume_wire_auth(&wire_auth, now + 20).unwrap();
    assert_eq!(rec.routing_tag, parsed.routing_tag);
    assert!(reg.consume_wire_auth(&wire_auth, now + 21).is_none());

    // Negative controls: expired, weak token, bad pubkey, CRLF/illegal relay URL, bad scheme, dup param
    assert_eq!(
        parse_pairing_uri(&created.uri, now + 300),
        Err(PairingError::Expired {
            exp: now + 300,
            now: now + 300
        })
    );
    assert_eq!(
        create_pairing_uri("javascript:alert(1)", &id, 60, now),
        Err(PairingError::InvalidRelayUrl)
    );
    assert_eq!(
        create_pairing_uri("https://relay.example\r\nX-Inject: 1", &id, 60, now),
        Err(PairingError::InvalidRelayUrl)
    );
    let short_tok = format!(
        "flx://pair?relay=https%3A%2F%2Fr.example&token=c2hvcnQ&pub={}&exp={}",
        id.pubkey_hex(),
        now + 60
    );
    assert_eq!(
        parse_pairing_uri(&short_tok, now),
        Err(PairingError::InvalidToken)
    );
    let bad_pub = format!(
        "flx://pair?relay=https%3A%2F%2Fr.example&token={raw_token_param}&pub=deadbeef&exp={}",
        now + 60
    );
    assert_eq!(
        parse_pairing_uri(&bad_pub, now),
        Err(PairingError::InvalidPublicKey)
    );
    let dup = format!("{}&exp={}", created.uri, now + 600);
    assert_eq!(
        parse_pairing_uri(&dup, now),
        Err(PairingError::DuplicateParam("exp"))
    );
    assert_eq!(
        parse_pairing_uri("http://pair?relay=https://r.example", now),
        Err(PairingError::InvalidScheme)
    );
}

#[tokio::test]
async fn replay_window_64_frame_unit_and_wire_aead_negative_controls() {
    // 1. Unit tests covering exact replay, stale out-of-window, and legal in-window reordering
    let mut win = ReplayWindow::new();
    assert_eq!(win.check_and_accept(0), Err(ReplayError::ZeroSequence));
    assert_eq!(win.check_and_accept(5), Ok(()));
    assert_eq!(win.check_and_accept(4), Ok(())); // in-window reorder accepted
    assert_eq!(
        win.check_and_accept(4),
        Err(ReplayError::ReplayDetected { seq: 4 })
    );
    assert_eq!(
        win.check_and_accept(5),
        Err(ReplayError::ReplayDetected { seq: 5 })
    );
    assert_eq!(win.check_and_accept(64), Ok(()));
    assert_eq!(win.check_and_accept(1), Ok(())); // exact lower edge: 64 - 1 = 63 < 64
    assert_eq!(
        win.check_and_accept(1),
        Err(ReplayError::ReplayDetected { seq: 1 })
    );
    assert_eq!(win.check_and_accept(65), Ok(()));
    assert_eq!(
        win.check_and_accept(1),
        Err(ReplayError::OutOfWindow { seq: 1, floor: 2 })
    );
    assert_eq!(win.check_and_accept(2), Ok(()));

    // 2. Real wire-level AEAD replay, out-of-order, out-of-window & forged-packet non-poisoning test
    let relay = LocalMeshRelay::start_loopback().await.unwrap();
    let net_key = MeshNetworkConfig::zero_account("replay-e2e", "secret").derive_network_key();
    let (tag_a, tag_b) = (*b"sender01", *b"recvr001");
    let mut sender = MeshRelayClient::connect(relay.listen_addr, tag_a, net_key)
        .await
        .unwrap();
    let mut receiver = MeshRelayClient::connect(relay.listen_addr, tag_b, net_key)
        .await
        .unwrap();
    receiver.ping(Duration::from_secs(1)).await.unwrap();

    let mut sealed = Vec::new();
    for i in 1..=70u64 {
        let (seq, wire) = sender
            .seal_data_wire(tag_b, format!("frame-{i}").as_bytes())
            .unwrap();
        assert_eq!(seq, i);
        sealed.push(wire);
    }

    // Legal mild reorder: seq 5 before seq 4 -> both decrypt cleanly
    sender.send_raw_wire(&sealed[4]).await.unwrap();
    sender.send_raw_wire(&sealed[3]).await.unwrap();
    assert_eq!(
        receiver
            .recv_encrypted(Duration::from_secs(2))
            .await
            .unwrap()
            .1,
        b"frame-5"
    );
    assert_eq!(
        receiver
            .recv_encrypted(Duration::from_secs(2))
            .await
            .unwrap()
            .1,
        b"frame-4"
    );

    // Replay seq 4 -> MUST reject!
    sender.send_raw_wire(&sealed[3]).await.unwrap();
    let err = receiver
        .recv_encrypted(Duration::from_secs(2))
        .await
        .unwrap_err();
    assert_eq!(err.kind(), ErrorKind::PermissionDenied);

    // Advance window to seq 70, then inject stale seq 2 (older than 70 - 63 = 7) -> MUST reject!
    sender.send_raw_wire(&sealed[69]).await.unwrap();
    assert_eq!(
        receiver
            .recv_encrypted(Duration::from_secs(2))
            .await
            .unwrap()
            .1,
        b"frame-70"
    );
    sender.send_raw_wire(&sealed[1]).await.unwrap();
    let stale_err = receiver
        .recv_encrypted(Duration::from_secs(2))
        .await
        .unwrap_err();
    assert_eq!(stale_err.kind(), ErrorKind::PermissionDenied);

    // Forged ciphertext with tampered payload & high seq MUST fail AEAD without poisoning window
    let mut forged = sender.seal_data_wire(tag_b, b"tampered").unwrap().1;
    let last = forged.len() - 1;
    forged[last] ^= 0xFF;
    sender.send_raw_wire(&forged).await.unwrap();
    assert_eq!(
        receiver
            .recv_encrypted(Duration::from_secs(2))
            .await
            .unwrap_err()
            .kind(),
        ErrorKind::PermissionDenied
    );
    // Legitimate next frame still decrypts cleanly
    sender
        .send_encrypted(tag_b, b"frame-after-forged")
        .await
        .unwrap();
    assert_eq!(
        receiver
            .recv_encrypted(Duration::from_secs(2))
            .await
            .unwrap()
            .1,
        b"frame-after-forged"
    );
    relay.shutdown();

    // 3. P2-2: ReplayWindowTable LRU eviction never wipes active peers' replay windows
    let mut table = ReplayWindowTable::new(3);
    let (ka, kb, kc, kd) = (
        (*b"peerA001", [1u8; 4]),
        (*b"peerB001", [2u8; 4]),
        (*b"peerC001", [3u8; 4]),
        (*b"peerD001", [4u8; 4]),
    );
    table.commit(ka, 10);
    table.commit(kb, 1);
    table.commit(kc, 1);
    table.commit(ka, 11); // refreshes peerA so peerB is now LRU
    table.commit(kd, 1); // evicts ONLY peerB
    assert_eq!(table.len(), 3);
    assert_eq!(
        table.check(ka, 10),
        Err(ReplayError::ReplayDetected { seq: 10 })
    );
    assert_eq!(
        table.check(kc, 1),
        Err(ReplayError::ReplayDetected { seq: 1 })
    );
    assert_eq!(table.check(kb, 1), Ok(())); // evicted LRU peerB
}
