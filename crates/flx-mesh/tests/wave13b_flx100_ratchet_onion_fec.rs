//! Wave 13B Zero-Mock FLX-100 Century Protocol Stack Integration Suite (`flx-mesh`):
//! 1. L3 Continuous Double Ratchet (`StreamRatchet`): 1,000-frame continuous encryption with
//!    auto DH rekey every 256 frames, `zeroize::Zeroize` key erasure, PQ-hybrid slot, out-of-order
//!    + replay + tamper rejection, and 96-bit nonce overflow fail-closed.
//! 2. L4 3-Hop Separation-of-Powers Onion Routing (`OnionRouter`): Entry -> Relay -> Exit peeling,
//!    strict metadata blindness, and single-byte tamper / reflection rejection.
//! 3. L5 GF(256) Cauchy FEC (`k=4, m=2`) Multipath Erasure Coding: 33% loss (severed path)
//!    zero-retransmit 100% lossless recovery across all C(6,2)=15 loss patterns, 50% loss clean
//!    error (zero garbage), corruption catch, and bounded LRU cache DoS defense.

use flx_core::CryptoSuiteId;
use flx_mesh::{
    DEFAULT_REKEY_INTERVAL_FRAMES, FecBlockDecoder, FecBlockEncoder, FecError, OnionError,
    OnionNodeKeypair, OnionRouter, PeelOutcome, RatchetConfig, RatchetError, RatchetFrame,
    RatchetKeyPair, SecretKey32, StreamRatchet, gf_inv, gf_mul,
};

