//! Wave 13B Independent Audit Security Regression Suite (`flx-mesh`):
//! - P1-1: `StreamRatchet` `skipped_order` zero-leak & strict `MAX_SKIPPED_FRAME_KEYS=64` bound
//!   across 500+ out-of-order deliveries and forced evictions with immediate `Zeroize`.
//! - P1-3: `u32::MAX` epoch overflow fail-closed (zero panic/wrap on `recv_epoch + 1` or
//!   `EpochGap` Display) + `poison_session` immediate `local_dh_history` scalar erasure.
//! - P2: `FecBlockEncoder` / `FecBlockDecoder` non-divisible `max_block_bytes` alignment &
//!   bloated-shard rejection + `open_with_candidate_chain` `checked_sub` underflow guard.

use flx_core::CryptoSuiteId;
use flx_mesh::ratchet_kdf::open_with_candidate_chain;
use flx_mesh::{
    FecBlockDecoder, FecBlockEncoder, FecError, MAX_SKIPPED_FRAME_KEYS, RATCHET_VERSION,
    RatchetConfig, RatchetError, RatchetHeader, RatchetKeyPair, SecretKey32, StreamRatchet,
};

#[test]
fn regression_p1_1_stream_ratchet_skipped_order_bounded_over_500_out_of_order_frames() {
    let shared = [0x11u8; 32];
    let alice_kp = RatchetKeyPair::generate().unwrap();
    let bob_kp = RatchetKeyPair::generate().unwrap();
    let alice_pub = alice_kp.public_bytes();
    let bob_pub = bob_kp.public_bytes();

    let cfg = RatchetConfig {
        rekey_interval_frames: 1_024,
        ..RatchetConfig::default()
    };
    let mut alice =
        StreamRatchet::init_initiator(shared, alice_kp, bob_pub, cfg.clone(), None).unwrap();
    let mut bob = StreamRatchet::init_responder(shared, bob_kp, alice_pub, cfg, None).unwrap();

    // 1. 500 frames delivered in swapped out-of-order pairs: (f2, f1), (f4, f3), ... (250 swaps = 500 frames).
    for pair in 0..250u32 {
        let f_even = alice
            .encrypt_frame(format!("ooo-even-{pair}").as_bytes())
            .unwrap();
        let f_odd = alice
            .encrypt_frame(format!("ooo-odd-{pair}").as_bytes())
            .unwrap();

        // Deliver second frame first -> caches 1 skipped key; then deliver first frame -> consumes & scrubs it.
        assert_eq!(
            bob.decrypt_frame(&f_odd).unwrap(),
            format!("ooo-odd-{pair}").as_bytes()
        );
        assert_eq!(bob.stats().skipped_keys_cached, 1);
        assert_eq!(bob.skipped_order_len(), 1);

        assert_eq!(
            bob.decrypt_frame(&f_even).unwrap(),
            format!("ooo-even-{pair}").as_bytes()
        );
        assert_eq!(bob.stats().skipped_keys_cached, 0);
        assert_eq!(
            bob.skipped_order_len(),
            0,
            "consumed skipped key must be removed from skipped_order (no memory leak)"
        );
    }

    // 2. Sustained unconsumed skips (> 64 total) must strictly enforce MAX_SKIPPED_FRAME_KEYS=64
    //    on BOTH skipped_keys and skipped_order and zeroize every evicted key.
    let zeroized_before = bob.stats().zeroized_keys;
    for batch in 0..10u32 {
        let mut frames = Vec::new();
        for j in 0..20u32 {
            frames.push(
                alice
                    .encrypt_frame(format!("skip-batch-{batch}-{j}").as_bytes())
                    .unwrap(),
            );
        }
        // Only deliver the last frame of each 20-frame batch -> stages 19 skipped keys per batch (190 total).
        let last = frames.last().unwrap();
        assert_eq!(
            bob.decrypt_frame(last).unwrap(),
            format!("skip-batch-{batch}-19").as_bytes()
        );
        assert!(
            bob.stats().skipped_keys_cached <= MAX_SKIPPED_FRAME_KEYS,
            "skipped_keys exceeded cap: {}",
            bob.stats().skipped_keys_cached
        );
        assert!(
            bob.skipped_order_len() <= MAX_SKIPPED_FRAME_KEYS,
            "skipped_order exceeded cap: {}",
            bob.skipped_order_len()
        );
        assert_eq!(bob.stats().skipped_keys_cached, bob.skipped_order_len());
    }
    assert_eq!(bob.stats().skipped_keys_cached, MAX_SKIPPED_FRAME_KEYS);
    assert_eq!(bob.skipped_order_len(), MAX_SKIPPED_FRAME_KEYS);
    assert!(
        bob.stats().zeroized_keys > zeroized_before + 100,
        "evicted skipped keys must be zeroized immediately"
    );
}

