//! Wave 90B zero-mock real-UDP helpers for `flx-mesh`:
//! - `LossyUdpForwarder`: real async loopback UDP forwarder injecting deterministic 1-in-N loss.
//! - `run_realtime_av_fec_udp_stress`: real UDP GF(256) Cauchy FEC stress under exact 10% mixed
//!   random + 2-shard consecutive burst loss (`RealtimeFecCodec` + `FecBlockDecoder`).

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use flx_mesh::{
    DEFAULT_FEC_MAX_BLOCK_BYTES, FecBlockDecoder, FecBlockEncoder, FecShard, LaneLatencySummary,
    PathTier, RealtimeFecCodec, RealtimeFecDatagram, RoamKeepaliveSession, RoamKeepaliveTelemetry,
};
use tokio::net::UdpSocket;
use tokio::task::JoinHandle;

const FEC_HDR: usize = 27;

/// Real async loopback UDP forwarder injecting deterministic 1-in-N packet loss (e.g. 10%).
pub struct LossyUdpForwarder {
    pub entry_addr: SocketAddr,
    loss_enabled: Arc<AtomicBool>,
    pub dropped: Arc<AtomicU64>,
    task: JoinHandle<()>,
}

impl LossyUdpForwarder {
    pub async fn start(peer_addr: SocketAddr, drop_every_n: u64) -> Self {
        let front = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let back = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let entry_addr = front.local_addr().unwrap();
        let loss_enabled = Arc::new(AtomicBool::new(false));
        let seen = Arc::new(AtomicU64::new(0));
        let dropped = Arc::new(AtomicU64::new(0));
        let (le, sc, dc) = (Arc::clone(&loss_enabled), seen, Arc::clone(&dropped));
        let task = tokio::spawn(async move {
            let mut client: Option<SocketAddr> = None;
            let (mut fbuf, mut bbuf) = ([0u8; 4096], [0u8; 4096]);
            loop {
                tokio::select! {
                    res = front.recv_from(&mut fbuf) => {
                        let Ok((n, src)) = res else { break };
                        client = Some(src);
                        let c = sc.fetch_add(1, Ordering::Relaxed) + 1;
                        if le.load(Ordering::Acquire) && drop_every_n > 0 && c % drop_every_n == 0 {
                            dc.fetch_add(1, Ordering::Relaxed);
                            continue;
                        }
                        let _ = back.send_to(&fbuf[..n], peer_addr).await;
                    }
                    res = back.recv_from(&mut bbuf) => {
                        let Ok((n, _)) = res else { break };
                        if let Some(dst) = client {
                            let _ = front.send_to(&bbuf[..n], dst).await;
                        }
                    }
                }
            }
        });
        Self {
            entry_addr,
            loss_enabled,
            dropped,
            task,
        }
    }

    pub fn set_loss(&self, enabled: bool) {
        self.loss_enabled.store(enabled, Ordering::Release);
    }
}

impl Drop for LossyUdpForwarder {
    fn drop(&mut self) {
        self.task.abort();
    }
}