#[test]
fn l3_double_ratchet_1000_frames_rekey_zeroize_replay_and_nonce_fail_closed() {
    let shared = [0x42u8; 32];
    let alice_kp = RatchetKeyPair::generate().unwrap();
    let bob_kp = RatchetKeyPair::generate().unwrap();
    let alice_pub = alice_kp.public_bytes();
    let bob_pub = bob_kp.public_bytes();

    let mut alice =
        StreamRatchet::init_initiator(shared, alice_kp, bob_pub, RatchetConfig::default(), None)
            .unwrap();
    let mut bob =
        StreamRatchet::init_responder(shared, bob_kp, alice_pub, RatchetConfig::default(), None)
            .unwrap();

    // Verify explicit SecretKey32::scrub zeroizes raw key bytes to all-zero.
    let mut ephemeral_secret = SecretKey32::new([0xA5u8; 32]);
    assert!(ephemeral_secret.scrub());
    assert_eq!(ephemeral_secret.as_bytes(), &[0u8; 32]);

    // 1. Continuous 1,000-frame stream with automatic DH rekey every 256 frames.
    let mut saved_frame_10 = None;
    let mut saved_frame_990 = None;
    let mut prev_same_plain_ct = Vec::new();
    for i in 1u64..=1_000 {
        let msg = if i <= 2 {
            b"identical-plaintext-probe".to_vec()
        } else {
            format!("flx100-ratchet-frame-{i:04}").into_bytes()
        };
        let frame = alice.encrypt_frame(&msg).unwrap();
        assert_eq!(
            frame.header.suite(),
            Some(CryptoSuiteId::X25519ChaCha20Blake3)
        );
        let decoded_frame = RatchetFrame::from_bytes(&frame.to_bytes()).unwrap();
        assert_eq!(decoded_frame, frame);

        if i == 1 {
            prev_same_plain_ct = frame.ciphertext.clone();
        } else if i == 2 {
            assert_ne!(
                frame.ciphertext, prev_same_plain_ct,
                "per-frame derived key + unique nonce must produce distinct ciphertexts"
            );
        }
        if i == 10 {
            saved_frame_10 = Some(frame.clone());
        }
        if i == 990 {
            saved_frame_990 = Some(frame.clone());
        }

        let plain = bob.decrypt_frame(&decoded_frame).unwrap();
        assert_eq!(plain, msg);
    }

    let a_stats = alice.stats();
    let b_stats = bob.stats();
    assert_eq!(a_stats.frames_sent, 1_000);
    assert_eq!(b_stats.frames_received, 1_000);
    assert_eq!(DEFAULT_REKEY_INTERVAL_FRAMES, 256);
    assert_eq!(a_stats.send_epoch, 3);
    assert_eq!(b_stats.recv_epoch, 3);
    assert_eq!(a_stats.dh_rekeys_sent, 3);
    assert_eq!(b_stats.dh_rekeys_received, 3);
    assert!(a_stats.zeroized_keys >= 2_000);
    assert!(b_stats.zeroized_keys >= 2_000);

    // 2. Replay, stale window, & single-bit tamper rejection (must NOT corrupt session!).
    assert!(matches!(
        bob.decrypt_frame(saved_frame_990.as_ref().unwrap()),
        Err(RatchetError::ReplayDetected { seq: 990 })
    ));
    assert!(matches!(
        bob.decrypt_frame(saved_frame_10.as_ref().unwrap()),
        Err(RatchetError::OutOfWindow { seq: 10, .. })
    ));

    let f1001 = alice.encrypt_frame(b"after-replay-check").unwrap();
    let mut tampered = f1001.clone();
    tampered.ciphertext[0] ^= 0x01;
    assert_eq!(bob.decrypt_frame(&tampered), Err(RatchetError::AuthFailed));
    let mut header_tampered = f1001.clone();
    header_tampered.header.epoch ^= 1;
    assert!(bob.decrypt_frame(&header_tampered).is_err());
    assert_eq!(bob.decrypt_frame(&f1001).unwrap(), b"after-replay-check");

    // 3. Explicit DH ratchet + PQ-hybrid (`X25519MlKem1024Hybrid`) evolution slot.
    let pq_shared = [0x99u8; 32];
    let pq_a_kp = RatchetKeyPair::generate().unwrap();
    let pq_b_kp = RatchetKeyPair::generate().unwrap();
    let pq_cfg = RatchetConfig {
        suite: CryptoSuiteId::X25519MlKem1024Hybrid,
        rekey_interval_frames: 64,
        initial_send_nonce: [0u8; 12],
    };
    let mut pq_alice = StreamRatchet::init_initiator(
        shared,
        pq_a_kp,
        pq_b_kp.public_bytes(),
        pq_cfg.clone(),
        Some(pq_shared),
    )
    .unwrap();
    let mut pq_bob = StreamRatchet::init_responder(
        shared,
        pq_b_kp,
        pq_alice
            .encrypt_frame(b"warmup")
            .unwrap()
            .header
            .sender_dh_pub,
        pq_cfg,
        Some(pq_shared),
    )
    .unwrap();
    pq_alice.stage_pq_hybrid_secret([0x77u8; 32]);
    pq_bob.stage_pq_hybrid_secret([0x77u8; 32]);
    pq_alice.trigger_dh_ratchet();
    let pq_frame = pq_alice.encrypt_frame(b"pq-mlkem1024-hybrid-ok").unwrap();
    assert_eq!(
        pq_frame.header.suite(),
        Some(CryptoSuiteId::X25519MlKem1024Hybrid)
    );
    assert_eq!(pq_frame.header.epoch, 1);
    assert_eq!(
        pq_bob.decrypt_frame(&pq_frame).unwrap(),
        b"pq-mlkem1024-hybrid-ok"
    );

    // 4. 96-bit nonce overflow fail-closed (Wave 12A redline).
    let near_max_nonce = [
        0xFE, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
    ];
    let n_kp1 = RatchetKeyPair::generate().unwrap();
    let n_kp2 = RatchetKeyPair::generate().unwrap();
    let mut limited = StreamRatchet::init_initiator(
        shared,
        n_kp1,
        n_kp2.public_bytes(),
        RatchetConfig {
            initial_send_nonce: near_max_nonce,
            ..RatchetConfig::default()
        },
        None,
    )
    .unwrap();
    assert!(limited.encrypt_frame(b"last-safe-nonce").is_ok());
    assert_eq!(
        limited.encrypt_frame(b"must-fail-closed"),
        Err(RatchetError::NonceExhausted)
    );
    assert!(limited.stats().poisoned);
    assert_eq!(
        limited.encrypt_frame(b"remains-poisoned"),
        Err(RatchetError::SessionPoisoned)
    );
}

