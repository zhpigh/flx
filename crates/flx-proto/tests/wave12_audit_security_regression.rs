//! Wave 12A Independent Audit Negative-Control Regression Suite (`flx-proto`):
//! - P1-1: Multi-byte UTF-8 32-byte UUIDs NEVER panic `parse_uuid`, `VlessDialer`, or `TuicDialer`.
//! - P1-2a: 96-bit AEAD nonce counter overflow fails closed (never wraps back to zero).
//! - P1-2b: `AeadChunkStream` enters sticky `Poisoned` state on payload auth failure (never panics on re-read/write).
//! - P1-2c: Mid-stream Shadowsocks AEAD auth failure immediately tears down BOTH client & upstream sockets (0 leaked FDs/tasks).
//! - P2-2: `AeadCipher::parse_ss` / `ShadowsocksDialer` strictly reject `2022-blake3-*` cipher names.

use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::sync::atomic::Ordering;
use std::time::Duration;

use flx_core::{OutboundDialer, OutboundNode, OutboundProtocol, TargetAddr};
use flx_proto::addr::{encode_socks5_addr, fill_random};
use flx_proto::aead::{
    AeadChunkStream, AeadCipher, evp_bytes_to_key, hkdf_sha1_subkey, increment_nonce_le,
};
use flx_proto::ss_aead::{ShadowsocksAeadServer, parse_ss_aead_cipher};
use flx_proto::{ShadowsocksDialer, TuicDialer, VlessDialer, global_dialer_registry, parse_uuid};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;

#[test]
fn regression_p1_1_multibyte_utf8_32byte_uuid_never_panics_vless_or_tuic() {
    let cases = [
        format!("a\u{00E9}{}", "a".repeat(29)), // exact 32 UTF-8 bytes, splits inside U+00E9 at byte 2
        "\u{1F680}".repeat(8),                  // exact 32 UTF-8 bytes (4-byte UTF-8 scalar)
        format!("{}ab", "\u{4E2D}".repeat(10)), // exact 32 UTF-8 bytes (3-byte UTF-8 scalar)
    ];
    for raw in &cases {
        assert_eq!(raw.len(), 32, "test fixture must be exactly 32 UTF-8 bytes");
        assert!(
            parse_uuid(raw).is_err(),
            "non-ASCII 32B UUID must return Err"
        );

        let vless_node = OutboundNode::new(
            "bad-utf8-vless",
            OutboundProtocol::Vless,
            "127.0.0.1",
            443,
            Some(raw.clone()),
            BTreeMap::new(),
        );
        assert!(VlessDialer.build(&vless_node).is_err());
        let ob = global_dialer_registry().build_outbound(&vless_node);
        assert_eq!(ob.protocol(), OutboundProtocol::Vless);

        let mut tuic_opts = BTreeMap::new();
        tuic_opts.insert("uuid".into(), raw.clone());
        let tuic_node = OutboundNode::new(
            "bad-utf8-tuic",
            OutboundProtocol::Tuic,
            "127.0.0.1",
            443,
            Some("pw".into()),
            tuic_opts,
        );
        assert!(TuicDialer.build(&tuic_node).is_ok());
    }
}

#[tokio::test]
async fn regression_p1_2a_aead_nonce_96bit_overflow_fails_closed_never_wraps() {
    let mut max_nonce = [0xFFu8; 12];
    let err = increment_nonce_le(&mut max_nonce).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidData);
    assert_eq!(
        max_nonce, [0xFFu8; 12],
        "overflow must NEVER wrap back to zero"
    );

    // Stream with enc_nonce = [0xFE, 0xFF, ..., 0xFF] has 1 increment left; a chunk needs 2 nonces
    // (length + payload), so encrypt_chunk must fail closed & permanently poison the stream.
    let key = [0x42u8; 32];
    let mut near_max = [0xFFu8; 12];
    near_max[0] = 0xFE;
    let (client_io, _server_io) = tokio::io::duplex(4096);
    let mut stream = AeadChunkStream::new(
        client_io,
        AeadCipher::ChaCha20Poly1305,
        &key,
        &key,
        near_max,
        [0u8; 12],
        Vec::new(),
    )
    .unwrap();

    let w1 = stream.write_all(b"overflow-chunk").await.unwrap_err();
    assert_eq!(w1.kind(), ErrorKind::InvalidData);
    let w2 = stream.write_all(b"after-poison").await.unwrap_err();
    assert_eq!(w2.kind(), ErrorKind::InvalidData);
    let mut buf = [0u8; 8];
    let r1 = stream.read(&mut buf).await.unwrap_err();
    assert_eq!(r1.kind(), ErrorKind::InvalidData);
}

