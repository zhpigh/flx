//! Wave 13B Zero-Mock L4 Packet Shaping & L3 Zero-Oracle Anti-Active-Probing E2E Suite (`flx-proto`):
//! - `PacketShaper` bucketed CSPRNG padding (256/512/1024/1400 B), chunked streams, L-007 bounds.
//! - `TimingPacer` deterministic & bounded Poisson pacing.
//! - `ZeroOracleProbeGuard` real loopback TCP `LegitFallback` & `SilentDrop` negative controls.

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use flx_core::{OutboundNode, OutboundProtocol, TargetAddr};
use flx_proto::{
    AmneziaWgConfig, DEFAULT_SHAPING_BUCKETS, MAX_AMNEZIA_JC, MAX_AMNEZIA_JMAX, MAX_AMNEZIA_S_PAD,
    PacketShaper, ProbeDefensePolicy, ProbeVerdict, ShapingError, TimingPacer, WireGuardOutbound,
    ZeroOracleProbeGuard,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

#[tokio::test]
async fn l4_packet_shaper_and_l3_zero_oracle_probe_guard_real_tcp_e2e() {
    // 1. PacketShaper bucketization, CSPRNG padding randomness, chunked stream, & L-007 bounds.
    let shaper = PacketShaper::default();
    assert_eq!(shaper.buckets(), &DEFAULT_SHAPING_BUCKETS);
    for len in [0usize, 1, 7, 252, 253, 508, 1020, 1396] {
        let payload: Vec<u8> = (0..len).map(|i| (i & 0xFF) as u8).collect();
        let w1 = shaper.shape(&payload).unwrap();
        let w2 = shaper.shape(&payload).unwrap();
        assert!(DEFAULT_SHAPING_BUCKETS.contains(&w1.len()));
        assert_eq!(w1.len(), w2.len());
        if w1.len() > 4 + len {
            assert_ne!(w1, w2, "CSPRNG padding must randomize wire bytes");
        }
        assert_eq!(shaper.unshape(&w1).unwrap(), payload);
        assert_eq!(shaper.unshape(&w2).unwrap(), payload);
    }
    let pow2 = PacketShaper::power_of_two(128, 1024).unwrap();
    assert_eq!(pow2.buckets(), &[128, 256, 512, 1024]);
    let large: Vec<u8> = (0..5_000usize).map(|i| ((i * 29) & 0xFF) as u8).collect();
    let chunks = shaper.shape_chunked(&large).unwrap();
    assert!(
        chunks
            .iter()
            .all(|c| DEFAULT_SHAPING_BUCKETS.contains(&c.len()))
    );
    assert_eq!(shaper.unshape_chunked(&chunks).unwrap(), large);
    assert!(matches!(
        shaper.unshape(&[0u8; 300]),
        Err(ShapingError::UnexpectedBucketSize(300))
    ));

    // Deterministic & Poisson TimingPacer checks
    let det = TimingPacer::deterministic(15);
    assert_eq!(det.next_delay().unwrap(), Duration::from_millis(15));
    let poisson = TimingPacer::poisson(20, 2, 120);
    let mut distinct = HashSet::new();
    for _ in 0..32 {
        let d = poisson.next_delay().unwrap();
        assert!(d >= Duration::from_millis(2) && d <= Duration::from_millis(120));
        distinct.insert(d.as_millis());
    }
    assert!(
        distinct.len() > 2,
        "Poisson pacing must produce non-constant delays"
    );

    // 2. ZeroOracleProbeGuard over real loopback TCP: LegitFallback & SilentDrop negative controls.
    let key = [0x33u8; 32];
    let now = 1_750_000_000u64;
    let fallback_policy = ProbeDefensePolicy::legit_http_fallback();
    let expected_decoy = match &fallback_policy {
        ProbeDefensePolicy::LegitFallback(b) => b.clone(),
        ProbeDefensePolicy::SilentDrop => unreachable!(),
    };
    let guard = Arc::new(ZeroOracleProbeGuard::new(key, fallback_policy));

    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let srv_guard = Arc::clone(&guard);
    let srv = tokio::spawn(async move {
        for _ in 0..5 {
            let (mut sock, _) = listener.accept().await.unwrap();
            let g = Arc::clone(&srv_guard);
            tokio::spawn(async move {
                if let Ok(Some(payload)) = g
                    .inspect_stream(&mut sock, now, Duration::from_secs(2))
                    .await
                {
                    let _ = sock.write_all(b"AUTH_OK:").await;
                    let _ = sock.write_all(&payload).await;
                    let _ = sock.shutdown().await;
                }
            });
        }
    });

    // (a) Authentic handshake succeeds
    let auth_pkt = ZeroOracleProbeGuard::seal_handshake(&key, now, b"hello-flx100").unwrap();
    let resp_ok = send_and_read_all(addr, &auth_pkt).await;
    assert_eq!(resp_ok, b"AUTH_OK:hello-flx100");

    // (b) Replayed handshake, wrong MAC, HTTP GET probe, and expired timestamp ALL receive
    //     the EXACT SAME decoy response (zero distinguishing protocol error code!).
    let mut wrong_mac = ZeroOracleProbeGuard::seal_handshake(&key, now, b"x").unwrap();
    wrong_mac[30] ^= 0xFF;
    let expired = ZeroOracleProbeGuard::seal_handshake(&key, now - 600, b"old").unwrap();
    for probe in [
        auth_pkt.as_slice(),
        wrong_mac.as_slice(),
        b"GET / HTTP/1.1\r\nHost: example.com\r\n\r\n".as_slice(),
        expired.as_slice(),
    ] {
        let resp = send_and_read_all(addr, probe).await;
        assert_eq!(resp, expected_decoy);
    }
    srv.await.unwrap();
    assert_eq!(guard.stats().authentic_total, 1);
    assert_eq!(guard.stats().deflected_total, 4);

    // (c) SilentDrop policy returns uniform SilentDrop for every invalid probe type.
    let silent = ZeroOracleProbeGuard::new(key, ProbeDefensePolicy::SilentDrop);
    assert_eq!(
        silent.evaluate_handshake(b"short", now),
        ProbeVerdict::SilentDrop
    );
    assert_eq!(
        silent.evaluate_handshake(&wrong_mac, now),
        ProbeVerdict::SilentDrop
    );
    assert_eq!(
        silent.evaluate_handshake(&expired, now),
        ProbeVerdict::SilentDrop
    );
}

async fn send_and_read_all(addr: std::net::SocketAddr, data: &[u8]) -> Vec<u8> {
    let mut s = TcpStream::connect(addr).await.unwrap();
    s.write_all(data).await.unwrap();
    let mut out = Vec::new();
    s.read_to_end(&mut out).await.unwrap();
    out
}

#[test]
fn regression_p1_2_wireguard_debug_redacts_secrets_and_amneziawg_blocks_oom_dos() {
    let local_priv = [
        211, 212, 213, 214, 215, 216, 217, 218, 219, 220, 221, 222, 223, 224, 225, 226, 227, 228,
        229, 230, 231, 232, 233, 234, 235, 236, 237, 238, 239, 240, 241, 242,
    ];
    let peer_pub = [0x11u8; 32];
    let psk = [
        171, 172, 173, 174, 175, 176, 177, 178, 179, 180, 181, 182, 183, 184, 185, 186, 187, 188,
        189, 190, 191, 192, 193, 194, 195, 196, 197, 198, 199, 200, 201, 202,
    ];

    // 1. Custom Debug MUST redact both local_private and preshared_key (zero secret leakage).
    let wg = WireGuardOutbound::new(
        "wg-redacted-test",
        TargetAddr::Domain("127.0.0.1".into(), 51820),
        local_priv,
        peer_pub,
        Some(psk),
        Some(AmneziaWgConfig::sample_obfuscation()),
    );
    let dbg_out = format!("{wg:?}");
    assert!(dbg_out.contains("local_private: \"[REDACTED]\""));
    assert!(dbg_out.contains("preshared_key: \"[REDACTED]\""));
    assert!(
        !dbg_out.contains("211, 212, 213"),
        "Debug output leaked local_private bytes: {dbg_out}"
    );
    assert!(
        !dbg_out.contains("171, 172, 173"),
        "Debug output leaked preshared_key bytes: {dbg_out}"
    );

    // 2. Oversized AmneziaWG jc / jmax / jmin / s1 / s2 rejected fail-closed (blocks ~4.29 GiB OOM DoS).
    let mut bad_jc = AmneziaWgConfig::sample_obfuscation();
    bad_jc.jc = MAX_AMNEZIA_JC + 1;
    assert!(bad_jc.validate().is_err());
    assert!(bad_jc.generate_junk_packets().is_err());

    let mut huge_oom = AmneziaWgConfig::sample_obfuscation();
    huge_oom.jc = u16::MAX;
    huge_oom.jmin = u16::MAX;
    huge_oom.jmax = u16::MAX;
    assert!(huge_oom.generate_junk_packets().is_err());

    let mut bad_jmax = AmneziaWgConfig::sample_obfuscation();
    bad_jmax.jmax = MAX_AMNEZIA_JMAX + 1;
    assert!(bad_jmax.validate().is_err());

    let mut inverted_j = AmneziaWgConfig::sample_obfuscation();
    inverted_j.jmin = 200;
    inverted_j.jmax = 100;
    assert!(inverted_j.validate().is_err());

    let mut bad_s1 = AmneziaWgConfig::sample_obfuscation();
    bad_s1.s1 = MAX_AMNEZIA_S_PAD + 1;
    assert!(bad_s1.obfuscate_outbound(&[1, 0, 0, 0, 9, 9]).is_err());

    // Also verified via WireGuardOutbound::from_node ingress boundary
    let mut opts = BTreeMap::new();
    opts.insert("private_key".into(), STANDARD.encode(local_priv));
    opts.insert("peer_public_key".into(), STANDARD.encode(peer_pub));
    opts.insert("jc".into(), "65535".into());
    opts.insert("jmax".into(), "65535".into());
    let oom_node = OutboundNode::new(
        "wg-oom-dos",
        OutboundProtocol::WireGuard,
        "127.0.0.1",
        51820,
        None,
        opts,
    );
    assert!(
        WireGuardOutbound::from_node(&oom_node).is_err(),
        "WireGuardOutbound::from_node must reject oversized AmneziaWG jc/jmax"
    );
}