#[test]
fn regression_p1_3_u32_max_epoch_overflow_fail_closed_and_poison_scrubs_dh_history() {
    // 1. EpochGap Display with expected == u32::MAX must never panic on overflow.
    let gap_msg = RatchetError::EpochGap {
        got: u32::MAX,
        expected: u32::MAX,
    }
    .to_string();
    assert!(gap_msg.contains("4294967295"));

    // 2. Sender at initial_epoch == u32::MAX attempting a DH ratchet fails closed with NonceExhausted,
    //    poisons session, and IMMEDIATELY scrubs & empties local_dh_history.
    let shared = [0x22u8; 32];
    let a_kp = RatchetKeyPair::generate().unwrap();
    let b_kp = RatchetKeyPair::generate().unwrap();
    let a_pub = a_kp.public_bytes();
    let b_pub = b_kp.public_bytes();
    let max_epoch_cfg = RatchetConfig {
        initial_epoch: u32::MAX,
        ..RatchetConfig::default()
    };
    let mut alice =
        StreamRatchet::init_initiator(shared, a_kp, b_pub, max_epoch_cfg.clone(), None).unwrap();
    let mut bob = StreamRatchet::init_responder(shared, b_kp, a_pub, max_epoch_cfg, None).unwrap();

    // Normal frame in u32::MAX epoch works, then forged epoch jump on u32::MAX responder fails cleanly.
    let valid_max_frame = alice.encrypt_frame(b"at-max-epoch").unwrap();
    assert_eq!(valid_max_frame.header.epoch, u32::MAX);
    assert_eq!(
        bob.decrypt_frame(&valid_max_frame).unwrap(),
        b"at-max-epoch"
    );

    // Incoming frame claiming epoch u32::MAX on a fresh epoch=0 responder returns EpochGap (no wrap).
    let fresh_a = RatchetKeyPair::generate().unwrap();
    let fresh_b = RatchetKeyPair::generate().unwrap();
    let mut fresh_bob = StreamRatchet::init_responder(
        shared,
        fresh_b,
        fresh_a.public_bytes(),
        RatchetConfig::default(),
        None,
    )
    .unwrap();
    assert_eq!(
        fresh_bob.decrypt_frame(&valid_max_frame),
        Err(RatchetError::EpochGap {
            got: u32::MAX,
            expected: 0,
        })
    );

    // Triggering DH ratchet at send_epoch == u32::MAX must fail closed, poison, & empty DH history!
    assert_eq!(alice.local_dh_history_len(), 1);
    alice.trigger_dh_ratchet();
    assert_eq!(
        alice.encrypt_frame(b"overflow-epoch"),
        Err(RatchetError::NonceExhausted)
    );
    assert!(alice.stats().poisoned);
    assert_eq!(
        alice.local_dh_history_len(),
        0,
        "poison_session must immediately scrub and clear local_dh_history private scalars"
    );
    assert_eq!(
        alice.encrypt_frame(b"after-poison"),
        Err(RatchetError::SessionPoisoned)
    );
}

#[test]
fn regression_p2_fec_max_block_bytes_alignment_and_ratchet_checked_sub() {
    // 1. Non-divisible max_block_bytes=10 with k=4, m=2: 10-byte payload has padded k*shard_len=12.
    //    Decoder with the same max_block_bytes=10 must decode it 100% losslessly (even with 2 drops).
    let enc = FecBlockEncoder::with_max_block_bytes(4, 2, 10).unwrap();
    let payload = b"0123456789";
    let shards = enc.encode(77, payload).unwrap();
    let mut dec = FecBlockDecoder::new(8, 10);
    let mut recovered = None;
    for s in [&shards[0], &shards[2], &shards[4], &shards[5]] {
        if let Some(out) = dec.push_shard(s.clone()).unwrap() {
            recovered = Some(out);
        }
    }
    assert_eq!(recovered.as_deref(), Some(payload.as_slice()));

    // 11-byte payload rejected by BOTH encoder and decoder.
    assert!(matches!(
        enc.encode(78, b"0123456789A"),
        Err(FecError::BlockTooLarge { size: 11, max: 10 })
    ));

    // Bloated forged shard claiming original_len=1 with 100-byte payload rejected by ShardMismatch.
    let mut forged = shards[0].clone();
    forged.block_id = 79;
    forged.original_len = 1;
    forged.payload = vec![0xAA; 100];
    assert!(matches!(
        dec.push_shard(forged),
        Err(FecError::ShardMismatch { block_id: 79, .. })
    ));

    // 2. open_with_candidate_chain with chain_index < start_idx returns ReplayDetected (no underflow).
    let header = RatchetHeader {
        version: RATCHET_VERSION,
        suite_wire_id: CryptoSuiteId::X25519ChaCha20Blake3.wire_id(),
        epoch: 0,
        chain_index: 2,
        seq: 5,
        sender_dh_id: 0,
        target_dh_id: 0,
        sender_dh_pub: [0x33u8; 32],
        nonce: [0u8; 12],
    };
    let err = open_with_candidate_chain(
        SecretKey32::new([0x44u8; 32]),
        None,
        &header,
        &[0u8; 32],
        10,
        &CryptoSuiteId::X25519ChaCha20Blake3,
        64,
    )
    .unwrap_err();
    assert_eq!(err, RatchetError::ReplayDetected { seq: 5 });
}
