//! Wave 82A zero-mock E2E verification for X25519 + FIPS 203 ML-KEM-768 hybrid PQ handshake:
//! 1. Full bidirectional handshake over real loopback TCP with matching session keys + encrypted exchange.
//! 2. Forward secrecy across 8 independent handshakes with identical static identities + latency stats.
//! 3. Fail-closed (0 panic) rejection on tampered ML-KEM-768 ciphertext (unsigned & re-signed FO
//!    implicit rejection), RFC 7748 low-order / tampered X25519 keys, truncated/oversized inputs,
//!    and cross-session transcript mismatch.

use std::collections::BTreeSet;
use std::time::Instant;

use flx_core::CryptoSuiteId;
use flx_proto::hybrid_pq::HYBRID_PQ_SERVER_SIG_DOMAIN;
use flx_proto::{
    HYBRID_PQ_TRANSCRIPT_DOMAIN, HybridClientFinish, HybridClientHello, HybridPqError,
    HybridPqHandshake, HybridServerHello, HybridStaticIdentity, MLKEM768_CT_LEN, MLKEM768_EK_LEN,
    MlKem768Ciphertext, MlKem768EncapKey, MlKem768Provider, PureRustMlKem768,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// RFC 7748 §6.1 low-order Curve25519 public keys producing non-contributory all-zero shared secrets.
fn low_order_x25519_points() -> [[u8; 32]; 8] {
    let mut pts = [[0u8; 32]; 8];
    pts[1][0] = 1;
    pts[2] = [
        0xe0, 0xeb, 0x7a, 0x7c, 0x3b, 0x41, 0xb8, 0xae, 0x16, 0x56, 0xe3, 0xfa, 0xf1, 0x9f, 0xc4,
        0x6a, 0xda, 0x09, 0x8d, 0xeb, 0x9c, 0x32, 0xb1, 0xfd, 0x86, 0x62, 0x05, 0x16, 0x5f, 0x49,
        0xb8, 0x00,
    ];
    pts[3] = [
        0x5f, 0x9c, 0x95, 0xbc, 0xa3, 0x50, 0x8c, 0x24, 0xb1, 0xd0, 0xb1, 0x55, 0x9c, 0x83, 0xef,
        0x5b, 0x04, 0x44, 0x5c, 0xc4, 0x58, 0x1c, 0x8e, 0x86, 0xd8, 0x22, 0x4e, 0xdd, 0xd0, 0x9f,
        0x11, 0x57,
    ];
    for (idx, first) in [(4usize, 0xecu8), (5, 0xed), (6, 0xee)] {
        pts[idx] = [0xff; 32];
        pts[idx][0] = first;
        pts[idx][31] = 0x7f;
    }
    pts[7][31] = 0x80;
    pts
}

fn transcript_hash(ch: &HybridClientHello, sh: &HybridServerHello) -> [u8; 32] {
    let mut h = blake3::Hasher::new_derive_key(HYBRID_PQ_TRANSCRIPT_DOMAIN);
    h.update(&[ch.version]);
    h.update(&ch.offered_suite.wire_id().to_be_bytes());
    h.update(&[u8::from(ch.require_pq)]);
    h.update(&ch.client_static_pub);
    h.update(&ch.client_nonce);
    h.update(&ch.client_x25519_pub);
    h.update(&(ch.client_mlkem_ek.len() as u32).to_be_bytes());
    h.update(&ch.client_mlkem_ek);
    h.update(&[sh.version]);
    h.update(&sh.selected_suite.wire_id().to_be_bytes());
    h.update(&sh.server_static_pub);
    h.update(&sh.server_nonce);
    h.update(&sh.server_x25519_pub);
    h.update(&(sh.server_mlkem_ct.len() as u32).to_be_bytes());
    h.update(&sh.server_mlkem_ct);
    *h.finalize().as_bytes()
}

fn xor_stream(key: &[u8; 32], nonce: &[u8; 16], data: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; data.len()];
    let mut h = blake3::Hasher::new_keyed(key);
    h.update(nonce);
    h.finalize_xof().fill(&mut out);
    for (o, &b) in out.iter_mut().zip(data) {
        *o ^= b;
    }
    out
}

