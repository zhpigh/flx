use std::collections::HashMap;
use std::io::{Cursor, ErrorKind};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use flx_proto::addr::encode_quic_varint;
use flx_proto::hysteria2::{HY2_MAX_ADDR_LEN, HY2_MAX_PENDING_FRAGMENTS};
use flx_proto::transport::{
    MAX_WS_FRAME_PAYLOAD, TlsConfig, WsStream, accept_http_upgrade, build_tls_client_config,
};
use flx_proto::vmess::{create_auth_id, vmess_cmd_key, vmess_kdf};
use flx_proto::{
    CompactGeoDb, EwmaConfig, EwmaFailoverGroup, EwmaGroupSnapshot, Hysteria2UdpPacket,
    LocalDnsServer, UdpFragmentReassembler, WireGuardPeer, build_test_ipv4_packet,
    generate_wg_keypair, open_vmess_aead_request, parse_uuid,
};
use ring::aead::{AES_128_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use rustls::pki_types::ServerName;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpStream, UdpSocket};
use tokio_rustls::TlsConnector;

fn fnv1a_32(data: &[u8]) -> u32 {
    let mut hash = 0x811C_9DC5u32;
    for &b in data {
        hash ^= u32::from(b);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}

/// Helper to seal an arbitrary plaintext VMess header (with valid AuthID, AEAD tags, and FNV1a)
/// so we can test truncated IPv4 / Domain / IPv6 address decoders directly.
fn craft_vmess_wire(uuid: &[u8; 16], mut plain_body: Vec<u8>) -> Vec<u8> {
    let fnv = fnv1a_32(&plain_body);
    plain_body.extend_from_slice(&fnv.to_be_bytes());
    let cmd_key = vmess_cmd_key(uuid);
    let auth_id = create_auth_id(&cmd_key, 1_765_000_000).unwrap();
    let conn_nonce = [0x11u8; 8];

    let seal = |key: &[u8], iv: &[u8], buf: &mut Vec<u8>| {
        let k = LessSafeKey::new(UnboundKey::new(&AES_128_GCM, key).unwrap());
        let nonce: [u8; 12] = iv.try_into().unwrap();
        k.seal_in_place_append_tag(
            Nonce::assume_unique_for_key(nonce),
            Aad::from(&auth_id),
            buf,
        )
        .unwrap();
    };

    let len_key = vmess_kdf(
        &cmd_key,
        &[b"VMess Header AEAD Key_Length", &auth_id, &conn_nonce],
    );
    let len_iv = vmess_kdf(
        &cmd_key,
        &[b"VMess Header AEAD Nonce_Length", &auth_id, &conn_nonce],
    );
    let mut len_buf = (plain_body.len() as u16).to_be_bytes().to_vec();
    seal(&len_key[..16], &len_iv[..12], &mut len_buf);

    let hdr_key = vmess_kdf(&cmd_key, &[b"VMess Header AEAD Key", &auth_id, &conn_nonce]);
    let hdr_iv = vmess_kdf(
        &cmd_key,
        &[b"VMess Header AEAD Nonce", &auth_id, &conn_nonce],
    );
    seal(&hdr_key[..16], &hdr_iv[..12], &mut plain_body);

    let mut wire = Vec::new();
    wire.extend_from_slice(&auth_id);
    wire.extend_from_slice(&len_buf);
    wire.extend_from_slice(&conn_nonce);
    wire.extend_from_slice(&plain_body);
    wire
}

#[test]
fn regression_p1_2_vmess_truncated_ipv4_domain_ipv6_never_panics() {
    let uuid = parse_uuid("a1b2c3d4-e5f6-4789-abcd-0123456789ef").unwrap();

    // Base 41-byte VMess header up through ATYP byte at index 40
    let make_base = |atyp: u8| {
        let mut b = vec![0u8; 41];
        b[0] = 0x01; // version
        b[38] = 0x01; // port
        b[39] = 0xBB;
        b[40] = atyp;
        b
    };

    // 1. Truncated IPv4 (needs 45 bytes, only 43 bytes before FNV)
    let mut v4_trunc = make_base(0x01);
    v4_trunc.extend_from_slice(&[1, 2]);
    let err_v4 = open_vmess_aead_request(&uuid, &craft_vmess_wire(&uuid, v4_trunc)).unwrap_err();
    assert_eq!(err_v4.kind(), ErrorKind::UnexpectedEof);

    // 2a. Truncated Domain missing length byte (only 41 bytes)
    let dom_no_len = make_base(0x02);
    let err_d1 = open_vmess_aead_request(&uuid, &craft_vmess_wire(&uuid, dom_no_len)).unwrap_err();
    assert_eq!(err_d1.kind(), ErrorKind::UnexpectedEof);

    // 2b. Domain claiming length 200 with only 3 bytes following
    let mut dom_oversized = make_base(0x02);
    dom_oversized.push(200);
    dom_oversized.extend_from_slice(b"abc");
    let err_d2 =
        open_vmess_aead_request(&uuid, &craft_vmess_wire(&uuid, dom_oversized)).unwrap_err();
    assert_eq!(err_d2.kind(), ErrorKind::UnexpectedEof);

    // 3. Truncated IPv6 (needs 57 bytes, only 45 bytes)
    let mut v6_trunc = make_base(0x03);
    v6_trunc.extend_from_slice(&[0u8; 4]);
    let err_v6 = open_vmess_aead_request(&uuid, &craft_vmess_wire(&uuid, v6_trunc)).unwrap_err();
    assert_eq!(err_v6.kind(), ErrorKind::UnexpectedEof);
}

#[tokio::test]
async fn regression_p1_3_websocket_u64_max_and_oversized_frame_rejected() {
    // 1. 64-bit length with MSB=1 (u64::MAX) MUST be rejected immediately
    let mut frame_max = vec![0x82, 127];
    frame_max.extend_from_slice(&u64::MAX.to_be_bytes());
    let mut ws1 = WsStream::new(Cursor::new(frame_max), false);
    let mut out = [0u8; 16];
    let err1 = ws1.read(&mut out).await.unwrap_err();
    assert_eq!(err1.kind(), ErrorKind::InvalidData);

    // 2. 64-bit length exceeding MAX_WS_FRAME_PAYLOAD (e.g. +1 byte over 4 MiB) MUST be rejected
    let mut frame_big = vec![0x82, 127];
    frame_big.extend_from_slice(&((MAX_WS_FRAME_PAYLOAD as u64) + 1).to_be_bytes());
    let mut ws2 = WsStream::new(Cursor::new(frame_big), false);
    let err2 = ws2.read(&mut out).await.unwrap_err();
    assert_eq!(err2.kind(), ErrorKind::InvalidData);
}

#[tokio::test]
async fn regression_p1_4_flxgeo_hy2_and_doh_untrusted_lengths_rejected() {
    // 1. .flxgeo forged 0xFFFFFFFF count MUST reject with InvalidData (zero OOM)
    let err_geo = CompactGeoDb::from_bytes(b"FLXG\x01\x00\x00\xff\xff\xff\xff").unwrap_err();
    assert_eq!(err_geo.kind(), ErrorKind::InvalidData);

    // 2. Hysteria2 UDP packet with oversized varint addr_len MUST reject with InvalidData
    let mut bad_hy2 = vec![0, 0, 0, 1, 0, 1, 0, 1];
    encode_quic_varint((HY2_MAX_ADDR_LEN as u64) + 1, &mut bad_hy2).unwrap();
    let err_hy2 = Hysteria2UdpPacket::decode(&bad_hy2).unwrap_err();
    assert_eq!(err_hy2.kind(), ErrorKind::InvalidData);

    // 3. Hysteria2 UdpFragmentReassembler caps pending map at HY2_MAX_PENDING_FRAGMENTS
    let mut reassembler = UdpFragmentReassembler::default();
    for i in 0..(HY2_MAX_PENDING_FRAGMENTS as u16 + 64) {
        let pkt = Hysteria2UdpPacket {
            session_id: 1,
            packet_id: i,
            frag_id: 0,
            frag_count: 2,
            addr: "1.1.1.1:53".to_string(),
            payload: vec![1, 2, 3],
        };
        assert!(reassembler.push(pkt).is_none());
    }
    assert!(reassembler.pending_len() <= HY2_MAX_PENDING_FRAGMENTS);

    // 4. DoH server rejects oversized Content-Length (>65535) with 413 and >4096 header with 431
    let cert = rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).unwrap();
    let cert_der = cert.cert.der().to_vec();
    let key_der = cert.signing_key.serialize_der();
    let mut records = HashMap::new();
    records.insert(
        "flx.example".to_string(),
        vec![IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1))],
    );
    let doh = LocalDnsServer::bind_doh(
        ([127, 0, 0, 1], 0).into(),
        records,
        cert_der.clone(),
        key_der,
    )
    .await
    .unwrap();
    let tls_cfg = build_tls_client_config(
        &TlsConfig::new("localhost")
            .with_alpn(vec![b"http/1.1".to_vec()])
            .with_root_cert_der(cert_der),
    )
    .unwrap();
    let connector = TlsConnector::from(Arc::new(tls_cfg));

    // 4a. Oversized Content-Length -> 413
    let tcp1 = TcpStream::connect(doh.listen_addr).await.unwrap();
    let mut s1 = connector
        .connect(ServerName::try_from("localhost".to_string()).unwrap(), tcp1)
        .await
        .unwrap();
    s1.write_all(b"POST /dns-query HTTP/1.1\r\nHost: localhost\r\nContent-Length: 999999\r\n\r\n")
        .await
        .unwrap();
    let mut r1 = vec![0u8; 128];
    let n1 = s1.read(&mut r1).await.unwrap();
    assert!(String::from_utf8_lossy(&r1[..n1]).contains("413"));

    // 4b. Oversized header without CRLFCRLF -> 431
    let tcp2 = TcpStream::connect(doh.listen_addr).await.unwrap();
    let mut s2 = connector
        .connect(ServerName::try_from("localhost".to_string()).unwrap(), tcp2)
        .await
        .unwrap();
    s2.write_all(&vec![b'A'; 4200]).await.unwrap();
    let mut r2 = vec![0u8; 128];
    let n2 = s2.read(&mut r2).await.unwrap();
    assert!(String::from_utf8_lossy(&r2[..n2]).contains("431"));

    doh.shutdown().await;
}

