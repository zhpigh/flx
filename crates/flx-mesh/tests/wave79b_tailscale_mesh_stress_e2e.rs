//! Wave 79B zero-mock real-UDP E2E & stress verification suite:
//! 1. Relay-first (0s) -> background UDP hole-punch -> hysteresis auto-upgrade to Direct (<15ms)
//!    -> single-glitch anti-flap -> ms-level fallback back to Relay -> recovery, with 0 dropped
//!    and 0 reordered reliable control frames (`sen` long-lived session continuity).
//! 2. `mgo` remote desktop 50-block continuous GF(256) FEC stream over real loopback UDP sockets
//!    under >=10% random shard loss with 100.0% byte-exact reconstruction + latency/throughput.
//! 3. Multi-circle cryptographic/routing hard isolation + per-circle Exit Node auto-failover
//!    (offline/revoked failover within circle, zero cross-circle leakage, fail-closed exhaustion).

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use flx_core::Actor;
use flx_mesh::{
    CircleExitFailover, CircleExitVerdict, CircleManager, CrossCircleDenyReason,
    CrossCircleVerdict, DirectUpgradeConfig, DirectUpgradeTelemetry, ExitDenyReason,
    ExitFailoverReason, FaultableDirectUdpProxy, FaultableUdpPath, PERSONAL_CIRCLE_ID, PathTier,
    RealtimeFecCodec, RealtimeFecDatagram, RelayDirectUpgradeSession, UdpControlPeer,
    VpnSharePolicy,
};
use tokio::net::UdpSocket;

async fn wait_for_path(
    session: &RelayDirectUpgradeSession,
    want: PathTier,
    max_wait: Duration,
) -> DirectUpgradeTelemetry {
    let deadline = Instant::now() + max_wait;
    loop {
        let tel = session.telemetry().await.unwrap();
        if tel.active_path == want {
            return tel;
        }
        assert!(
            Instant::now() < deadline,
            "timeout waiting for {want:?}: {tel:?}"
        );
        tokio::time::sleep(Duration::from_millis(8)).await;
    }
}

async fn send_range(
    session: &RelayDirectUpgradeSession,
    range: std::ops::RangeInclusive<u64>,
    tag: &str,
    pace_ms: u64,
    expected: &mut Vec<Vec<u8>>,
) -> Vec<PathTier> {
    let mut paths = Vec::new();
    for seq in range {
        let payload = format!("sen-ctrl-{seq:02}-{tag}").into_bytes();
        let rcpt = session.send_control(payload.clone()).await.unwrap();
        assert_eq!(rcpt.seq, seq);
        paths.push(rcpt.acked_on_path);
        expected.push(payload);
        if pace_ms > 0 {
            tokio::time::sleep(Duration::from_millis(pace_ms)).await;
        }
    }
    paths
}