async fn write_frame(s: &mut TcpStream, bytes: &[u8]) {
    s.write_all(&(bytes.len() as u32).to_be_bytes())
        .await
        .unwrap();
    s.write_all(bytes).await.unwrap();
}

async fn read_frame(s: &mut TcpStream) -> Vec<u8> {
    let mut len = [0u8; 4];
    s.read_exact(&mut len).await.unwrap();
    let mut buf = vec![0u8; u32::from_be_bytes(len) as usize];
    s.read_exact(&mut buf).await.unwrap();
    buf
}

fn encode_ch(ch: &HybridClientHello) -> Vec<u8> {
    let mut b = Vec::with_capacity(102 + ch.client_mlkem_ek.len());
    b.extend_from_slice(&[ch.version, u8::from(ch.require_pq)]);
    b.extend_from_slice(&ch.client_static_pub);
    b.extend_from_slice(&ch.client_nonce);
    b.extend_from_slice(&ch.client_x25519_pub);
    b.extend_from_slice(&(ch.client_mlkem_ek.len() as u32).to_be_bytes());
    b.extend_from_slice(&ch.client_mlkem_ek);
    b
}

fn decode_ch(b: &[u8]) -> HybridClientHello {
    let n = u32::from_be_bytes(b[98..102].try_into().unwrap()) as usize;
    HybridClientHello {
        version: b[0],
        offered_suite: CryptoSuiteId::X25519MlKem768Hybrid,
        require_pq: b[1] != 0,
        client_static_pub: b[2..34].try_into().unwrap(),
        client_nonce: b[34..66].try_into().unwrap(),
        client_x25519_pub: b[66..98].try_into().unwrap(),
        client_mlkem_ek: b[102..102 + n].to_vec(),
    }
}

fn encode_sh(sh: &HybridServerHello) -> Vec<u8> {
    let mut b = Vec::with_capacity(137 + sh.server_mlkem_ct.len() + sh.server_identity_sig.len());
    b.push(sh.version);
    b.extend_from_slice(&sh.server_static_pub);
    b.extend_from_slice(&sh.server_nonce);
    b.extend_from_slice(&sh.server_x25519_pub);
    b.extend_from_slice(&sh.server_confirm_mac);
    b.extend_from_slice(&(sh.server_mlkem_ct.len() as u32).to_be_bytes());
    b.extend_from_slice(&sh.server_mlkem_ct);
    b.extend_from_slice(&(sh.server_identity_sig.len() as u32).to_be_bytes());
    b.extend_from_slice(&sh.server_identity_sig);
    b
}

fn decode_sh(b: &[u8]) -> HybridServerHello {
    let ct_len = u32::from_be_bytes(b[129..133].try_into().unwrap()) as usize;
    let off = 133 + ct_len;
    let sig_len = u32::from_be_bytes(b[off..off + 4].try_into().unwrap()) as usize;
    HybridServerHello {
        version: b[0],
        selected_suite: CryptoSuiteId::X25519MlKem768Hybrid,
        server_static_pub: b[1..33].try_into().unwrap(),
        server_nonce: b[33..65].try_into().unwrap(),
        server_x25519_pub: b[65..97].try_into().unwrap(),
        server_confirm_mac: b[97..129].try_into().unwrap(),
        server_mlkem_ct: b[133..off].to_vec(),
        server_identity_sig: b[off + 4..off + 4 + sig_len].to_vec(),
    }
}

