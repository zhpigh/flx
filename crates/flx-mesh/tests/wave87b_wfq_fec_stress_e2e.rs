//! Wave 87B B2 Zero-Mock Real Async UDP Stress Suite (`flx-mesh`):
//! 1. 4-lane WFQ (`Control` / `RealtimeAv` / `Interactive` / `Bulk`) under Bulk saturation over
//!    real `tokio::net::UdpSocket`, proving zero starvation for Control/RealtimeAv + sub-15ms RTT.
//! 2. GF(256) Cauchy FEC under exact 10.0% mixed loss (random + consecutive burst drops) across a
//!    16-concurrent-block window (`FecBlockEncoder`/`FecBlockDecoder`) and `RealtimeFecCodec` over
//!    real `tokio::net::UdpSocket`, asserting 100.0% byte-exact recovery & fail-closed integrity.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::{Duration, Instant};

use flx_core::QosClass;
use flx_mesh::{
    DEFAULT_FEC_MAX_BLOCK_BYTES, FecBlockDecoder, FecBlockEncoder, FecError, FecShard,
    FourLanePolicy, FourLaneQosScheduler, LaneLatencySummary, QosLane, RealtimeFecCodec,
    RealtimeFecDatagram,
};
use tokio::net::UdpSocket;
use tokio::sync::Mutex;

const WFQ_HDR: usize = 9;
const FEC_HDR: usize = 27;

async fn recv_udp(s: &UdpSocket, buf: &mut [u8], secs: u64) -> usize {
    tokio::time::timeout(Duration::from_secs(secs), s.recv_from(buf))
        .await
        .expect("udp recv timeout")
        .unwrap()
        .0
}

fn encode_shard(s: &FecShard) -> Vec<u8> {
    let mut out = Vec::with_capacity(FEC_HDR + s.payload.len());
    out.extend_from_slice(&s.block_id.to_be_bytes());
    out.extend_from_slice(&[s.shard_index, s.data_shards, s.parity_shards]);
    out.extend_from_slice(&s.original_len.to_be_bytes());
    out.extend_from_slice(&s.checksum_prefix);
    out.extend_from_slice(&(s.payload.len() as u32).to_be_bytes());
    out.extend_from_slice(&s.payload);
    out
}

fn decode_shard(b: &[u8]) -> FecShard {
    let len = u32::from_be_bytes(b[23..27].try_into().unwrap()) as usize;
    assert_eq!(b.len(), FEC_HDR + len);
    FecShard {
        block_id: u64::from_be_bytes(b[0..8].try_into().unwrap()),
        shard_index: b[8],
        data_shards: b[9],
        parity_shards: b[10],
        original_len: u32::from_be_bytes(b[11..15].try_into().unwrap()),
        checksum_prefix: b[15..23].try_into().unwrap(),
        payload: b[27..].to_vec(),
    }
}

fn det_bytes(seed: u64, len: usize) -> Vec<u8> {
    let mut st = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xA5A5_5A5A_1234_5678;
    (0..len)
        .map(|i| {
            st = st.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            ((st >> 32) as u8) ^ ((i as u8).wrapping_mul(29))
        })
        .collect()
}

/// Exact 10.00% mixed drop plan for `(k=8, m=2)` per 16-block window (`160` shards):
/// 8 blocks w/ 1 random drop (8) + 4 w/ 2-shard consecutive burst (8) + 4 clean = 16/160 = 10.00%.
fn drop_shard(block_id: u64, shard_idx: u8) -> bool {
    let (idx, b) = (shard_idx as usize, block_id as usize);
    match block_id % 4 {
        0 | 2 => idx == (b * 3 + 1) % 8,
        1 => {
            let start = (b * 5) % 7;
            idx == start || idx == start + 1
        }
        _ => false,
    }
}

fn pack_wfq(lane: u8, seq: u64, payload: &[u8]) -> Vec<u8> {
    let mut w = Vec::with_capacity(WFQ_HDR + payload.len());
    w.push(lane);
    w.extend_from_slice(&seq.to_be_bytes());
    w.extend_from_slice(payload);
    w
}