#[tokio::test]
async fn wave79b_relay_to_direct_auto_upgrade_and_fallback_zero_drop() {
    let session_id = [0x79u8; 16];
    let peer = UdpControlPeer::start_loopback(session_id).await.unwrap();
    let relay = FaultableUdpPath::start_loopback(peer.listen_addr)
        .await
        .unwrap();
    let direct = FaultableDirectUdpProxy::start_loopback(peer.listen_addr, true)
        .await
        .unwrap();
    let session = RelayDirectUpgradeSession::start_loopback(
        session_id,
        relay.entry_addr,
        direct.entry_addr,
        DirectUpgradeConfig::default(),
    )
    .await
    .unwrap();

    let mut exp = Vec::with_capacity(60);
    let wait = Duration::from_secs(2);

    // Phase 1: 0s Relay first-connect while Direct is blackholed (frames 1..=15).
    let p1 = send_range(&session, 1..=15, "relay", 0, &mut exp).await;
    assert!(p1.iter().all(|&p| p == PathTier::RelayFallback));
    let t1 = session.telemetry().await.unwrap();
    assert_eq!(t1.active_path, PathTier::RelayFallback);
    assert!(t1.relay_frames_sent >= 15);

    // Phase 2: Open Direct -> background UDP hole-punch auto-promotes with hysteresis.
    direct.set_blackhole(false);
    send_range(&session, 16..=30, "upgrade", 4, &mut exp).await;
    let t2 = wait_for_path(&session, PathTier::LanDirect, wait).await;
    assert!(t2.promotions >= 1 && t2.flaps_suppressed >= 2);
    assert!(t2.direct_p99_rtt_us < 15_000, "direct p99 >= 15ms: {t2:?}");

    // Phase 3: Single transient Direct probe loss is suppressed by hysteresis (no downgrade).
    direct.drop_next_probes(1);
    send_range(&session, 31..=35, "glitch", 12, &mut exp).await;
    let t3 = session.telemetry().await.unwrap();
    assert_eq!((t3.active_path, t3.fallbacks), (PathTier::LanDirect, 0));

    // Phase 4: Cut Direct -> millisecond-level fallback back to Relay (0 drops).
    direct.set_blackhole(true);
    send_range(&session, 36..=50, "fallback", 4, &mut exp).await;
    let t4 = wait_for_path(&session, PathTier::RelayFallback, wait).await;
    assert!(t4.fallbacks >= 1 && t4.last_fallback_ms.is_some_and(|ms| ms < 500));

    // Phase 5: Re-open Direct -> auto-upgrades back to LanDirect (frames 51..=60).
    direct.set_blackhole(false);
    send_range(&session, 51..=60, "recover", 6, &mut exp).await;
    let tf = wait_for_path(&session, PathTier::LanDirect, wait).await;
    assert!(tf.promotions >= 2 && tf.direct_p99_rtt_us < 15_000);
    assert_eq!(
        (tf.delivered_control_frames, tf.pending_control_frames),
        (60, 0)
    );

    let delivered = peer.delivered_frames().await;
    assert_eq!(delivered.len(), 60);
    for (idx, frame) in delivered.iter().enumerate() {
        assert_eq!(frame.seq, (idx + 1) as u64);
        assert_eq!(frame.payload, exp[idx]);
    }
    println!(
        "[Wave79B-Upgrade] delivered=60/60 lost=0 reordered=0 promotions={} fallbacks={} flaps_suppressed={} direct_p50={}us direct_p99={}us last_fallback={}ms retransmits={}",
        tf.promotions,
        tf.fallbacks,
        tf.flaps_suppressed,
        tf.direct_p50_rtt_us,
        tf.direct_p99_rtt_us,
        tf.last_fallback_ms.unwrap_or(0),
        tf.control_retransmits
    );
}

#[tokio::test]
async fn wave79b_mgo_remote_desktop_10pct_loss_gf256_fec_50_blocks_stress() {
    const BLOCKS: usize = 50;
    const DATA_SHARDS: usize = 10;
    const PARITY_SHARDS: usize = 3;
    const TOTAL_SHARDS: usize = DATA_SHARDS + PARITY_SHARDS;
    const SHARD_LEN: usize = 1_200;

    let codec = RealtimeFecCodec::with_shards(DATA_SHARDS, PARITY_SHARDS).unwrap();
    let tx = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let rx = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let rx_addr = rx.local_addr().unwrap();

    let mut prng: u64 = 0x79B0_CAFE_D00D_BEEF;
    let mut next_u64 = || -> u64 {
        prng ^= prng << 13;
        prng ^= prng >> 7;
        prng ^= prng << 17;
        prng
    };

    let (mut sent_shards, mut dropped_shards) = (0usize, 0usize);
    let (mut enc_total_us, mut dec_total_us) = (0u64, 0u64);
    let mut rx_buf = [0u8; 2048];
    let overall_start = Instant::now();

    for block_idx in 0..BLOCKS {
        let orig: Vec<Vec<u8>> = (0..DATA_SHARDS)
            .map(|s| {
                (0..SHARD_LEN)
                    .map(|b| ((block_idx * 37 + s * 17 + b * 13) & 0xFF) as u8)
                    .collect()
            })
            .collect();
        let orig_refs: Vec<&[u8]> = orig.iter().map(Vec::as_slice).collect();

        let t_enc = Instant::now();
        let parity = codec.encode_parity(&orig_refs).unwrap();
        enc_total_us += t_enc.elapsed().as_micros() as u64;

        // Seeded PRNG >=10% random shard loss (1-2 drops out of 13 per block; ~11.5% loss).
        let drop_cnt = if block_idx % 2 == 0 { 2 } else { 1 };
        let mut drops = Vec::with_capacity(drop_cnt);
        while drops.len() < drop_cnt {
            let pick = (next_u64() as usize) % TOTAL_SHARDS;
            if !drops.contains(&pick) {
                drops.push(pick);
            }
        }
        sent_shards += TOTAL_SHARDS;
        dropped_shards += drops.len();

        for (idx, payload) in orig.iter().chain(parity.iter()).enumerate() {
            if drops.contains(&idx) {
                continue;
            }
            let wire = RealtimeFecDatagram {
                group_id: (block_idx + 1) as u64,
                shard_index: idx as u8,
                data_shards: DATA_SHARDS as u8,
                parity_shards: PARITY_SHARDS as u8,
                payload: payload.clone(),
            }
            .encode()
            .unwrap();
            tx.send_to(&wire, rx_addr).await.unwrap();
        }

        let mut received: BTreeMap<usize, Vec<u8>> = BTreeMap::new();
        while received.len() < TOTAL_SHARDS - drops.len() {
            let (n, _) =
                tokio::time::timeout(Duration::from_millis(250), rx.recv_from(&mut rx_buf))
                    .await
                    .expect("FEC UDP shard receive timeout")
                    .unwrap();
            let dgram = RealtimeFecDatagram::decode(&rx_buf[..n]).unwrap();
            assert_eq!(dgram.group_id, (block_idx + 1) as u64);
            received.insert(dgram.shard_index as usize, dgram.payload);
        }

        let rx_refs: Vec<(usize, &[u8])> =
            received.iter().map(|(&i, v)| (i, v.as_slice())).collect();
        let t_dec = Instant::now();
        let recovered = codec.decode_shards(&rx_refs).unwrap();
        dec_total_us += t_dec.elapsed().as_micros() as u64;
        assert_eq!(recovered, orig, "block {block_idx} mismatch");
    }

    let secs = overall_start.elapsed().as_secs_f64().max(1e-6);
    let payload_bytes = BLOCKS * DATA_SHARDS * SHARD_LEN;
    let mb_s = (payload_bytes as f64) / (1024.0 * 1024.0) / secs;
    let loss_pct = (dropped_shards as f64) * 100.0 / (sent_shards as f64);
    assert!(loss_pct >= 10.0);
    println!(
        "[Wave79B-FEC] blocks={BLOCKS}/{BLOCKS} recovered=100.0% drop_rate={loss_pct:.2}% ({dropped_shards}/{sent_shards}) payload_bytes={payload_bytes} throughput={mb_s:.2}MB/s avg_encode={}us avg_decode={}us",
        enc_total_us / BLOCKS as u64,
        dec_total_us / BLOCKS as u64
    );
}

