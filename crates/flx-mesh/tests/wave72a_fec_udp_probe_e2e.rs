//! Wave 72A zero-mock real UDP loopback integration tests:
//! 1. Systematic GF(256) `RealtimeFecCodec` 5%–15% loss (including consecutive 2–3 shard bursts)
//!    100% byte-exact recovery + fail-closed malformed input rejection.
//! 2. Real `tokio::net::UdpSocket` (`127.0.0.1:0`) 100-round sequential & concurrent RTT probe
//!    stress + `RealtimeAv` FEC datagram loopback transfer with `p50`/`p99` RTT `< 15ms` and
//!    nonce anti-spoofing/anti-replay enforcement.
//! 3. Real fault-injected UDP path switching (`LanDirect` -> fault -> `P2pPunch` -> `RelayFallback`
//!    -> `LanDirect` recovery) with hysteresis anti-flap and 0-drop reliable control frames.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::time::Duration;

use flx_mesh::{
    FaultableUdpPath, PathProbeObservation, PathSwitchConfig, PathSwitchDecision, PathSwitchEngine,
    PathTier, REALTIME_FEC_MAX_SHARD_BYTES, RealtimeFecCodec, RealtimeFecDatagram,
    RealtimeFecError, RealtimeFecProfile, UdpPathProber, UdpProbePacket, UdpProbeResponder,
};
use tokio::net::UdpSocket;

fn deterministic_shards(k: usize, shard_len: usize, seed: u64) -> Vec<Vec<u8>> {
    let mut state = seed ^ 0x9E37_79B9_7F4A_7C15;
    (0..k)
        .map(|idx| {
            (0..shard_len)
                .map(|j| {
                    state = state
                        .wrapping_mul(6_364_136_223_846_793_005)
                        .wrapping_add(1);
                    ((state >> 32) as u8) ^ (idx as u8).wrapping_mul(31) ^ (j as u8)
                })
                .collect()
        })
        .collect()
}

fn verify_fec_drops(k: usize, m: usize, len: usize, patterns: &[&[usize]]) -> usize {
    let codec = RealtimeFecCodec::with_shards(k, m).expect("valid (k, m)");
    for (round, drops) in patterns.iter().enumerate() {
        let data = deterministic_shards(k, len, 1000 + round as u64);
        let refs: Vec<&[u8]> = data.iter().map(Vec::as_slice).collect();
        let parity = codec.encode_parity(&refs).expect("encode parity");
        assert_eq!(parity.len(), m);
        let rx: Vec<(usize, &[u8])> = data
            .iter()
            .chain(parity.iter())
            .enumerate()
            .filter(|(idx, _)| !drops.contains(idx))
            .map(|(idx, b)| (idx, b.as_slice()))
            .collect();
        assert_eq!(codec.decode_shards(&rx).expect("100% recovery"), data);
    }
    patterns.len()
}

struct LiveSwitchHarness {
    prober: UdpPathProber,
    engine: PathSwitchEngine,
}

impl LiveSwitchHarness {
    async fn probe(
        &mut self,
        tier: PathTier,
        addr: SocketAddr,
        wait: Duration,
    ) -> PathSwitchDecision {
        match self.prober.probe_once(addr, wait).await {
            Ok(s) => self
                .engine
                .observe(PathProbeObservation::from_sample(tier, &s, 0)),
            Err(_) => self.engine.observe(PathProbeObservation::timeout(tier)),
        }
    }
}