#[tokio::test]
async fn wave87b_four_lane_wfq_under_bulk_saturation_real_udp_e2e() {
    assert_eq!(
        QosClass::parse("Interactive"),
        Some(QosClass::ControlTunnel)
    );
    const ROUNDS: u64 = 32;
    const EXP_HI: usize = (ROUNDS * 9) as usize;

    let tx = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
    let rx = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let (tx_addr, rx_addr) = (tx.local_addr().unwrap(), rx.local_addr().unwrap());

    let sched = Arc::new(Mutex::new(FourLaneQosScheduler::new(FourLanePolicy {
        realtime_ring_cap: 64,
        bulk_cap: 1_024,
        lane_weights: [16, 12, 8, 6, 2],
        starvation_max_wait_ms: 8,
        max_high_priority_burst: 8,
    })));
    let ts: Arc<Mutex<HashMap<(u8, u64), Instant>>> = Arc::new(Mutex::new(HashMap::new()));

    let rx_task = tokio::spawn(async move {
        let (mut buf, mut cnt, mut sums, mut ord) = ([0u8; 2048], [0u64; 5], [0u64; 5], 0u64);
        while let Ok(Ok((n, _))) =
            tokio::time::timeout(Duration::from_millis(250), rx.recv_from(&mut buf)).await
        {
            if n < WFQ_HDR || buf[0] >= 5 {
                continue;
            }
            let lane = buf[0] as usize;
            ord += 1;
            cnt[lane] += 1;
            sums[lane] += ord;
            if lane != QosLane::BulkTransfer.index() {
                let mut ack = [0u8; 12];
                ack[0..3].copy_from_slice(b"ACK");
                ack[3] = buf[0];
                ack[4..12].copy_from_slice(&buf[1..9]);
                rx.send_to(&ack, tx_addr).await.unwrap();
            }
        }
        (cnt, sums)
    });

    let (ack_sock, ack_ts) = (Arc::clone(&tx), Arc::clone(&ts));
    let ack_task = tokio::spawn(async move {
        let (mut buf, mut got) = ([0u8; 64], 0usize);
        let mut rtts: [Vec<u64>; 4] = Default::default();
        while got < EXP_HI {
            let n = recv_udp(&ack_sock, &mut buf, 3).await;
            if n == 12 && &buf[0..3] == b"ACK" {
                let seq = u64::from_be_bytes(buf[4..12].try_into().unwrap());
                if let Some(t0) = ack_ts.lock().await.remove(&(buf[3], seq)) {
                    rtts[buf[3] as usize].push(t0.elapsed().as_micros() as u64);
                    got += 1;
                }
            }
        }
        rtts
    });

    for b in 0..512u64 {
        sched
            .lock()
            .await
            .enqueue(b, QosClass::Bulk, vec![0xBB; 128]);
    }
    let mut bseq = 512u64;
    for r in 0..ROUNDS {
        {
            let mut s = sched.lock().await;
            for _ in 0..64 {
                s.enqueue(bseq, QosClass::Bulk, vec![0xBB; 128]);
                bseq += 1;
            }
            for i in 0..2 {
                s.enqueue(r * 10 + i, QosClass::Signaling, vec![0xC1; 48]);
            }
            for i in 0..4 {
                s.enqueue(r * 10 + i, QosClass::RealtimeAv, vec![0xA1; 96]);
            }
            for i in 0..3 {
                s.enqueue(r * 10 + i, QosClass::SpatialSensor, vec![0xD1; 64]);
            }
        }
        for _ in 0..9 {
            let Some(p) = sched.lock().await.dequeue() else {
                break;
            };
            let lu = p.lane.index() as u8;
            if p.lane != QosLane::BulkTransfer {
                ts.lock().await.insert((lu, p.seq), Instant::now());
            }
            tx.send_to(&pack_wfq(lu, p.seq, &p.payload), rx_addr)
                .await
                .unwrap();
        }
        tokio::task::yield_now().await;
    }
    let mut drained = 0usize;
    while let Some(p) = sched.lock().await.dequeue() {
        let lu = p.lane.index() as u8;
        if p.lane != QosLane::BulkTransfer {
            ts.lock().await.insert((lu, p.seq), Instant::now());
        }
        tx.send_to(&pack_wfq(lu, p.seq, &p.payload), rx_addr)
            .await
            .unwrap();
        drained += 1;
        if drained % 16 == 0 {
            tokio::task::yield_now().await;
        }
    }

    let rtts = ack_task.await.unwrap();
    let (cnt, sums) = rx_task.await.unwrap();
    let tel = sched.lock().await.telemetry();
    let (ci, ri, ii, bi) = (0, 2, 3, 4);
    assert_eq!(
        (cnt[ci], cnt[ri], cnt[ii]),
        (ROUNDS * 2, ROUNDS * 4, ROUNDS * 3)
    );
    assert!(
        cnt[bi] >= 512 && tel.anti_starvation_grants >= 1 && tel.rejected_backpressure_bulk >= 1
    );
    let avg = |i: usize| sums[i] as f64 / cnt[i] as f64;
    assert!(avg(ci) < avg(bi) && avg(ri) < avg(bi));
    let cr = LaneLatencySummary::from_samples_us(&rtts[ci]);
    let rr = LaneLatencySummary::from_samples_us(&rtts[ri]);
    let ir = LaneLatencySummary::from_samples_us(&rtts[ii]);
    let cap = std::env::var_os("CI").map_or(15_000, |_| 50_000);
    for st in [&cr, &rr, &ir] {
        assert!(
            st.samples > 0 && st.p50_us < 15_000 && st.p99_us < cap,
            "{st:?}"
        );
    }
    let (ac, ar, ab) = (avg(ci), avg(ri), avg(bi));
    let (rej, gr) = (tel.rejected_backpressure_bulk, tel.anti_starvation_grants);
    let (c50, c99, r50, r99, i50, i99) = (
        cr.p50_us, cr.p99_us, rr.p50_us, rr.p99_us, ir.p50_us, ir.p99_us,
    );
    let (nc, nr, ni, nb) = (cnt[ci], cnt[ri], cnt[ii], cnt[bi]);
    println!(
        "[Wave87B-B2-WFQ] ctrl={nc} rt={nr} inter={ni} bulk={nb} (rej={rej} grants={gr}) | ord ctrl={ac:.1} rt={ar:.1} bulk={ab:.1} | RTT p50/p99 ctrl={c50}/{c99}us rt={r50}/{r99}us inter={i50}/{i99}us"
    );
}