pub async fn wait_for_tier(
    session: &RoamKeepaliveSession,
    want: PathTier,
    max_wait: Duration,
) -> RoamKeepaliveTelemetry {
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
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

fn det_bytes(seed: u64, len: usize) -> Vec<u8> {
    let mut st = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x5A5A_A5A5_1357_2468;
    (0..len)
        .map(|i| {
            st = st.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            ((st >> 32) as u8) ^ ((i as u8).wrapping_mul(31))
        })
        .collect()
}

fn encode_fec_shard(s: &FecShard) -> Vec<u8> {
    let mut out = Vec::with_capacity(FEC_HDR + s.payload.len());
    out.extend_from_slice(&s.block_id.to_be_bytes());
    out.extend_from_slice(&[s.shard_index, s.data_shards, s.parity_shards]);
    out.extend_from_slice(&s.original_len.to_be_bytes());
    out.extend_from_slice(&s.checksum_prefix);
    out.extend_from_slice(&(s.payload.len() as u32).to_be_bytes());
    out.extend_from_slice(&s.payload);
    out
}

fn decode_fec_shard(b: &[u8]) -> FecShard {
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

/// Exact 10.00% mixed random + 2-shard consecutive burst drop plan for `(k=8, m=2)`.
fn drop_block_shard(block_id: u64, shard_idx: u8) -> bool {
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

/// Real UDP `RealtimeAv` GF(256) FEC stress under exact 10% mixed loss on both `RealtimeFecCodec`
/// and `FecBlockDecoder` (feeding trailing redundant parity shards directly without external dedup).
pub async fn run_realtime_av_fec_udp_stress() -> (usize, usize, usize, usize, u64, u64) {
    let rt_tx = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let rt_rx = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let rt_addr = rt_rx.local_addr().unwrap();
    let codec = RealtimeFecCodec::auto_from_redundancy_bps(2_000).unwrap();
    let (mut rt_rtts, mut rt_dropped, mut rt_total) = (Vec::with_capacity(40), 0usize, 0usize);
    let mut rbuf = [0u8; 2048];
    for gid in 0..40u64 {
        let data: Vec<Vec<u8>> = (0..10).map(|s| det_bytes(gid * 100 + s, 256)).collect();
        let refs: Vec<&[u8]> = data.iter().map(Vec::as_slice).collect();
        let parity = codec.encode_parity(&refs).unwrap();
        let drops: &[usize] = match gid % 5 {
            0 | 2 => &[1, 2],
            1 | 3 => &[6],
            _ => &[],
        };
        let t0 = Instant::now();
        let mut sent = 0usize;
        for (idx, payload) in data.iter().chain(parity.iter()).enumerate() {
            rt_total += 1;
            if drops.contains(&idx) {
                rt_dropped += 1;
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
            let (n, _) = tokio::time::timeout(Duration::from_secs(3), rt_rx.recv_from(&mut rbuf))
                .await
                .unwrap()
                .unwrap();
            let d = RealtimeFecDatagram::decode(&rbuf[..n]).unwrap();
            got.insert(d.shard_index as usize, d.payload);
        }
        let rx_refs: Vec<(usize, &[u8])> = got.iter().map(|(&i, v)| (i, v.as_slice())).collect();
        assert_eq!(codec.decode_shards(&rx_refs).unwrap(), data);
        rt_rtts.push(t0.elapsed().as_micros() as u64);
    }
    assert_eq!((rt_dropped, rt_total), (48, 480));

    let b_tx = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let b_rx = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let b_addr = b_rx.local_addr().unwrap();
    let enc = FecBlockEncoder::new(8, 2).unwrap();
    let mut dec = FecBlockDecoder::new(16, DEFAULT_FEC_MAX_BLOCK_BYTES);
    let (mut b_rtts, mut b_dropped, mut b_total) = (Vec::with_capacity(32), 0usize, 0usize);
    for bid in 0..32u64 {
        let orig = det_bytes(bid + 700, 512);
        let shards = enc.encode(bid, &orig).unwrap();
        let t0 = Instant::now();
        let mut sent = 0usize;
        for sh in &shards {
            b_total += 1;
            if drop_block_shard(bid, sh.shard_index) {
                b_dropped += 1;
                continue;
            }
            b_tx.send_to(&encode_fec_shard(sh), b_addr).await.unwrap();
            sent += 1;
        }
        let mut recovered = None;
        for _ in 0..sent {
            let (n, _) = tokio::time::timeout(Duration::from_secs(3), b_rx.recv_from(&mut rbuf))
                .await
                .unwrap()
                .unwrap();
            let sh = decode_fec_shard(&rbuf[..n]);
            if let Some(bytes) = dec.push_shard(sh).unwrap() {
                assert!(recovered.is_none(), "block {bid} decoded twice");
                recovered = Some(bytes);
            }
        }
        assert_eq!(recovered.as_deref(), Some(orig.as_slice()));
        b_rtts.push(t0.elapsed().as_micros() as u64);
    }
    let bstats = dec.stats();
    assert_eq!((b_dropped, b_total), (32, 320));
    assert_eq!(
        (
            bstats.decoded_blocks,
            bstats.inflight_blocks,
            bstats.evicted_incomplete_blocks
        ),
        (32, 0, 0)
    );
    let rt_lat = LaneLatencySummary::from_samples_us(&rt_rtts);
    let blk_lat = LaneLatencySummary::from_samples_us(&b_rtts);
    assert!(
        rt_lat.p50_us < 15_000,
        "realtime FEC p50 >= 15ms: {rt_lat:?}"
    );
    assert!(
        blk_lat.p50_us < 15_000,
        "block FEC p50 >= 15ms: {blk_lat:?}"
    );
    (
        40,
        32,
        rt_dropped + b_dropped,
        rt_total + b_total,
        rt_lat.p50_us,
        blk_lat.p50_us,
    )
}