#[tokio::test]
async fn wave82a_hybrid_pq_real_tcp_bidirectional_handshake_and_data_exchange() {
    let (cid, sid) = (
        HybridStaticIdentity::generate().unwrap(),
        HybridStaticIdentity::generate().unwrap(),
    );
    let (cpub, spub) = (cid.public_key(), sid.public_key());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let server = tokio::spawn(async move {
        let hs = HybridPqHandshake::default();
        let (mut s, _) = listener.accept().await.unwrap();
        let ch = decode_ch(&read_frame(&mut s).await);
        let (pending, sh) = hs.server_respond(&sid, cpub, &ch).unwrap();
        write_frame(&mut s, &encode_sh(&sh)).await;
        let finish: HybridClientFinish = serde_json::from_slice(&read_frame(&mut s).await).unwrap();
        let keys = hs.server_finish(pending, &finish).unwrap();

        let pt = xor_stream(
            &keys.client_to_server_key,
            &keys.session_id,
            &read_frame(&mut s).await,
        );
        assert_eq!(pt, b"wave82a-pq-hello-from-client");
        write_frame(
            &mut s,
            &xor_stream(
                &keys.server_to_client_key,
                &keys.session_id,
                b"wave82a-pq-ack",
            ),
        )
        .await;
        keys
    });

    let hs = HybridPqHandshake::default();
    let t0 = Instant::now();
    let mut s = TcpStream::connect(addr).await.unwrap();
    let (cs, ch) = hs.client_init(&cid, spub).unwrap();
    write_frame(&mut s, &encode_ch(&ch)).await;
    let sh = decode_sh(&read_frame(&mut s).await);
    let (ck, cf) = hs.client_finish(&cid, cs, &sh).unwrap();
    write_frame(&mut s, &serde_json::to_vec(&cf).unwrap()).await;
    let hs_ms = t0.elapsed().as_secs_f64() * 1000.0;

    write_frame(
        &mut s,
        &xor_stream(
            &ck.client_to_server_key,
            &ck.session_id,
            b"wave82a-pq-hello-from-client",
        ),
    )
    .await;
    let reply = xor_stream(
        &ck.server_to_client_key,
        &ck.session_id,
        &read_frame(&mut s).await,
    );
    assert_eq!(reply, b"wave82a-pq-ack");

    let sk = server.await.unwrap();
    assert_eq!(
        (ck.session_id, ck.transcript_hash),
        (sk.session_id, sk.transcript_hash)
    );
    assert_eq!(
        (ck.client_to_server_key, ck.server_to_client_key),
        (sk.client_to_server_key, sk.server_to_client_key)
    );
    assert_eq!(ck.exporter_secret, sk.exporter_secret);
    assert_ne!(ck.client_to_server_key, ck.server_to_client_key);
    assert_ne!(ck.client_to_server_key, [0u8; 32]);
    eprintln!("[wave82a] real TCP X25519+ML-KEM-768 handshake latency={hs_ms:.3} ms");
}

#[test]
fn wave82a_hybrid_pq_forward_secrecy_and_latency_benchmark() {
    const ROUNDS: usize = 8;
    let hs = HybridPqHandshake::default();
    let cid = HybridStaticIdentity::generate().unwrap();
    let sid = HybridStaticIdentity::generate().unwrap();
    let (cpub, spub) = (cid.public_key(), sid.public_key());
    let mut sids = BTreeSet::new();
    let mut keys32 = BTreeSet::new();
    let mut xpubs = BTreeSet::new();
    let mut eks = BTreeSet::new();
    let mut us = Vec::with_capacity(ROUNDS);

    for _ in 0..ROUNDS {
        let t0 = Instant::now();
        let (cs, ch) = hs.client_init(&cid, spub).unwrap();
        let (sp, sh) = hs.server_respond(&sid, cpub, &ch).unwrap();
        let (ck, cf) = hs.client_finish(&cid, cs, &sh).unwrap();
        let sk = hs.server_finish(sp, &cf).unwrap();
        us.push(t0.elapsed().as_micros() as u64);
        assert_eq!(ck.session_id, sk.session_id);
        assert_eq!(ck.client_to_server_key, sk.client_to_server_key);
        assert_eq!(ck.server_to_client_key, sk.server_to_client_key);
        assert_eq!(ck.exporter_secret, sk.exporter_secret);
        assert!(sids.insert(ck.session_id));
        for k in [
            ck.client_to_server_key,
            ck.server_to_client_key,
            ck.exporter_secret,
        ] {
            assert!(keys32.insert(k));
        }
        assert!(xpubs.insert(ch.client_x25519_pub) && xpubs.insert(sh.server_x25519_pub));
        assert!(eks.insert(ch.client_mlkem_ek));
    }
    us.sort_unstable();
    let avg_ms = us.iter().sum::<u64>() as f64 / (ROUNDS as f64 * 1000.0);
    eprintln!(
        "[wave82a] X25519+ML-KEM-768 ({ROUNDS} rounds) avg={avg_ms:.3}ms min={:.3}ms max={:.3}ms",
        us[0] as f64 / 1000.0,
        *us.last().unwrap() as f64 / 1000.0
    );
    assert_eq!(
        (sids.len(), keys32.len(), xpubs.len()),
        (ROUNDS, ROUNDS * 3, ROUNDS * 2)
    );
}