#[test]
fn wave72a_fec_loss_recovery_100pct_and_fail_closed_validation() {
    let p0 = RealtimeFecProfile::auto_from_redundancy_bps(0).unwrap();
    let p20 = RealtimeFecProfile::auto_from_redundancy_bps(2_000).unwrap();
    let p37 = RealtimeFecProfile::from_redundancy_bps(8, 3_750).unwrap();
    assert_eq!((p0.data_shards, p0.parity_shards), (10, 0));
    assert_eq!((p20.data_shards, p20.parity_shards), (10, 2));
    assert_eq!((p37.data_shards, p37.parity_shards), (8, 3));

    let ok_10_2 = verify_fec_drops(
        10,
        2,
        1_200,
        &[
            &[],
            &[0],
            &[5],
            &[0, 1],
            &[4, 5],
            &[8, 9],
            &[1, 7],
            &[2, 10],
            &[10, 11],
        ],
    );
    let ok_8_3 = verify_fec_drops(
        8,
        3,
        1_360,
        &[
            &[0, 1, 2],
            &[3, 4, 5],
            &[5, 6, 7],
            &[0, 3, 7],
            &[1, 4, 9],
            &[2, 8, 10],
            &[0, 6],
        ],
    );

    // Zero-parity passthrough (m=0).
    let pass = RealtimeFecCodec::from_redundancy_bps(10, 0).unwrap();
    let raw = deterministic_shards(10, 512, 77);
    let raw_refs: Vec<&[u8]> = raw.iter().map(Vec::as_slice).collect();
    assert!(pass.encode_parity(&raw_refs).unwrap().is_empty());
    let idx_raw: Vec<(usize, &[u8])> = raw.iter().enumerate().map(|(i, v)| (i, &v[..])).collect();
    assert_eq!(pass.decode_shards(&idx_raw).unwrap(), raw);

    // Fail-closed malformed input validation.
    let codec = RealtimeFecCodec::with_shards(4, 2).unwrap();
    let d = deterministic_shards(4, 64, 999);
    assert!(RealtimeFecProfile::new(0, 2).is_err());
    assert!(RealtimeFecProfile::new(17, 2).is_err());
    assert!(RealtimeFecProfile::new(8, 9).is_err());
    assert!(matches!(
        RealtimeFecProfile::auto_from_redundancy_bps(5_001),
        Err(RealtimeFecError::RedundancyOutOfRange { .. })
    ));
    assert!(matches!(
        codec.decode_shards(&[(0, &d[0]), (1, &d[1][..32]), (2, &d[2]), (3, &d[3])]),
        Err(RealtimeFecError::ShardLengthMismatch { .. })
    ));
    assert!(matches!(
        codec.decode_shards(&[(0, &d[0]), (0, &d[0]), (2, &d[2]), (3, &d[3])]),
        Err(RealtimeFecError::DuplicateShardIndex { index: 0 })
    ));
    assert!(matches!(
        codec.decode_shards(&[(0, &d[0]), (1, &d[1]), (2, &d[2]), (6, &d[3])]),
        Err(RealtimeFecError::InvalidShardIndex { index: 6, total: 6 })
    ));
    assert!(matches!(
        codec.decode_shards(&[(0, &d[0]), (1, &d[1]), (2, &d[2])]),
        Err(RealtimeFecError::InsufficientShards {
            received: 3,
            required: 4
        })
    ));
    let huge = vec![1u8; REALTIME_FEC_MAX_SHARD_BYTES + 1];
    assert!(matches!(
        codec.encode_parity(&[&huge, &huge, &huge, &huge]),
        Err(RealtimeFecError::ShardTooLarge { .. })
    ));

    println!(
        "[Wave72A-FEC] groups_tested={} recovered=100.0% (k10m2={ok_10_2}, k8m3={ok_8_3})",
        ok_10_2 + ok_8_3
    );
}

