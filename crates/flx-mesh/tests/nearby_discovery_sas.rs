//! Real dual-UDP socket LAN nearby discovery & deterministic 6-digit SAS symmetry tests.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;

use flx_mesh::{
    LocalNearbyIdentity, NearbyDiscoveryService, PeerIdentity, derive_sas_code,
    derive_sas_code_hex, seal_nearby_beacon,
};

fn make_local_ident(seed: u8, name: &str, os: &str) -> (PeerIdentity, LocalNearbyIdentity) {
    let id = PeerIdentity::from_seed(&[seed; 32]).expect("peer identity");
    let local = LocalNearbyIdentity {
        node_id: id.node_id().to_string(),
        device_name: name.to_string(),
        os_type: os.to_string(),
        pubkey_hex: id.pubkey_hex().to_string(),
        pubkey_fingerprint: id.pubkey_fingerprint().to_string(),
        listen_port: 0,
    };
    (id, local)
}

fn is_valid_sas_format(sas: &str) -> bool {
    let bytes = sas.as_bytes();
    bytes.len() == 7
        && bytes[3] == b' '
        && bytes[0..3].iter().all(|b| b.is_ascii_digit())
        && bytes[4..7].iter().all(|b| b.is_ascii_digit())
}

#[test]
fn sas_code_is_deterministic_symmetric_and_six_digits() {
    for i in 1u8..=50u8 {
        let a = PeerIdentity::from_seed(&[i; 32]).unwrap();
        let b = PeerIdentity::from_seed(&[i.wrapping_add(100); 32]).unwrap();
        let ab = derive_sas_code(a.pubkey_bytes(), b.pubkey_bytes());
        let ba = derive_sas_code(b.pubkey_bytes(), a.pubkey_bytes());
        assert_eq!(ab, ba, "SAS must be symmetric for seed {i}");
        assert!(is_valid_sas_format(&ab), "invalid SAS format: {ab}");

        let ab_hex = derive_sas_code_hex(a.pubkey_hex(), b.pubkey_hex()).unwrap();
        let ba_hex = derive_sas_code_hex(b.pubkey_hex(), a.pubkey_hex()).unwrap();
        assert_eq!(ab, ab_hex);
        assert_eq!(ab_hex, ba_hex);
    }

    assert!(derive_sas_code_hex("not-hex", "abcd").is_err());
}

#[tokio::test]
async fn dual_local_udp_sockets_discover_each_other_and_filter_self() {
    let (id_a, ident_a) = make_local_ident(11, "Study Mac mini", "macos");
    let (_id_b, ident_b) = make_local_ident(22, "Living Room iPhone", "ios");

    let loop_zero = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0);
    let svc_a = NearbyDiscoveryService::start(loop_zero, None, ident_a.clone())
        .await
        .expect("start svc_a");
    let svc_b = NearbyDiscoveryService::start(loop_zero, None, ident_b.clone())
        .await
        .expect("start svc_b");

    // Verify self-beacon sent directly to own socket is ignored
    let self_pkt = seal_nearby_beacon(&ident_a, false).unwrap();
    let probe_sock = tokio::net::UdpSocket::bind(loop_zero).await.unwrap();
    probe_sock
        .send_to(&self_pkt, svc_a.local_udp_addr)
        .await
        .unwrap();
    // Send tampered ciphertext -> must be silently dropped
    let mut tampered = seal_nearby_beacon(&ident_b, false).unwrap();
    let last = tampered.len() - 1;
    tampered[last] ^= 0xFF;
    probe_sock
        .send_to(&tampered, svc_a.local_udp_addr)
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(40)).await;
    assert!(
        svc_a.snapshot_devices(id_a.pubkey_hex(), &[]).is_empty(),
        "self beacon and tampered beacon must be filtered"
    );

    // Real active discovery between svc_a and svc_b
    let found_by_a = svc_a
        .discover_once(Duration::from_millis(120), &[svc_b.local_udp_addr], &[])
        .await
        .expect("discover a->b");
    assert_eq!(found_by_a.len(), 1);
    assert_eq!(found_by_a[0].device_name, "Living Room iPhone");
    assert_eq!(found_by_a[0].os_type, "ios");
    assert!(!found_by_a[0].trusted);
    assert!(is_valid_sas_format(&found_by_a[0].sas_code));

    // svc_b should also have learned about svc_a from the probe, and with trusted set marked true
    let trusted_fps = vec![id_a.pubkey_fingerprint().to_string()];
    let found_by_b = svc_b
        .discover_once(
            Duration::from_millis(80),
            &[svc_a.local_udp_addr],
            &trusted_fps,
        )
        .await
        .expect("discover b->a");
    assert_eq!(found_by_b.len(), 1);
    assert_eq!(found_by_b[0].device_name, "Study Mac mini");
    assert_eq!(found_by_b[0].os_type, "macos");
    assert!(found_by_b[0].trusted);
    assert_eq!(
        found_by_a[0].sas_code, found_by_b[0].sas_code,
        "both peers must compute identical 6-digit SAS code"
    );

    svc_a.shutdown().await;
    svc_b.shutdown().await;
}