fn err_code<T>(res: Result<T, HybridPqError>) -> &'static str {
    res.err().expect("expected error").error_code()
}

#[test]
fn wave82a_hybrid_pq_tampered_inputs_malformed_lengths_and_transcript_fail_closed() {
    let hs = HybridPqHandshake::default();
    let cid = HybridStaticIdentity::generate().unwrap();
    let sid = HybridStaticIdentity::generate().unwrap();
    let (cpub, spub) = (cid.public_key(), sid.public_key());
    let auth_err = "hybrid_pq_identity_auth_failed";
    let kem_err = "hybrid_pq_invalid_mlkem_payload";

    // 1. Tampered ML-KEM-768 ciphertext: unsigned MITM + re-signed FO implicit rejection.
    for pos in [0usize, MLKEM768_CT_LEN / 2, MLKEM768_CT_LEN - 1] {
        let (cs, ch) = hs.client_init(&cid, spub).unwrap();
        let (_, mut sh) = hs.server_respond(&sid, cpub, &ch).unwrap();
        sh.server_mlkem_ct[pos] ^= 0x40;
        assert_eq!(err_code(hs.client_finish(&cid, cs, &sh)), auth_err);
    }
    let (cs, ch) = hs.client_init(&cid, spub).unwrap();
    let (_, mut sh) = hs.server_respond(&sid, cpub, &ch).unwrap();
    sh.server_mlkem_ct[42] ^= 0x01;
    let th = transcript_hash(&ch, &sh);
    sh.server_identity_sig = sid.sign_transcript(HYBRID_PQ_SERVER_SIG_DOMAIN, &th);
    assert_eq!(
        err_code(hs.client_finish(&cid, cs, &sh)),
        "hybrid_pq_transcript_confirmation_failed"
    );

    // 2. All 8 RFC 7748 low-order X25519 keys + in-flight pubkey bit flip.
    for pt in low_order_x25519_points() {
        let (_, mut ch) = hs.client_init(&cid, spub).unwrap();
        ch.client_x25519_pub = pt;
        assert_eq!(
            err_code(hs.server_respond(&sid, cpub, &ch)),
            "hybrid_pq_invalid_x25519_key"
        );
        let (cs, ch) = hs.client_init(&cid, spub).unwrap();
        let (_, mut sh) = hs.server_respond(&sid, cpub, &ch).unwrap();
        sh.server_x25519_pub = pt;
        let th = transcript_hash(&ch, &sh);
        sh.server_identity_sig = sid.sign_transcript(HYBRID_PQ_SERVER_SIG_DOMAIN, &th);
        assert_eq!(
            err_code(hs.client_finish(&cid, cs, &sh)),
            "hybrid_pq_invalid_x25519_key"
        );
    }
    let (cs, mut ch_wire) = hs.client_init(&cid, spub).unwrap();
    ch_wire.client_x25519_pub[5] ^= 0x04;
    if let Ok((_, sh)) = hs.server_respond(&sid, cpub, &ch_wire) {
        assert_eq!(err_code(hs.client_finish(&cid, cs, &sh)), auth_err);
    }

    // 3. Truncated / oversized / malformed inputs & versions (0 panic, fail-closed).
    for len in [
        0usize,
        1,
        64,
        MLKEM768_EK_LEN - 1,
        MLKEM768_EK_LEN + 1,
        16_384,
    ] {
        let (_, mut ch) = hs.client_init(&cid, spub).unwrap();
        ch.client_mlkem_ek = vec![0x11; len];
        assert_eq!(err_code(hs.server_respond(&sid, cpub, &ch)), kem_err);
    }
    for len in [
        0usize,
        1,
        64,
        MLKEM768_CT_LEN - 1,
        MLKEM768_CT_LEN + 1,
        16_384,
    ] {
        let (cs, ch) = hs.client_init(&cid, spub).unwrap();
        let (_, mut sh) = hs.server_respond(&sid, cpub, &ch).unwrap();
        sh.server_mlkem_ct = vec![0x22; len];
        assert_eq!(err_code(hs.client_finish(&cid, cs, &sh)), kem_err);
    }
    for len in [0usize, 1, 63, 65, 256, 4096] {
        let (cs, ch) = hs.client_init(&cid, spub).unwrap();
        let (sp, mut sh) = hs.server_respond(&sid, cpub, &ch).unwrap();
        sh.server_identity_sig = vec![0x33; len];
        assert_eq!(err_code(hs.client_finish(&cid, cs, &sh)), auth_err);
        let bad = HybridClientFinish {
            client_confirm_mac: [0x44; 32],
            client_identity_sig: vec![0x55; len],
        };
        assert_eq!(err_code(hs.server_finish(sp, &bad)), auth_err);
    }
    for ver in [0u8, 2, 255] {
        let (cs, mut ch) = hs.client_init(&cid, spub).unwrap();
        ch.version = ver;
        assert_eq!(
            err_code(hs.server_respond(&sid, cpub, &ch)),
            "hybrid_pq_unsupported_version"
        );
        let (_, ok_ch) = hs.client_init(&cid, spub).unwrap();
        let (_, mut sh) = hs.server_respond(&sid, cpub, &ok_ch).unwrap();
        sh.version = ver;
        assert_eq!(
            err_code(hs.client_finish(&cid, cs, &sh)),
            "hybrid_pq_unsupported_version"
        );
    }

    // 4. Cross-session transcript splicing & raw PureRustMlKem768 bounds.
    let (cs_a, ch_a) = hs.client_init(&cid, spub).unwrap();
    let (cs_b, ch_b) = hs.client_init(&cid, spub).unwrap();
    let (sp_a, _) = hs.server_respond(&sid, cpub, &ch_a).unwrap();
    let (_, sh_b) = hs.server_respond(&sid, cpub, &ch_b).unwrap();
    assert_eq!(err_code(hs.client_finish(&cid, cs_a, &sh_b)), auth_err);
    let (_, cf_b) = hs.client_finish(&cid, cs_b, &sh_b).unwrap();
    assert_eq!(err_code(hs.server_finish(sp_a, &cf_b)), auth_err);

    let kem = PureRustMlKem768;
    let (_, dk) = kem.keygen().unwrap();
    for len in [0usize, 1, MLKEM768_EK_LEN - 1, MLKEM768_EK_LEN + 1] {
        assert!(kem.encapsulate(&MlKem768EncapKey(vec![0u8; len])).is_err());
    }
    for len in [0usize, 1, MLKEM768_CT_LEN - 1, MLKEM768_CT_LEN + 1] {
        assert!(
            kem.decapsulate(&dk, &MlKem768Ciphertext(vec![0u8; len]))
                .is_err()
        );
    }
}