#[tokio::test]
async fn regression_p2_httpupgrade_ewma_json_and_wg_unauthenticated_roaming() {
    // P2-3: HTTPUpgrade >4096 bytes without CRLFCRLF returns InvalidData
    let err_hu = accept_http_upgrade(Cursor::new(vec![b'X'; 4100]))
        .await
        .unwrap_err();
    assert_eq!(err_hu.kind(), ErrorKind::InvalidData);

    // P2-4: EWMA unprobed snapshot round-trips cleanly through serde_json (no f64::INFINITY -> null crash)
    let group = EwmaFailoverGroup::new(EwmaConfig::default(), ["unprobed-a".into()]);
    let snap = group.snapshot();
    let encoded = serde_json::to_string(&snap).unwrap();
    let decoded: EwmaGroupSnapshot = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded.nodes[0].composite_score, None);

    // P2-1: WireGuard ignores unauthenticated spoofed UDP packet without hijacking peer_addr
    let (priv_a, pub_a) = generate_wg_keypair().unwrap();
    let (priv_b, pub_b) = generate_wg_keypair().unwrap();
    let placeholder: SocketAddr = "127.0.0.1:1".parse().unwrap();
    let mut peer_a = WireGuardPeer::bind(
        ([127, 0, 0, 1], 0).into(),
        placeholder,
        priv_a,
        pub_b,
        None,
        None,
    )
    .await
    .unwrap();
    let mut peer_b = WireGuardPeer::bind(
        ([127, 0, 0, 1], 0).into(),
        placeholder,
        priv_b,
        pub_a,
        None,
        None,
    )
    .await
    .unwrap();
    let addr_a = peer_a.local_addr().unwrap();
    let addr_b = peer_b.local_addr().unwrap();
    peer_a.set_peer_addr(addr_b);
    peer_b.set_peer_addr(addr_a);

    // Complete legitimate handshake first
    peer_a.initiate_handshake().await.unwrap();
    let _ = peer_b.step_receive().await.unwrap();
    let _ = peer_a.step_receive().await.unwrap();
    let _ = peer_b.step_receive().await.unwrap();

    // Attacker sends a forged packet from a rogue UDP port to peer_b -> decapsulate fails and MUST NOT hijack peer_addr
    let attacker = UdpSocket::bind(("127.0.0.1", 0)).await.unwrap();
    attacker
        .send_to(&[4, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12], addr_b)
        .await
        .unwrap();
    assert!(peer_b.step_receive().await.is_err());

    // Now peer_b sends a real encrypted IPv4 packet -> MUST still arrive at legitimate peer_a, not attacker!
    let pkt = build_test_ipv4_packet([10, 0, 0, 2], [10, 0, 0, 1], b"no-hijack");
    peer_b.send_ip_packet(&pkt).await.unwrap();
    let recvd = tokio::time::timeout(Duration::from_secs(2), peer_a.step_receive())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(recvd.as_deref(), Some(pkt.as_slice()));
}