#[tokio::test]
async fn regression_p1_2b_aead_stream_payload_auth_failure_poisons_never_panics_on_reread() {
    let key = [0x11u8; 32];
    let cipher = AeadCipher::Aes256Gcm;
    let (mut writer_end, reader_end) = tokio::io::duplex(4096);

    // Craft valid encrypted length (8 bytes) + tampered payload tag
    let mut nonce = [0u8; 12];
    let mut len_block = 8u16.to_be_bytes().to_vec();
    cipher.seal_in_place(&key, nonce, &mut len_block).unwrap();
    increment_nonce_le(&mut nonce).unwrap();
    let mut payload_block = b"12345678".to_vec();
    cipher
        .seal_in_place(&key, nonce, &mut payload_block)
        .unwrap();
    let last = payload_block.len() - 1;
    payload_block[last] ^= 0xFF; // corrupt Poly1305/GCM tag

    writer_end.write_all(&len_block).await.unwrap();
    writer_end.write_all(&payload_block).await.unwrap();
    writer_end.flush().await.unwrap();

    let mut aead = AeadChunkStream::new(
        reader_end,
        cipher,
        &key,
        &key,
        [0u8; 12],
        [0u8; 12],
        Vec::new(),
    )
    .unwrap();

    let mut buf = [0u8; 32];
    let e1 = aead.read(&mut buf).await.unwrap_err();
    assert_eq!(e1.kind(), ErrorKind::InvalidData);
    // Repeated poll_read & poll_write after payload auth failure MUST fail closed without panicking!
    let e2 = aead.read(&mut buf).await.unwrap_err();
    assert_eq!(e2.kind(), ErrorKind::InvalidData);
    let e3 = aead.write_all(b"still-poisoned").await.unwrap_err();
    assert_eq!(e3.kind(), ErrorKind::InvalidData);
}

#[tokio::test]
async fn regression_p1_2c_ss_lazy_midstream_auth_failure_disconnects_both_ends_immediately() {
    // Keep-alive upstream server: accepts connection and holds it open until peer closes (reports EOF via oneshot).
    let up_listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let up_addr = up_listener.local_addr().unwrap();
    let (up_closed_tx, up_closed_rx) = oneshot::channel::<()>();
    tokio::spawn(async move {
        let (mut sock, _) = up_listener.accept().await.unwrap();
        let mut buf = [0u8; 256];
        loop {
            match sock.read(&mut buf).await {
                Ok(0) | Err(_) => {
                    let _ = up_closed_tx.send(());
                    break;
                }
                Ok(_) => {}
            }
        }
    });

    let cipher = AeadCipher::ChaCha20Poly1305;
    let password = "midstream-disconnect-pw";
    let srv = ShadowsocksAeadServer::bind_with_upstream_override(
        ([127, 0, 0, 1], 0).into(),
        cipher,
        password,
        true,
        Some(up_addr),
    )
    .await
    .unwrap();

    // Perform valid initial handshake + target addr chunk so server connects to keep-alive upstream
    let mut cli = TcpStream::connect(srv.listen_addr).await.unwrap();
    let master_key = evp_bytes_to_key(password.as_bytes(), cipher.key_len());
    let mut req_salt = vec![0u8; cipher.salt_len()];
    fill_random(&mut req_salt).unwrap();
    let enc_key = hkdf_sha1_subkey(&master_key, &req_salt, cipher.key_len()).unwrap();

    let mut enc_nonce = [0u8; 12];
    let mut addr_buf = Vec::new();
    encode_socks5_addr(&TargetAddr::Socket(up_addr), &mut addr_buf).unwrap();
    let mut len_block = (addr_buf.len() as u16).to_be_bytes().to_vec();
    cipher
        .seal_in_place(&enc_key, enc_nonce, &mut len_block)
        .unwrap();
    increment_nonce_le(&mut enc_nonce).unwrap();
    cipher
        .seal_in_place(&enc_key, enc_nonce, &mut addr_buf)
        .unwrap();
    increment_nonce_le(&mut enc_nonce).unwrap();

    cli.write_all(&req_salt).await.unwrap();
    cli.write_all(&len_block).await.unwrap();
    cli.write_all(&addr_buf).await.unwrap();
    cli.flush().await.unwrap();
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert_eq!(srv.stats.streams_opened.load(Ordering::Relaxed), 1);

    // Inject mid-stream forged/tampered AEAD chunk: server MUST abort BOTH client and upstream immediately!
    cli.write_all(&[0xDEu8; 2 + 16 + 16]).await.unwrap();
    cli.flush().await.unwrap();

    tokio::time::timeout(Duration::from_millis(500), up_closed_rx)
        .await
        .expect("upstream socket must close promptly after mid-stream SS AEAD auth failure")
        .unwrap();

    let mut sink = [0u8; 16];
    let cli_read = tokio::time::timeout(Duration::from_millis(500), cli.read(&mut sink))
        .await
        .expect("client socket must close promptly after mid-stream SS AEAD auth failure");
    assert!(
        matches!(cli_read, Ok(0) | Err(_)),
        "client socket must see EOF/reset: {cli_read:?}"
    );
    assert!(srv.stats.auth_failed.load(Ordering::Relaxed) >= 1);

    srv.shutdown().await;
}

#[test]
fn regression_p2_2_ss_aead_parser_rejects_ss2022_ciphers() {
    assert_eq!(AeadCipher::parse_ss("2022-blake3-aes-128-gcm"), None);
    assert_eq!(AeadCipher::parse_ss("2022-blake3-aes-256-gcm"), None);
    assert_eq!(parse_ss_aead_cipher("2022-blake3-aes-256-gcm"), None);
    assert_eq!(
        parse_ss_aead_cipher("aes-256-gcm"),
        Some(AeadCipher::Aes256Gcm)
    );
    assert_eq!(
        parse_ss_aead_cipher("chacha20-ietf-poly1305"),
        Some(AeadCipher::ChaCha20Poly1305)
    );

    let mut opts = BTreeMap::new();
    opts.insert("cipher".into(), "2022-blake3-aes-256-gcm".into());
    let node = OutboundNode::new(
        "wrong-protocol-ss2022",
        OutboundProtocol::Shadowsocks,
        "127.0.0.1",
        8388,
        Some("pw".into()),
        opts,
    );
    assert!(
        ShadowsocksDialer.build(&node).is_err(),
        "ShadowsocksDialer must reject 2022-blake3-* cipher names"
    );
}
