//! Wave 87B B1 Zero-Mock E2E: X25519 + FIPS 203 ML-KEM-768 Hybrid PQ Handshake +
//! Anti-AI-DPI Dynamic Traffic Morphing & TLS 1.3 Record Mimicry over Real Loopback TCP.

use std::collections::BTreeSet;
use std::time::Instant;

use flx_core::CryptoSuiteId;
use flx_proto::aead::increment_nonce_le;
use flx_proto::hybrid_pq::HYBRID_PQ_SERVER_SIG_DOMAIN;
use flx_proto::{
    AeadCipher, AntiDpiMorphConfig, AntiDpiMorpher, HYBRID_PQ_TRANSCRIPT_DOMAIN,
    HybridClientFinish, HybridClientHello, HybridPqError, HybridPqHandshake, HybridServerHello,
    HybridSessionKeys, HybridStaticIdentity, MAX_TLS_RECORD_PAYLOAD, MLKEM768_CT_LEN,
    MLKEM768_EK_LEN, MORPH_FLAG_MORE_FRAGMENTS, MORPH_HEADER_LEN, MORPH_VERSION, MorphLengthStats,
    ShapingError, TLS_APP_DATA_RECORD_HEADER_LEN, TLS_CONTENT_TYPE_APP_DATA, TLS_LEGACY_VERSION,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

async fn send_f(s: &mut TcpStream, b: &[u8]) {
    s.write_all(&(b.len() as u32).to_be_bytes()).await.unwrap();
    s.write_all(b).await.unwrap();
}

async fn recv_f(s: &mut TcpStream) -> Vec<u8> {
    let mut n = [0u8; 4];
    s.read_exact(&mut n).await.unwrap();
    let mut buf = vec![0u8; u32::from_be_bytes(n) as usize];
    s.read_exact(&mut buf).await.unwrap();
    buf
}

fn wire_ch(ch: &HybridClientHello) -> Vec<u8> {
    let mut b = vec![ch.version, u8::from(ch.require_pq)];
    b.extend(&ch.client_static_pub);
    b.extend(&ch.client_nonce);
    b.extend(&ch.client_x25519_pub);
    b.extend(&ch.client_mlkem_ek);
    b
}

fn parse_ch(b: &[u8]) -> HybridClientHello {
    HybridClientHello {
        version: b[0],
        offered_suite: CryptoSuiteId::X25519MlKem768Hybrid,
        require_pq: b[1] != 0,
        client_static_pub: b[2..34].try_into().unwrap(),
        client_nonce: b[34..66].try_into().unwrap(),
        client_x25519_pub: b[66..98].try_into().unwrap(),
        client_mlkem_ek: b[98..].to_vec(),
    }
}

fn wire_sh(sh: &HybridServerHello) -> Vec<u8> {
    let mut b = vec![sh.version];
    b.extend(&sh.server_static_pub);
    b.extend(&sh.server_nonce);
    b.extend(&sh.server_x25519_pub);
    b.extend(&sh.server_confirm_mac);
    b.extend((sh.server_mlkem_ct.len() as u32).to_be_bytes());
    b.extend(&sh.server_mlkem_ct);
    b.extend(&sh.server_identity_sig);
    b
}

fn parse_sh(b: &[u8]) -> HybridServerHello {
    let n = u32::from_be_bytes(b[129..133].try_into().unwrap()) as usize;
    HybridServerHello {
        version: b[0],
        selected_suite: CryptoSuiteId::X25519MlKem768Hybrid,
        server_static_pub: b[1..33].try_into().unwrap(),
        server_nonce: b[33..65].try_into().unwrap(),
        server_x25519_pub: b[65..97].try_into().unwrap(),
        server_confirm_mac: b[97..129].try_into().unwrap(),
        server_mlkem_ct: b[133..133 + n].to_vec(),
        server_identity_sig: b[133 + n..].to_vec(),
    }
}

async fn srv_hs(
    s: &mut TcpStream,
    sid: &HybridStaticIdentity,
    cpub: [u8; 32],
) -> ([u8; 32], HybridSessionKeys) {
    let hs = HybridPqHandshake::default();
    let ch = parse_ch(&recv_f(s).await);
    let (p, sh) = hs.server_respond(sid, cpub, &ch).unwrap();
    send_f(s, &wire_sh(&sh)).await;
    let cf: HybridClientFinish = serde_json::from_slice(&recv_f(s).await).unwrap();
    (sh.server_x25519_pub, hs.server_finish(p, &cf).unwrap())
}

async fn cli_hs(
    s: &mut TcpStream,
    cid: &HybridStaticIdentity,
    spub: [u8; 32],
) -> (HybridClientHello, HybridSessionKeys) {
    let hs = HybridPqHandshake::default();
    let (cs, ch) = hs.client_init(cid, spub).unwrap();
    send_f(s, &wire_ch(&ch)).await;
    let sh = parse_sh(&recv_f(s).await);
    let (ck, cf) = hs.client_finish(cid, cs, &sh).unwrap();
    send_f(s, &serde_json::to_vec(&cf).unwrap()).await;
    (ch, ck)
}

fn payload_at(seq: usize, len: usize) -> Vec<u8> {
    (0..len)
        .map(|i| (((seq * 37) ^ (i * 17)) & 0xFF) as u8)
        .collect()
}

fn seal_tls(key: &[u8; 32], n: &mut [u8; 12], plain: &[u8]) -> Vec<u8> {
    increment_nonce_le(n).unwrap();
    let mut buf = plain.to_vec();
    AeadCipher::ChaCha20Poly1305
        .seal_in_place(key, *n, &mut buf)
        .unwrap();
    AntiDpiMorpher::wrap_tls_app_data_record(&buf).unwrap()
}

async fn recv_msg(
    s: &mut TcpStream,
    m: &AntiDpiMorpher,
    key: &[u8; 32],
    n: &mut [u8; 12],
    lens: &mut (Vec<usize>, Vec<usize>),
) -> Vec<u8> {
    let (mut frags, aead) = (vec![], AeadCipher::ChaCha20Poly1305);
    loop {
        let mut hdr = [0u8; TLS_APP_DATA_RECORD_HEADER_LEN];
        s.read_exact(&mut hdr).await.unwrap();
        let mut rec = vec![0u8; hdr.len() + u16::from_be_bytes([hdr[3], hdr[4]]) as usize];
        rec[..5].copy_from_slice(&hdr);
        s.read_exact(&mut rec[5..]).await.unwrap();
        lens.0.push(rec.len());
        increment_nonce_le(n).unwrap();
        let mut ct = AntiDpiMorpher::unwrap_tls_app_data_record(&rec)
            .unwrap()
            .to_vec();
        let f = aead.open_in_place(key, *n, &mut ct).unwrap().to_vec();
        lens.1.push(f.len());
        let more = (f[1] & MORPH_FLAG_MORE_FRAGMENTS) != 0;
        frags.push(f);
        if !more {
            break;
        }
    }
    m.unmorph_fragments(&frags).unwrap()
}

#[tokio::test]
async fn wave87b_pq_hybrid_tcp_handshake_and_64_morphed_tls_records_e2e() {
    const N: usize = 64;
    const LEN: usize = 1_024;
    let cid = HybridStaticIdentity::generate().unwrap();
    let sid = HybridStaticIdentity::generate().unwrap();
    let (cpub, spub) = (cid.public_key(), sid.public_key());
    let ln = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = ln.local_addr().unwrap();

    let srv = tokio::spawn(async move {
        let m = AntiDpiMorpher::default();
        let (mut s, _) = ln.accept().await.unwrap();
        let (_, k) = srv_hs(&mut s, &sid, cpub).await;
        let (mut rn, mut tn, mut lens) = ([0u8; 12], [0u8; 12], (vec![], vec![]));
        for seq in 0..N {
            let pt = recv_msg(&mut s, &m, &k.client_to_server_key, &mut rn, &mut lens).await;
            assert_eq!(pt, payload_at(seq, LEN));
        }
        for r in 0..16 {
            for f in m.morph_fragments(&payload_at(1000 + r, 768)).unwrap() {
                let rec = seal_tls(&k.server_to_client_key, &mut tn, &f);
                s.write_all(&rec).await.unwrap();
            }
        }
        (k, lens)
    });

    let m = AntiDpiMorpher::default();
    let t0 = Instant::now();
    let mut s = TcpStream::connect(addr).await.unwrap();
    let (_, ck) = cli_hs(&mut s, &cid, spub).await;
    let hs_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let (mut tn, mut rn) = ([0u8; 12], [0u8; 12]);
    for seq in 0..N {
        for f in m.morph_fragments(&payload_at(seq, LEN)).unwrap() {
            let rec = seal_tls(&ck.client_to_server_key, &mut tn, &f);
            assert!(rec[0] == TLS_CONTENT_TYPE_APP_DATA && rec[1..3] == TLS_LEGACY_VERSION);
            s.write_all(&rec).await.unwrap();
        }
    }
    let mut tmp = (vec![], vec![]);
    for r in 0..16 {
        let pt = recv_msg(&mut s, &m, &ck.server_to_client_key, &mut rn, &mut tmp).await;
        assert_eq!(pt, payload_at(1000 + r, 768));
    }

    let (sk, (wl, ml)) = srv.await.unwrap();
    assert_eq!(
        (ck.session_id, ck.transcript_hash, ck.exporter_secret),
        (sk.session_id, sk.transcript_hash, sk.exporter_secret)
    );
    assert_eq!(
        (ck.client_to_server_key, ck.server_to_client_key),
        (sk.client_to_server_key, sk.server_to_client_key)
    );
    assert_ne!(ck.client_to_server_key, ck.server_to_client_key);

    let (ws, ms) = (
        MorphLengthStats::compute(&wl, N * LEN),
        MorphLengthStats::compute(&ml, N * LEN),
    );
    assert!(ws.variance > 0.0 && ws.distinct_lengths >= 8);
    assert!(ms.avg_overhead_ratio <= 0.15 && ws.avg_overhead_ratio <= 0.15);
    let single: Vec<usize> = (0..N)
        .map(|i| {
            let pt = payload_at(i, LEN);
            let f = m.morph_frame(&pt).unwrap();
            assert_eq!(m.unmorph_frame(&f).unwrap(), pt);
            f.len()
        })
        .collect();
    let ss = MorphLengthStats::compute(&single, N * LEN);
    assert!(ss.variance > 0.0 && ss.distinct_lengths >= 8 && ss.avg_overhead_ratio <= 0.15);
    let (moh, woh, soh) = (
        ms.avg_overhead_ratio * 100.0,
        ws.avg_overhead_ratio * 100.0,
        ss.avg_overhead_ratio * 100.0,
    );
    let (n_rec, dist, mn, mx, mu, var, svar) = (
        ws.samples,
        ws.distinct_lengths,
        ws.min_len,
        ws.max_len,
        ws.mean_len,
        ws.variance,
        ss.variance,
    );
    println!(
        "[Wave87B-B1] tcp_pq_hs={hs_ms:.3}ms | 64x{LEN}B -> {n_rec} recs distinct={dist} min={mn} max={mx} mean={mu:.1} var={var:.1} morph_oh={moh:.2}% wire_oh={woh:.2}% | single_var={svar:.1} single_oh={soh:.2}%"
    );
}

#[tokio::test]
async fn wave87b_pq_forward_secrecy_8_rounds_real_tcp() {
    const ROUNDS: usize = 8;
    let cid = HybridStaticIdentity::generate().unwrap();
    let sid = HybridStaticIdentity::generate().unwrap();
    let (cpub, spub) = (cid.public_key(), sid.public_key());
    let ln = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = ln.local_addr().unwrap();
    let srv = tokio::spawn(async move {
        let mut out = Vec::with_capacity(ROUNDS);
        for _ in 0..ROUNDS {
            let (mut s, _) = ln.accept().await.unwrap();
            out.push(srv_hs(&mut s, &sid, cpub).await);
        }
        out
    });
    let (mut sids, mut k32) = (BTreeSet::new(), BTreeSet::new());
    let (mut xpubs, mut eks) = (BTreeSet::new(), BTreeSet::new());
    let (mut cks, mut us) = (Vec::new(), Vec::new());
    for _ in 0..ROUNDS {
        let t0 = Instant::now();
        let mut s = TcpStream::connect(addr).await.unwrap();
        let (ch, ck) = cli_hs(&mut s, &cid, spub).await;
        us.push(t0.elapsed().as_micros() as u64);
        assert!(xpubs.insert(ch.client_x25519_pub) && eks.insert(ch.client_mlkem_ek));
        assert!(sids.insert(ck.session_id) && k32.insert(ck.client_to_server_key));
        assert!(k32.insert(ck.server_to_client_key) && k32.insert(ck.exporter_secret));
        cks.push(ck);
    }
    for (ck, (sx, sk)) in cks.iter().zip(srv.await.unwrap().iter()) {
        assert!(xpubs.insert(*sx) && ck.session_id == sk.session_id);
        assert_eq!(ck.client_to_server_key, sk.client_to_server_key);
        assert_eq!(ck.server_to_client_key, sk.server_to_client_key);
    }
    assert_eq!((sids.len(), k32.len()), (ROUNDS, ROUNDS * 3));
    assert_eq!((xpubs.len(), eks.len()), (ROUNDS * 2, ROUNDS));
    us.sort_unstable();
    let avg = us.iter().sum::<u64>() as f64 / (ROUNDS as f64 * 1000.0);
    let max = *us.last().unwrap() as f64 / 1000.0;
    let (ns, nk) = (sids.len(), k32.len());
    println!("[Wave87B-B1-FS] {ROUNDS} rounds sids={ns} keys={nk} avg={avg:.3}ms max={max:.3}ms");
}

fn err_is<T>(r: Result<T, HybridPqError>, code: &str) {
    assert_eq!(r.err().expect("expected PQ error").error_code(), code);
}

#[test]
fn wave87b_fail_closed_tampered_mlkem_x25519_and_morph_headers() {
    let hs = HybridPqHandshake::default();
    let cid = HybridStaticIdentity::generate().unwrap();
    let sid = HybridStaticIdentity::generate().unwrap();
    let (cpub, spub) = (cid.public_key(), sid.public_key());
    let (auth, conf, kem, xerr) = (
        "hybrid_pq_identity_auth_failed",
        "hybrid_pq_transcript_confirmation_failed",
        "hybrid_pq_invalid_mlkem_payload",
        "hybrid_pq_invalid_x25519_key",
    );

    // 1. Tampered ML-KEM-768 ciphertext (MITM + re-signed FO implicit rejection) & bad ek.
    let (cs, ch) = hs.client_init(&cid, spub).unwrap();
    let (_, mut sh) = hs.server_respond(&sid, cpub, &ch).unwrap();
    sh.server_mlkem_ct[MLKEM768_CT_LEN / 2] ^= 0x80;
    err_is(hs.client_finish(&cid, cs, &sh), auth);
    let (cs2, ch2) = hs.client_init(&cid, spub).unwrap();
    let (_, mut sh2) = hs.server_respond(&sid, cpub, &ch2).unwrap();
    sh2.server_mlkem_ct[19] ^= 0x01;
    let mut h = blake3::Hasher::new_derive_key(HYBRID_PQ_TRANSCRIPT_DOMAIN);
    h.update(&[ch2.version]);
    h.update(&ch2.offered_suite.wire_id().to_be_bytes());
    h.update(&[u8::from(ch2.require_pq)]);
    h.update(&ch2.client_static_pub);
    h.update(&ch2.client_nonce);
    h.update(&ch2.client_x25519_pub);
    h.update(&(ch2.client_mlkem_ek.len() as u32).to_be_bytes());
    h.update(&ch2.client_mlkem_ek);
    h.update(&[sh2.version]);
    h.update(&sh2.selected_suite.wire_id().to_be_bytes());
    h.update(&sh2.server_static_pub);
    h.update(&sh2.server_nonce);
    h.update(&sh2.server_x25519_pub);
    h.update(&(sh2.server_mlkem_ct.len() as u32).to_be_bytes());
    h.update(&sh2.server_mlkem_ct);
    sh2.server_identity_sig =
        sid.sign_transcript(HYBRID_PQ_SERVER_SIG_DOMAIN, h.finalize().as_bytes());
    err_is(hs.client_finish(&cid, cs2, &sh2), conf);
    let (_, mut bad_ek) = hs.client_init(&cid, spub).unwrap();
    bad_ek.client_mlkem_ek = vec![0xFF; MLKEM768_EK_LEN];
    err_is(hs.server_respond(&sid, cpub, &bad_ek), kem);

    // 2. Low-order & in-flight bit-flipped X25519 public keys.
    let mut pt1 = [0u8; 32];
    pt1[0] = 1;
    for bad_x in [[0u8; 32], pt1] {
        let (_, mut ch_x) = hs.client_init(&cid, spub).unwrap();
        ch_x.client_x25519_pub = bad_x;
        err_is(hs.server_respond(&sid, cpub, &ch_x), xerr);
    }
    let (cs3, mut ch3) = hs.client_init(&cid, spub).unwrap();
    ch3.client_x25519_pub[7] ^= 0x20;
    if let Ok((_, sh3)) = hs.server_respond(&sid, cpub, &ch3) {
        err_is(hs.client_finish(&cid, cs3, &sh3), auth);
    }

    // 3. Tampered morph headers, fragment boundaries, TLS records & AEAD ciphertext (0 panic).
    let m = AntiDpiMorpher::default();
    let valid = m.morph_frame(b"wave87b-morph-integrity").unwrap();
    assert_eq!(m.unmorph_frame(&valid).unwrap(), b"wave87b-morph-integrity");
    let bad_f = |b: &[u8]| {
        assert!(matches!(
            m.unmorph_frame(b),
            Err(ShapingError::MalformedPacket(_))
        ))
    };
    let edits = [
        (0, MORPH_VERSION ^ 2),
        (1, 0x80),
        (1, MORPH_FLAG_MORE_FRAGMENTS),
        (2, 0xFF),
        (4, 0xFF),
    ];
    for (idx, val) in edits {
        let mut v = valid.clone();
        v[idx] = val;
        bad_f(&v);
    }
    bad_f(&[]);
    bad_f(&[MORPH_VERSION; MORPH_HEADER_LEN - 1]);
    bad_f(&valid[..valid.len() - 1]);
    let mut fm = valid.clone();
    fm[1] = MORPH_FLAG_MORE_FRAGMENTS;
    assert!(m.unmorph_fragments(&[]).is_err() && m.unmorph_fragments(&[fm.clone()]).is_err());
    assert!(
        m.unmorph_fragments(&[valid.clone(), valid.clone()])
            .is_err()
    );
    assert_eq!(m.unmorph_fragments(&[fm, valid.clone()]).unwrap().len(), 46);
    assert!(AntiDpiMorpher::unwrap_tls_app_data_record(&[0x17, 3, 3]).is_err());
    assert!(AntiDpiMorpher::unwrap_tls_app_data_record(&[0x16, 3, 3, 0, 1, 0]).is_err());
    assert!(AntiDpiMorpher::unwrap_tls_app_data_record(&[0x17, 3, 1, 0, 1, 0]).is_err());
    assert!(AntiDpiMorpher::unwrap_tls_app_data_record(&[0x17, 3, 3, 0, 0]).is_err());
    assert!(AntiDpiMorpher::unwrap_tls_app_data_record(&[0x17, 3, 3, 0, 5, 1, 2]).is_err());
    let huge = vec![0u8; MAX_TLS_RECORD_PAYLOAD + 1];
    assert!(AntiDpiMorpher::wrap_tls_app_data_record(&huge).is_err());
    let cfg = AntiDpiMorphConfig {
        max_overhead_bps: 0,
        ..Default::default()
    };
    assert!(AntiDpiMorpher::new(cfg).is_err());
    let (mut ct, aead) = (valid, AeadCipher::ChaCha20Poly1305);
    aead.seal_in_place(&[0x55; 32], [1; 12], &mut ct).unwrap();
    ct[0] ^= 0x01;
    assert!(aead.open_in_place(&[0x55; 32], [1; 12], &mut ct).is_err());
}