#[tokio::test]
async fn wave72a_real_udp_loopback_sub_15ms_probe_and_realtime_av_fec_datagrams() {
    let responder = UdpProbeResponder::start_loopback().await.unwrap();
    let mut prober = UdpPathProber::bind_loopback().await.unwrap();

    // Inject forged Pong with wrong nonce from a rogue UDP socket -> must be rejected.
    let rogue = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let forged = UdpProbePacket::ping(1, [0xEE; 16], 999).pong_for().encode();
    let prober_addr = prober.local_addr().unwrap();
    rogue.send_to(&forged, prober_addr).await.unwrap();

    let wait = Duration::from_millis(200);
    let seq_stats = prober.probe_batch(responder.listen_addr, 100, wait).await;
    let conc_stats = prober
        .probe_concurrent(responder.listen_addr, 100, 8, wait)
        .await
        .unwrap();

    for (label, st) in [("seq_100", seq_stats), ("conc_100", conc_stats)] {
        assert_eq!((st.received, st.loss_rate_bps), (100, 0), "{label}");
        assert!(
            st.p50_rtt_us < 15_000 && st.p99_rtt_us < 15_000,
            "{label}: {st:?}"
        );
    }
    assert!(seq_stats.spoofed_or_replayed_rejected >= 1);

    // Real UDP loopback RealtimeAv FEC datagram stream with 2 consecutive dropped data shards.
    let av_tx = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let av_rx = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let av_rx_addr = av_rx.local_addr().unwrap();
    let codec = RealtimeFecCodec::auto_from_redundancy_bps(2_000).unwrap();
    let frame_shards = deterministic_shards(10, 1_100, 2026);
    let frame_refs: Vec<&[u8]> = frame_shards.iter().map(Vec::as_slice).collect();
    let parity = codec.encode_parity(&frame_refs).unwrap();

    for (idx, payload) in frame_shards.iter().chain(parity.iter()).enumerate() {
        if idx == 2 || idx == 3 {
            continue;
        }
        let wire = RealtimeFecDatagram {
            group_id: 72,
            shard_index: idx as u8,
            data_shards: 10,
            parity_shards: 2,
            payload: payload.clone(),
        }
        .encode()
        .unwrap();
        av_tx.send_to(&wire, av_rx_addr).await.unwrap();
    }

    let mut received_map: BTreeMap<usize, Vec<u8>> = BTreeMap::new();
    let mut rx_buf = [0u8; 2048];
    while received_map.len() < 10 {
        let (n, _) = tokio::time::timeout(wait, av_rx.recv_from(&mut rx_buf))
            .await
            .expect("realtime AV datagram timeout")
            .unwrap();
        let pkt = RealtimeFecDatagram::decode(&rx_buf[..n]).unwrap();
        assert_eq!(pkt.group_id, 72);
        received_map.insert(pkt.shard_index as usize, pkt.payload);
    }
    let rx_refs: Vec<(usize, &[u8])> = received_map.iter().map(|(&i, b)| (i, &b[..])).collect();
    assert_eq!(codec.decode_shards(&rx_refs).unwrap(), frame_shards);

    println!(
        "[Wave72A-UDP] seq_100 p50={}us ({}ms) p99={}us ({}ms) jitter={}us | conc_100 p50={}us ({}ms) p99={}us ({}ms) | spoof_rejected={}",
        seq_stats.p50_rtt_us,
        seq_stats.p50_rtt_ms,
        seq_stats.p99_rtt_us,
        seq_stats.p99_rtt_ms,
        seq_stats.avg_jitter_us,
        conc_stats.p50_rtt_us,
        conc_stats.p50_rtt_ms,
        conc_stats.p99_rtt_us,
        conc_stats.p99_rtt_ms,
        seq_stats.spoofed_or_replayed_rejected
    );
}