#[tokio::test]
async fn wave87b_gf256_fec_10pct_mixed_loss_and_16_block_window_real_udp_e2e() {
    const K: u8 = 8;
    const M: u8 = 2;
    const WIN: usize = 16;
    const WAVES: usize = 4;
    const BLOCKS: usize = WIN * WAVES;
    const SHARDS: usize = BLOCKS * (K as usize + M as usize);

    let tx = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let relay = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let rx = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let (tx_addr, relay_addr, rx_addr) = (
        tx.local_addr().unwrap(),
        relay.local_addr().unwrap(),
        rx.local_addr().unwrap(),
    );

    let relay_task = tokio::spawn(async move {
        let (mut buf, mut seen, mut dropped) = ([0u8; 4096], 0usize, 0usize);
        while seen < SHARDS {
            let n = recv_udp(&relay, &mut buf, 5).await;
            let sh = decode_shard(&buf[..n]);
            seen += 1;
            if drop_shard(sh.block_id, sh.shard_index) {
                dropped += 1;
            } else {
                relay.send_to(&buf[..n], rx_addr).await.unwrap();
            }
        }
        (seen, dropped)
    });

    let rx_task = tokio::spawn(async move {
        let mut dec = FecBlockDecoder::new(WIN, DEFAULT_FEC_MAX_BLOCK_BYTES);
        let (mut rec, mut peak, mut buf) = (BTreeMap::new(), 0usize, [0u8; 4096]);
        while rec.len() < BLOCKS {
            let n = recv_udp(&rx, &mut buf, 5).await;
            let sh = decode_shard(&buf[..n]);
            let bid = sh.block_id;
            if rec.contains_key(&bid) {
                continue;
            }
            if let Some(bytes) = dec.push_shard(sh).unwrap() {
                rec.insert(bid, bytes);
                let mut ack = [0u8; 10];
                ack[0..2].copy_from_slice(b"OK");
                ack[2..10].copy_from_slice(&bid.to_be_bytes());
                rx.send_to(&ack, tx_addr).await.unwrap();
            }
            peak = peak.max(dec.stats().inflight_blocks);
        }
        (rec, peak, dec.stats())
    });

    let enc = FecBlockEncoder::new(K, M).unwrap();
    let (mut origs, mut blk_rtts, mut ack_buf) = (BTreeMap::new(), vec![], [0u8; 32]);
    for wave in 0..WAVES {
        let base = (wave * WIN) as u64;
        let mut wshards = Vec::with_capacity(WIN);
        let mut starts = HashMap::with_capacity(WIN);
        for off in 0..WIN {
            let bid = base + off as u64;
            let data = det_bytes(bid, 1_024 + (bid as usize % 5) * 63);
            wshards.push(enc.encode(bid, &data).unwrap());
            origs.insert(bid, data);
        }
        for s_idx in 0..(K as usize + M as usize) {
            for (off, shards) in wshards.iter().enumerate() {
                let bid = base + off as u64;
                if s_idx == 0 {
                    starts.insert(bid, Instant::now());
                }
                let wire = encode_shard(&shards[s_idx]);
                tx.send_to(&wire, relay_addr).await.unwrap();
            }
            tokio::task::yield_now().await;
        }
        for _ in 0..WIN {
            let n = recv_udp(&tx, &mut ack_buf, 3).await;
            assert_eq!((n, &ack_buf[0..2]), (10, b"OK".as_slice()));
            let bid = u64::from_be_bytes(ack_buf[2..10].try_into().unwrap());
            blk_rtts.push(starts.remove(&bid).unwrap().elapsed().as_micros() as u64);
        }
    }

    let (seen, dropped) = relay_task.await.unwrap();
    let (rec, peak, stats) = rx_task.await.unwrap();
    assert_eq!((seen, dropped), (SHARDS, 64));
    assert_eq!(
        (rec.len(), peak, stats.decoded_blocks),
        (BLOCKS, WIN, BLOCKS as u64)
    );
    assert_eq!(
        (stats.evicted_incomplete_blocks, stats.inflight_blocks),
        (0, 0)
    );
    for (bid, orig) in &origs {
        assert_eq!(rec.get(bid).unwrap(), orig);
    }
    let mut bad = enc.encode(9_999, &det_bytes(9_999, 4_096)).unwrap();
    bad[0].payload[17] ^= 0x01;
    let err = FecBlockDecoder::decode_block(&bad[..K as usize], K as usize);
    assert!(matches!(
        err,
        Err(FecError::IntegrityCheckFailed { block_id: 9_999 })
    ));

    // RealtimeFecCodec + RealtimeFecDatagram (k=10, m=2) 12.5% mixed loss over real UDP.
    let rt_tx = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let rt_rx = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let rt_addr = rt_rx.local_addr().unwrap();
    let codec = RealtimeFecCodec::auto_from_redundancy_bps(2_000).unwrap();
    let (mut rt_rtts, mut rbuf) = (Vec::with_capacity(16), [0u8; 2048]);
    for gid in 0..16u64 {
        let data: Vec<Vec<u8>> = (0..10).map(|s| det_bytes(gid * 100 + s, 512)).collect();
        let refs: Vec<&[u8]> = data.iter().map(Vec::as_slice).collect();
        let parity = codec.encode_parity(&refs).unwrap();
        let t0 = Instant::now();
        let drops: &[usize] = if gid % 2 == 0 { &[2, 3] } else { &[7] };
        let mut sent = 0usize;
        for (idx, payload) in data.iter().chain(parity.iter()).enumerate() {
            if drops.contains(&idx) {
                continue;
            }
            let d = RealtimeFecDatagram {
                group_id: gid,
                shard_index: idx as u8,
                data_shards: 10,
                parity_shards: 2,
                payload: payload.clone(),
            };
            rt_tx.send_to(&d.encode().unwrap(), rt_addr).await.unwrap();
            sent += 1;
        }
        let mut got = BTreeMap::new();
        for _ in 0..sent {
            let n = recv_udp(&rt_rx, &mut rbuf, 3).await;
            let d = RealtimeFecDatagram::decode(&rbuf[..n]).unwrap();
            got.insert(d.shard_index as usize, d.payload);
        }
        let rx_refs: Vec<(usize, &[u8])> = got.iter().map(|(&i, v)| (i, v.as_slice())).collect();
        assert_eq!(codec.decode_shards(&rx_refs).unwrap(), data);
        rt_rtts.push(t0.elapsed().as_micros() as u64);
    }

    let bl = LaneLatencySummary::from_samples_us(&blk_rtts);
    let rl = LaneLatencySummary::from_samples_us(&rt_rtts);
    let cap = std::env::var_os("CI").map_or(15_000, |_| 50_000);
    assert!(bl.p50_us < 15_000 && bl.p99_us < cap, "bl={bl:?}");
    assert!(rl.p50_us < 15_000 && rl.p99_us < cap, "rl={rl:?}");
    let (loss_pct, ev) = (
        (dropped as f64 / seen as f64) * 100.0,
        stats.evicted_incomplete_blocks,
    );
    let (bp50, bp99, rp50, rp99) = (bl.p50_us, bl.p99_us, rl.p50_us, rl.p99_us);
    println!(
        "[Wave87B-B2-FEC] 64 blocks ({SHARDS} shards) loss={dropped}/{seen} ({loss_pct:.2}% random+2-burst) recovered=64/64 (100.0%) peak_window={peak}/{WIN} evicted={ev} | block_udp p50={bp50}us p99={bp99}us | realtime_fec 16/16 (100.0%) p50={rp50}us p99={rp99}us"
    );
}
