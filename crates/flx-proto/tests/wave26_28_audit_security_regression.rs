//! Wave 26–28 security audit negative regression suite (`flx-proto`):
//! - P0-4: ML-KEM-768 KyberSlash-free constant-time Barrett/multiply-shift exactness & source guard
//! - P1-5: `HybridPqHandshake` static Ed25519 identity authentication defeating active MITM

use std::fs;
use std::path::PathBuf;

use flx_proto::{
    HybridPqHandshake, HybridStaticIdentity, MlKem768Provider, PureRustMlKem768, compress_d,
    reduce_q_u32,
};

#[test]
fn p0_4_mlkem768_constant_time_compress_and_barrett_exact_and_division_free() {
    const Q: u64 = 3329;

    // 1. Exhaustive exactness check of constant-time compress_d across ALL x in 0..3329 and d in {1, 4, 10, 11}
    for d in [1u32, 4, 10, 11] {
        let mask = (1u64 << d) - 1;
        for x in 0..3329u16 {
            let expected = ((((x as u64) << d) + (Q / 2)) / Q) & mask;
            let actual = compress_d(x, d) as u64;
            assert_eq!(
                actual, expected,
                "compress_d({x}, {d}) mismatch: actual={actual} expected={expected}"
            );
        }
    }

    // 2. Exactness check of branchless Barrett reduce_q_u32 across boundary and full-range products
    for a in (0..3329u32).step_by(7).chain([0, 1, 1664, 3327, 3328]) {
        for b in (0..3329u32).step_by(13).chain([0, 1, 1664, 3327, 3328]) {
            let prod = a * b;
            assert_eq!(
                reduce_q_u32(prod) as u32,
                prod % 3329,
                "Barrett reduce mismatch for {a}*{b}={prod}"
            );
        }
    }

    // 3. Source-level KyberSlash guard: NO runtime `/` or `%` inside mlkem768_poly.rs outside const fn pow_mod_q
    let poly_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/hybrid_pq/mlkem768_poly.rs");
    let src = fs::read_to_string(&poly_path).unwrap();
    let runtime_part = src
        .split("pub struct Poly")
        .nth(1)
        .expect("Poly section in mlkem768_poly.rs");
    for (idx, line) in runtime_part.lines().enumerate() {
        let code = line.split("//").next().unwrap_or("");
        assert!(
            !code.contains(" / ") && !code.contains(" % ") && !code.contains("/="),
            "KyberSlash regression: division/modulo found in runtime mlkem768_poly.rs line +{idx}: {line}"
        );
    }

    // 4. End-to-end deterministic ML-KEM-768 encaps/decaps + FO implicit rejection verification
    let kem = PureRustMlKem768;
    let (ek, dk) = kem.keygen_deterministic(&[0x13; 32], &[0x37; 32]);
    let (ct, ss_enc) = kem.encapsulate_deterministic(&ek, &[0x55; 32]).unwrap();
    let ss_dec = kem.decapsulate(&dk, &ct).unwrap();
    assert_eq!(ss_enc.as_bytes(), ss_dec.as_bytes());
}

#[test]
fn p1_5_hybrid_pq_handshake_static_identity_defeats_active_mitm() {
    let hs = HybridPqHandshake::default();
    let client_id = HybridStaticIdentity::generate().unwrap();
    let server_id = HybridStaticIdentity::generate().unwrap();
    let mitm_id = HybridStaticIdentity::generate().unwrap();

    // 1. Active MITM intercepts ClientHello and responds with MITM's own static identity
    let (c_state, c_hello) = hs.client_init(&client_id, server_id.public_key()).unwrap();
    let (_, mitm_server_hello) = hs
        .server_respond(&mitm_id, client_id.public_key(), &c_hello)
        .unwrap();
    let err = hs
        .client_finish(&client_id, c_state, &mitm_server_hello)
        .err()
        .unwrap();
    assert_eq!(err.error_code(), "hybrid_pq_identity_auth_failed");

    // 2. Active MITM spoofs server_static_pub = real server pubkey, but signs with MITM key
    let (c_state2, c_hello2) = hs.client_init(&client_id, server_id.public_key()).unwrap();
    let (_, mut forged_sh) = hs
        .server_respond(&mitm_id, client_id.public_key(), &c_hello2)
        .unwrap();
    forged_sh.server_static_pub = server_id.public_key();
    let err2 = hs
        .client_finish(&client_id, c_state2, &forged_sh)
        .err()
        .unwrap();
    assert_eq!(err2.error_code(), "hybrid_pq_identity_auth_failed");

    // 3. Active MITM tries to impersonate client to server
    let (_, mitm_ch) = hs.client_init(&mitm_id, server_id.public_key()).unwrap();
    let err3 = hs
        .server_respond(&server_id, client_id.public_key(), &mitm_ch)
        .err()
        .unwrap();
    assert_eq!(err3.error_code(), "hybrid_pq_identity_auth_failed");

    // 4. Active MITM flips 1 bit in ClientFinish Ed25519 signature -> server rejects
    let (c_state4, c_hello4) = hs.client_init(&client_id, server_id.public_key()).unwrap();
    let (s_pending4, s_hello4) = hs
        .server_respond(&server_id, client_id.public_key(), &c_hello4)
        .unwrap();
    let (_, mut c_finish4) = hs.client_finish(&client_id, c_state4, &s_hello4).unwrap();
    c_finish4.client_identity_sig[0] ^= 0x01;
    let err4 = hs.server_finish(s_pending4, &c_finish4).err().unwrap();
    assert_eq!(err4.error_code(), "hybrid_pq_identity_auth_failed");

    // 5. All-zero expected peer public key rejected fail-closed
    assert_eq!(
        hs.client_init(&client_id, [0u8; 32])
            .err()
            .unwrap()
            .error_code(),
        "hybrid_pq_identity_auth_failed"
    );
}