#[test]
fn l4_three_hop_onion_blind_routing_isolation_and_tamper_rejection() {
    let entry = OnionNodeKeypair::generate("entry-sg").unwrap();
    let relay = OnionNodeKeypair::generate("relay-jp").unwrap();
    let exit = OnionNodeKeypair::generate("exit-ch").unwrap();

    let final_target = "vault.example.internal:8443";
    let secret_payload = b"classified-flx100-three-hop-blind-payload-9911";

    let circuit = [
        entry.spec("relay-jp.flx.mesh:443"),
        relay.spec("exit-ch.flx.mesh:443"),
        exit.spec("unused-exit-next"),
    ];
    let outer = OnionRouter::wrap(&circuit, final_target, secret_payload).unwrap();

    // Negative controls: Relay & Exit cannot peel Entry's outer layer; single-byte tamper rejected.
    assert_eq!(
        OnionRouter::peel(&relay, &outer),
        Err(OnionError::HopMismatch)
    );
    assert_eq!(
        OnionRouter::peel(&exit, &outer),
        Err(OnionError::HopMismatch)
    );
    let mut bad_ct = outer.clone();
    bad_ct.ciphertext[0] ^= 0x80;
    assert_eq!(
        OnionRouter::peel(&entry, &bad_ct),
        Err(OnionError::AuthFailed)
    );
    let mut bad_nonce = outer.clone();
    bad_nonce.nonce[11] ^= 0x01;
    assert_eq!(
        OnionRouter::peel(&entry, &bad_nonce),
        Err(OnionError::AuthFailed)
    );

    // Hop 1 (Entry): sees ONLY next_hop=relay, blind to final_target and payload.
    let after_entry = match OnionRouter::peel(&entry, &outer).unwrap() {
        PeelOutcome::Forward {
            next_hop,
            inner_packet,
        } => {
            assert_eq!(next_hop, "relay-jp.flx.mesh:443");
            let inner_wire = inner_packet.to_bytes();
            assert!(!contains_subslice(&inner_wire, final_target.as_bytes()));
            assert!(!contains_subslice(&inner_wire, secret_payload));
            assert_eq!(
                OnionRouter::peel(&entry, &inner_packet),
                Err(OnionError::HopMismatch)
            );
            inner_packet
        }
        PeelOutcome::DeliverExit { .. } => panic!("entry must not be exit"),
    };

    // Hop 2 (Relay): sees ONLY next_hop=exit, blind to initiator, final_target, and payload.
    let after_relay = match OnionRouter::peel(&relay, &after_entry).unwrap() {
        PeelOutcome::Forward {
            next_hop,
            inner_packet,
        } => {
            assert_eq!(next_hop, "exit-ch.flx.mesh:443");
            let inner_wire = inner_packet.to_bytes();
            assert!(!contains_subslice(&inner_wire, final_target.as_bytes()));
            assert!(!contains_subslice(&inner_wire, secret_payload));
            assert_eq!(
                OnionRouter::peel(&relay, &inner_packet),
                Err(OnionError::HopMismatch)
            );
            inner_packet
        }
        PeelOutcome::DeliverExit { .. } => panic!("relay must not be exit"),
    };

    // Hop 3 (Exit): recovers exact final_target & payload with zero initiator identity.
    match OnionRouter::peel(&exit, &after_relay).unwrap() {
        PeelOutcome::DeliverExit {
            final_target: got_target,
            payload: got_payload,
        } => {
            assert_eq!(got_target, final_target);
            assert_eq!(got_payload, secret_payload);
        }
        PeelOutcome::Forward { .. } => panic!("exit must deliver"),
    }

    // Circuit validation negative controls: 0 hops, 4 hops, duplicate hop, reflection.
    assert_eq!(
        OnionRouter::wrap(&[], final_target, secret_payload),
        Err(OnionError::InvalidHopCount(0))
    );
    let extra = OnionNodeKeypair::generate("hop4").unwrap();
    assert_eq!(
        OnionRouter::wrap(
            &[
                entry.spec("a"),
                relay.spec("b"),
                exit.spec("c"),
                extra.spec("d"),
            ],
            final_target,
            secret_payload,
        ),
        Err(OnionError::InvalidHopCount(4))
    );
    assert_eq!(
        OnionRouter::wrap(
            &[entry.spec("a"), entry.spec("b")],
            final_target,
            secret_payload
        ),
        Err(OnionError::DuplicateHop)
    );
    let mut reflected = outer.clone();
    reflected.ephemeral_pub = entry.public_key_bytes();
    assert_eq!(
        OnionRouter::peel(&entry, &reflected),
        Err(OnionError::ReflectionDetected)
    );
}

