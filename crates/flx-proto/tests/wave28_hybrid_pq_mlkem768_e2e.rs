//! Wave 28 E2E: Pure-Rust FIPS 203 ML-KEM-768 + X25519 HybridPqHandshake & anti-downgrade gate.

use flx_core::CryptoSuiteId;
use flx_proto::{
    HybridClientFinish, HybridPqHandshake, HybridPqPolicy, HybridStaticIdentity, MLKEM768_CT_LEN,
    MLKEM768_DK_LEN, MLKEM768_EK_LEN, MLKEM768_SS_LEN, MlKem768Ciphertext, MlKem768EncapKey,
    MlKem768Provider, PureRustMlKem768, protocol_capabilities, sha3_256,
};

fn to_hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}

#[test]
fn wave28_keccak_sha3_256_matches_nist_fips202_kats() {
    assert_eq!(
        to_hex(&sha3_256(b"")),
        "a7ffc6f8bf1ed76651c14756a061d662f580ff4de43b49fa82d80a4b80f8434a"
    );
    assert_eq!(
        to_hex(&sha3_256(b"abc")),
        "3a985da74fe225b2045c172d6bd390bd855f086e3e9d525b46bfe24511431532"
    );
}

#[test]
fn wave28_pure_rust_mlkem768_roundtrip_implicit_rejection_and_zeroize() {
    let kem = PureRustMlKem768;

    // 1. Deterministic KAT repeatability + exact FIPS 203 lengths
    let d = [0x42u8; 32];
    let z = [0x99u8; 32];
    let m = [0x5Au8; 32];
    let (ek1, mut dk1) = kem.keygen_deterministic(&d, &z);
    let (ek2, dk2) = kem.keygen_deterministic(&d, &z);
    assert_eq!(ek1.0.len(), MLKEM768_EK_LEN);
    assert_eq!(dk1.as_bytes().len(), MLKEM768_DK_LEN);
    assert_eq!(ek1, ek2);
    assert_eq!(dk1.as_bytes(), dk2.as_bytes());

    let (ct, mut ss_enc) = kem.encapsulate_deterministic(&ek1, &m).unwrap();
    assert_eq!(ct.0.len(), MLKEM768_CT_LEN);
    assert_eq!(ss_enc.as_bytes().len(), MLKEM768_SS_LEN);

    let ss_dec = kem.decapsulate(&dk1, &ct).unwrap();
    assert_eq!(ss_enc.as_bytes(), ss_dec.as_bytes());

    // 2. Randomized multi-round encaps/decaps
    for _ in 0..4 {
        let (ek, dk) = kem.keygen().unwrap();
        let (ct_r, ss_e) = kem.encapsulate(&ek).unwrap();
        let ss_d = kem.decapsulate(&dk, &ct_r).unwrap();
        assert_eq!(ss_e.as_bytes(), ss_d.as_bytes());
    }

    // 3. FO implicit rejection on tampered ciphertext: never returns original secret
    let mut bad_ct = ct.clone();
    bad_ct.0[0] ^= 0x01;
    let ss_rejected_a = kem.decapsulate(&dk1, &bad_ct).unwrap();
    let ss_rejected_b = kem.decapsulate(&dk1, &bad_ct).unwrap();
    assert_eq!(ss_rejected_a.as_bytes(), ss_rejected_b.as_bytes());
    assert_ne!(ss_rejected_a.as_bytes(), ss_enc.as_bytes());

    // 4. Reject non-canonical encapsulation key (12-bit coeff 0xFFF >= 3329)
    let bad_ek = MlKem768EncapKey(vec![0xFFu8; MLKEM768_EK_LEN]);
    assert!(kem.encapsulate(&bad_ek).is_err());

    // 5. Reject malformed ciphertext length
    assert!(
        kem.decapsulate(&dk1, &MlKem768Ciphertext(vec![0u8; 64]))
            .is_err()
    );

    // 6. Explicit zeroize scrub
    assert!(ss_enc.scrub());
    assert!(dk1.scrub());
}