#[tokio::test]
async fn wave72a_path_switch_hysteresis_and_zero_drop_control_queue_over_real_udp() {
    let lan_srv = UdpProbeResponder::start_loopback().await.unwrap();
    let p2p_srv = UdpProbeResponder::start_loopback().await.unwrap();
    let relay_srv = UdpProbeResponder::start_loopback().await.unwrap();
    let lan_leg = FaultableUdpPath::start_loopback(lan_srv.listen_addr)
        .await
        .unwrap();
    let p2p_leg = FaultableUdpPath::start_loopback(p2p_srv.listen_addr)
        .await
        .unwrap();
    let relay_leg = FaultableUdpPath::start_loopback(relay_srv.listen_addr)
        .await
        .unwrap();

    let mut h = LiveSwitchHarness {
        prober: UdpPathProber::bind_loopback().await.unwrap(),
        engine: PathSwitchEngine::new([0x72; 16], PathTier::P2pPunch, PathSwitchConfig::default()),
    };
    let (ok_w, drop_w) = (Duration::from_millis(100), Duration::from_millis(25));
    for i in 1..=3 {
        let cf = h
            .engine
            .enqueue_control(format!("ctrl-{i}").into_bytes())
            .unwrap();
        assert_eq!(cf.seq, i);
    }

    // 1. 3 consecutive <15ms real UDP LAN probes promote P2pPunch -> LanDirect.
    for step in 0..3 {
        let dec = h.probe(PathTier::LanDirect, lan_leg.entry_addr, ok_w).await;
        if step < 2 {
            assert!(matches!(dec, PathSwitchDecision::SuppressedFlap { .. }));
        } else {
            assert!(matches!(
                dec,
                PathSwitchDecision::Switched {
                    from: PathTier::P2pPunch,
                    to: PathTier::LanDirect,
                    ..
                }
            ));
        }
    }
    assert_eq!(h.engine.active_path(), PathTier::LanDirect);

    // 2. Single transient glitch on LanDirect is suppressed by hysteresis (zero oscillation).
    lan_leg.set_blackhole(true);
    let g = h
        .probe(PathTier::LanDirect, lan_leg.entry_addr, drop_w)
        .await;
    assert!(matches!(g, PathSwitchDecision::SuppressedFlap { .. }));
    lan_leg.set_blackhole(false);
    let heal = h.probe(PathTier::LanDirect, lan_leg.entry_addr, ok_w).await;
    assert!(matches!(
        heal,
        PathSwitchDecision::Steady {
            active_path: PathTier::LanDirect
        }
    ));
    assert_eq!(h.engine.telemetry().switches, 1);

    // 3. Sustained real LAN blackhole (3 timeouts) -> seamless failover to P2pPunch.
    lan_leg.set_blackhole(true);
    assert_eq!(
        h.engine
            .enqueue_control(b"ctrl-lan-fault".to_vec())
            .unwrap()
            .seq,
        4
    );
    for _ in 0..3 {
        h.probe(PathTier::LanDirect, lan_leg.entry_addr, drop_w)
            .await;
    }
    assert_eq!(h.engine.active_path(), PathTier::P2pPunch);

    // 4. Sustained real P2P blackhole -> failover to RelayFallback (live relay verified).
    p2p_leg.set_blackhole(true);
    h.probe(PathTier::RelayFallback, relay_leg.entry_addr, ok_w)
        .await;
    for _ in 0..3 {
        h.probe(PathTier::P2pPunch, p2p_leg.entry_addr, drop_w)
            .await;
    }
    assert_eq!(h.engine.active_path(), PathTier::RelayFallback);
    assert_eq!(
        h.engine
            .enqueue_control(b"ctrl-on-relay".to_vec())
            .unwrap()
            .seq,
        5
    );

    // 5. LAN recovers -> 3 consecutive real <15ms probes promote back to LanDirect.
    lan_leg.set_blackhole(false);
    for _ in 0..3 {
        h.probe(PathTier::LanDirect, lan_leg.entry_addr, ok_w).await;
    }
    assert_eq!(h.engine.active_path(), PathTier::LanDirect);

    // All 5 reliable control frames survived every transition in monotonic order (0 drops).
    let pending = h.engine.pending_control_frames();
    assert_eq!(
        pending.iter().map(|f| f.seq).collect::<Vec<_>>(),
        vec![1, 2, 3, 4, 5]
    );
    for f in pending {
        assert_eq!(f.path_epoch, h.engine.path_epoch());
        assert!(h.engine.ack_control(f.seq));
    }

    let tel = h.engine.telemetry();
    assert_eq!(tel.active_path, PathTier::LanDirect);
    assert_eq!(
        (
            tel.switches,
            tel.pending_control_frames,
            tel.delivered_control_frames
        ),
        (4, 0, 5)
    );
    assert!(tel.flaps_suppressed >= 7 && tel.p50_rtt_us < 15_000 && tel.p99_rtt_us < 15_000);
    println!(
        "[Wave72A-Switch] active={} switches={} flaps_suppressed={} p50={}us p99={}us delivered_ctrl={}",
        tel.active_path.as_str(),
        tel.switches,
        tel.flaps_suppressed,
        tel.p50_rtt_us,
        tel.p99_rtt_us,
        tel.delivered_control_frames
    );
}