#[test]
fn wave79b_multi_circle_hard_isolation_and_exit_node_auto_failover() {
    let owner = Actor::Human("alice".to_string());
    let mut circles = CircleManager::with_seed([0x79u8; 32]);
    circles.create_circle("work", "Work Corp", &owner).unwrap();

    for (cid, pid, dev) in [
        (PERSONAL_CIRCLE_ID, "peer-p-phone", "iphone"),
        (PERSONAL_CIRCLE_ID, "peer-p-exit1", "mac-home"),
        (PERSONAL_CIRCLE_ID, "peer-p-exit2", "nas-home"),
        (PERSONAL_CIRCLE_ID, "peer-p-exit3", "mini-home"),
        (PERSONAL_CIRCLE_ID, "peer-w-exit1", "corp-gw"),
        ("work", "peer-w-laptop", "mbp"),
        ("work", "peer-w-exit1", "corp-gw"),
        ("work", "peer-w-exit2", "corp-gw2"),
    ] {
        circles.add_peer(cid, pid, dev, &owner).unwrap();
    }
    let p_e2_vip = circles
        .visible_peers_for(PERSONAL_CIRCLE_ID)
        .into_iter()
        .find(|p| p.peer_id == "peer-p-exit2")
        .unwrap()
        .virtual_ip;
    let w_e1_vip = circles
        .visible_peers_for("work")
        .into_iter()
        .find(|p| p.peer_id == "peer-w-exit1")
        .unwrap()
        .virtual_ip;

    // Cross-circle packet & MagicDNS hard isolation verified.
    assert_eq!(
        circles.evaluate_packet(PERSONAL_CIRCLE_ID, "peer-p-phone", w_e1_vip, 443),
        CrossCircleVerdict::Deny {
            reason: CrossCircleDenyReason::HardIsolated,
            src_circle: PERSONAL_CIRCLE_ID.to_string(),
            dst_circle: Some("work".to_string()),
        }
    );
    assert_eq!(
        circles.evaluate_dns_query(PERSONAL_CIRCLE_ID, "peer-p-phone", "corp-gw.work.flx"),
        CrossCircleVerdict::Deny {
            reason: CrossCircleDenyReason::CrossCircleDnsDenied,
            src_circle: PERSONAL_CIRCLE_ID.to_string(),
            dst_circle: Some("work".to_string()),
        }
    );

    let exit_only = VpnSharePolicy::ExitOnly {
        target_group_id: "ai-line".to_string(),
    };
    let full_sync = VpnSharePolicy::FullSubSync {
        target_group_id: "ai-line".to_string(),
    };
    for cid in [PERSONAL_CIRCLE_ID, "work"] {
        circles
            .set_vpn_share_policy(cid, exit_only.clone(), &owner)
            .unwrap();
    }

    let mut fo = CircleExitFailover::new();
    for (cid, pid, pol, prio) in [
        (PERSONAL_CIRCLE_ID, "peer-p-exit1", exit_only.clone(), 1),
        (PERSONAL_CIRCLE_ID, "peer-p-exit2", full_sync, 2),
        (PERSONAL_CIRCLE_ID, "peer-p-exit3", exit_only.clone(), 3),
        ("work", "peer-w-exit1", exit_only.clone(), 1),
        ("work", "peer-w-exit2", exit_only, 2),
    ] {
        fo.register_exit_node(&circles, cid, pid, pol, prio, &owner)
            .unwrap();
    }

    let pick = |f: &mut CircleExitFailover, c: &CircleManager, cid: &str, req: &str| {
        f.resolve_or_failover(c, cid, req)
    };
    assert_eq!(
        pick(&mut fo, &circles, PERSONAL_CIRCLE_ID, "peer-p-phone").exit_peer_id(),
        Some("peer-p-exit1")
    );
    assert_eq!(
        pick(&mut fo, &circles, "work", "peer-w-laptop").exit_peer_id(),
        Some("peer-w-exit1")
    );

    // 1. Primary personal exit offline -> seamless failover to standby peer-p-exit2.
    circles
        .disconnect_peer(PERSONAL_CIRCLE_ID, "peer-p-exit1", &owner)
        .unwrap();
    assert_eq!(
        pick(&mut fo, &circles, PERSONAL_CIRCLE_ID, "peer-p-phone"),
        CircleExitVerdict::Selected {
            circle_id: PERSONAL_CIRCLE_ID.to_string(),
            exit_peer_id: "peer-p-exit2".to_string(),
            exit_virtual_ip: p_e2_vip,
            target_group_id: "ai-line".to_string(),
            mode: "exit_only",
            exposes_subscription_secrets: false,
            failover_occurred: true,
            previous_exit_peer_id: Some("peer-p-exit1".to_string()),
        }
    );

    // 2. Standby peer-p-exit2 revoked while online -> fails over to peer-p-exit3.
    fo.revoke_exit_node(PERSONAL_CIRCLE_ID, "peer-p-exit2", &owner)
        .unwrap();
    assert_eq!(
        pick(&mut fo, &circles, PERSONAL_CIRCLE_ID, "peer-p-phone").exit_peer_id(),
        Some("peer-p-exit3")
    );
    assert_eq!(
        fo.failover_events().last().unwrap().reason,
        ExitFailoverReason::ExitRevoked
    );

    // 3. Last personal exit removed -> fail-closed (NEVER leaks work exits or multi-homed peer).
    circles
        .remove_peer(PERSONAL_CIRCLE_ID, "peer-p-exit3", &owner)
        .unwrap();
    assert_eq!(
        pick(&mut fo, &circles, PERSONAL_CIRCLE_ID, "peer-p-phone"),
        CircleExitVerdict::NoAvailableExit {
            circle_id: PERSONAL_CIRCLE_ID.to_string(),
            reason: ExitDenyReason::NoHealthyExitInCircle,
            cleared_previous_exit: Some("peer-p-exit3".to_string()),
        }
    );
    assert_eq!(fo.active_exit_for(PERSONAL_CIRCLE_ID), None);

    // 4. Work circle remains independent and fails over cleanly within work only.
    assert_eq!(
        pick(&mut fo, &circles, "work", "peer-w-laptop").exit_peer_id(),
        Some("peer-w-exit1")
    );
    fo.set_exit_health("work", "peer-w-exit1", false, 999)
        .unwrap();
    assert_eq!(
        pick(&mut fo, &circles, "work", "peer-w-laptop").exit_peer_id(),
        Some("peer-w-exit2")
    );
    assert_eq!(fo.active_exit_for(PERSONAL_CIRCLE_ID), None);
    println!(
        "[Wave79B-CircleExit] personal_failovers=2 work_failovers=1 total_events={} cross_circle_leaks=0",
        fo.failover_events().len()
    );
}