#[test]
fn wave28_hybrid_pq_handshake_transcript_binding_and_anti_downgrade() {
    let hs = HybridPqHandshake::default();
    let client_id = HybridStaticIdentity::generate().unwrap();
    let server_id = HybridStaticIdentity::generate().unwrap();
    let client_pub = client_id.public_key();
    let server_pub = server_id.public_key();

    let (client_state, client_hello) = hs.client_init(&client_id, server_pub).unwrap();
    assert_eq!(
        client_hello.offered_suite,
        CryptoSuiteId::X25519MlKem768Hybrid
    );
    assert!(client_hello.require_pq);
    assert_eq!(client_hello.client_mlkem_ek.len(), MLKEM768_EK_LEN);

    let (server_pending, server_hello) = hs
        .server_respond(&server_id, client_pub, &client_hello)
        .unwrap();
    assert_eq!(
        server_hello.selected_suite,
        CryptoSuiteId::X25519MlKem768Hybrid
    );
    assert_eq!(server_hello.server_mlkem_ct.len(), MLKEM768_CT_LEN);

    let (mut client_keys, client_finish) = hs
        .client_finish(&client_id, client_state, &server_hello)
        .unwrap();
    let server_keys = hs.server_finish(server_pending, &client_finish).unwrap();

    assert_eq!(client_keys.session_id, server_keys.session_id);
    assert_eq!(client_keys.transcript_hash, server_keys.transcript_hash);
    assert_eq!(
        client_keys.client_to_server_key,
        server_keys.client_to_server_key
    );
    assert_eq!(
        client_keys.server_to_client_key,
        server_keys.server_to_client_key
    );
    assert_eq!(client_keys.exporter_secret, server_keys.exporter_secret);
    assert_ne!(
        client_keys.client_to_server_key,
        client_keys.server_to_client_key
    );
    assert!(client_keys.scrub());

    // Downgrade attack 1: client tries to offer classical X25519
    let (_, mut downgraded_ch) = hs.client_init(&client_id, server_pub).unwrap();
    downgraded_ch.offered_suite = CryptoSuiteId::X25519;
    let err = hs
        .server_respond(&server_id, client_pub, &downgraded_ch)
        .err()
        .unwrap();
    assert_eq!(err.error_code(), "hybrid_pq_downgrade_detected");

    // Downgrade attack 2: client clears require_pq
    let (_, mut nop_ch) = hs.client_init(&client_id, server_pub).unwrap();
    nop_ch.require_pq = false;
    let err = hs
        .server_respond(&server_id, client_pub, &nop_ch)
        .err()
        .unwrap();
    assert_eq!(err.error_code(), "hybrid_pq_downgrade_detected");

    // Downgrade attack 3: MITM rewrites ServerHello selected_suite to classical
    let (cs3, ch3) = hs.client_init(&client_id, server_pub).unwrap();
    let (_, mut sh3) = hs.server_respond(&server_id, client_pub, &ch3).unwrap();
    sh3.selected_suite = CryptoSuiteId::X25519ChaCha20Blake3;
    let err = hs.client_finish(&client_id, cs3, &sh3).err().unwrap();
    assert_eq!(err.error_code(), "hybrid_pq_downgrade_detected");

    // Transcript tampering 4: MITM flips a bit in ML-KEM ciphertext -> Ed25519 sig / MAC fail
    let (cs4, ch4) = hs.client_init(&client_id, server_pub).unwrap();
    let (_, mut sh4) = hs.server_respond(&server_id, client_pub, &ch4).unwrap();
    sh4.server_mlkem_ct[17] ^= 0x80;
    let err = hs.client_finish(&client_id, cs4, &sh4).err().unwrap();
    assert_eq!(err.error_code(), "hybrid_pq_identity_auth_failed");

    // Transcript tampering 5: MITM flips a bit in server_nonce
    let (cs5, ch5) = hs.client_init(&client_id, server_pub).unwrap();
    let (_, mut sh5) = hs.server_respond(&server_id, client_pub, &ch5).unwrap();
    sh5.server_nonce[0] ^= 0x01;
    let err = hs.client_finish(&client_id, cs5, &sh5).err().unwrap();
    assert_eq!(err.error_code(), "hybrid_pq_identity_auth_failed");

    // Transcript tampering 6: forged ClientFinish MAC rejected by server
    let (cs6, ch6) = hs.client_init(&client_id, server_pub).unwrap();
    let (sp6, sh6) = hs.server_respond(&server_id, client_pub, &ch6).unwrap();
    let (_, mut good_finish) = hs.client_finish(&client_id, cs6, &sh6).unwrap();
    good_finish.client_confirm_mac[0] ^= 0xFF;
    let err = hs.server_finish(sp6, &good_finish).err().unwrap();
    assert_eq!(err.error_code(), "hybrid_pq_transcript_confirmation_failed");

    // Transcript tampering 7: forged ClientFinish with bogus signature rejected by server
    let (_, ch7) = hs.client_init(&client_id, server_pub).unwrap();
    let (sp7, _) = hs.server_respond(&server_id, client_pub, &ch7).unwrap();
    let bad_finish = HybridClientFinish {
        client_confirm_mac: [0xAB; 32],
        client_identity_sig: vec![0xCD; 64],
    };
    let err = hs.server_finish(sp7, &bad_finish).err().unwrap();
    assert_eq!(err.error_code(), "hybrid_pq_identity_auth_failed");

    // Low-order X25519 public key rejected
    let (_, mut bad_x_ch) = hs.client_init(&client_id, server_pub).unwrap();
    bad_x_ch.client_x25519_pub = [0u8; 32];
    let err = hs
        .server_respond(&server_id, client_pub, &bad_x_ch)
        .err()
        .unwrap();
    assert_eq!(err.error_code(), "hybrid_pq_invalid_x25519_key");

    // Capability advertisement check
    let caps = protocol_capabilities();
    assert!(
        caps.features
            .contains(&"mlkem768_x25519_hybrid_handshake".to_string())
    );
    assert_eq!(HybridPqPolicy::default(), HybridPqPolicy::RequireHybridPq);
}