#[test]
fn l5_gf256_fec_k4_m2_multipath_33pct_loss_recovery_and_bounded_cache() {
    for a in 1u8..=255 {
        assert_eq!(gf_mul(a, gf_inv(a)), 1, "GF(256) inverse failed for {a}");
    }

    let enc = FecBlockEncoder::new(4, 2).unwrap();
    let original: Vec<u8> = (0..13_337usize)
        .map(|i| ((i * 131 + 17) & 0xFF) as u8)
        .collect();
    let shards = enc.encode(42, &original).unwrap();
    assert_eq!(shards.len(), 6);
    assert_eq!(shards.iter().filter(|s| s.is_parity()).count(), 2);

    // Heterogeneous path cut: sever 1 of 3 paths (2/6 shards = 33.3% loss) -> 100% recovery.
    let paths_3 = FecBlockEncoder::stripe_across_paths(shards.clone(), 3);
    let mut surviving = Vec::new();
    surviving.extend_from_slice(&paths_3[0]);
    surviving.extend_from_slice(&paths_3[2]);
    assert_eq!(surviving.len(), 4);
    assert_eq!(
        FecBlockDecoder::decode_block(&surviving, 4).unwrap(),
        original
    );

    // Exhaustive check across ALL C(6, 2) = 15 pairs of dropped shards (33.3% loss).
    for drop_a in 0..6usize {
        for drop_b in (drop_a + 1)..6usize {
            let subset: Vec<_> = shards
                .iter()
                .enumerate()
                .filter(|&(i, _)| i != drop_a && i != drop_b)
                .map(|(_, s)| s.clone())
                .collect();
            assert_eq!(
                FecBlockDecoder::decode_block(&subset, 4).unwrap(),
                original,
                "FEC failed when dropping ({drop_a}, {drop_b})"
            );
        }
    }

    // Lose 3/6 shards (50% loss > m=2): MUST return InsufficientShards, never garbage bytes.
    assert_eq!(
        FecBlockDecoder::decode_block(&shards[..3], 4),
        Err(FecError::InsufficientShards {
            block_id: 42,
            received: 3,
            required: 4,
        })
    );

    // Corrupted shard byte caught by BLAKE3 integrity verification.
    let mut corrupted = vec![
        shards[0].clone(),
        shards[1].clone(),
        shards[4].clone(),
        shards[5].clone(),
    ];
    corrupted[2].payload[0] ^= 0xFF;
    assert_eq!(
        FecBlockDecoder::decode_block(&corrupted, 4),
        Err(FecError::IntegrityCheckFailed { block_id: 42 })
    );

    // Bounded in-flight block cache prevents incomplete-fragment OOM DoS.
    let mut dec = FecBlockDecoder::new(16, 64 * 1024);
    for bid in 1u64..=200 {
        let mut s = shards[0].clone();
        s.block_id = bid;
        assert_eq!(dec.push_shard(s).unwrap(), None);
    }
    let st = dec.stats();
    assert_eq!(st.inflight_blocks, 16);
    assert_eq!(st.evicted_incomplete_blocks, 184);
}

fn contains_subslice(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && haystack.windows(needle.len()).any(|w| w == needle)
}
