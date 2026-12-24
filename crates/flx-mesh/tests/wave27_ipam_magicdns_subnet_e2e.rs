//! Wave 27 zero-mock E2E tests:
//! - Deterministic `100.64.0.0/10` CGNAT IPAM, collision probing & explicit overrides
//! - Embedded MagicDNS (`<device>.flx` + reverse PTR + real loopback UDP RFC 1035 wire queries)
//! - `MeshEngine` sovereign lifecycle sync (disconnect/reconnect/forget immediate invalidation)
//! - Fail-closed Subnet Router approval guard, anti-loop invariants & Longest-Prefix Match

use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

use flx_mesh::{
    CGNAT_RESERVED_MAGIC_DNS_IP, IpamError, MagicDnsError, MagicDnsResolver, MeshEngine,
    MeshNetworkConfig, PeerIdentity, SovereignPairManager, SubnetApprovalState, SubnetRouteGuard,
    SubnetRouterError, VirtualIpAllocator, build_dns_query_packet, derive_deterministic_cgnat_v4,
    format_ipv4_ptr, is_valid_cgnat_host_ip, normalize_device_slug,
};
use tokio::net::UdpSocket;
use tokio::time::timeout;

#[test]
fn ipam_deterministic_cgnat_avoids_reserved_and_handles_collisions() {
    // Verify 500 distinct fingerprints always produce valid host IPs inside 100.64.0.0/10
    // and never land on .0, .255, 100.64.0.0/24, 100.127.255.0/24, or 100.100.100.100.
    for i in 0..500u32 {
        let fp = format!("sha256:{i:032x}");
        let ip1 = derive_deterministic_cgnat_v4("team-mesh", &fp, 0);
        let ip2 = derive_deterministic_cgnat_v4("team-mesh", &fp, 0);
        assert_eq!(ip1, ip2);
        assert!(is_valid_cgnat_host_ip(ip1), "invalid cgnat ip {ip1}");
        assert_ne!(ip1, CGNAT_RESERVED_MAGIC_DNS_IP);
        assert_ne!(ip1.octets()[3], 0);
        assert_ne!(ip1.octets()[3], 255);
    }

    let mut ipam = VirtualIpAllocator::new("team-mesh");
    let fp_a = "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let fp_b = "sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    // Pre-claim peer B's primary deterministic IP via explicit override for peer A
    // to prove collision detection + deterministic fallback probing.
    let b_primary = derive_deterministic_cgnat_v4("team-mesh", fp_b, 0);
    let override_a = ipam
        .assign_explicit_override("peer-a", fp_a, b_primary)
        .expect("explicit override for peer-a");
    assert_eq!(override_a.ip, b_primary);
    assert!(override_a.explicit_override && override_a.pinned);
    assert_eq!(ipam.detect_conflict(b_primary, "peer-b"), Some("peer-a"));

    // Peer B detects conflict on attempt 0 and deterministically resolves on attempt 1.
    let alloc_b = ipam
        .allocate_or_get("peer-b", fp_b)
        .expect("peer-b fallback allocation");
    assert_ne!(alloc_b.ip, b_primary);
    assert_eq!(alloc_b.collision_probes, 1);
    assert_eq!(
        alloc_b.ip,
        derive_deterministic_cgnat_v4("team-mesh", fp_b, 1)
    );

    // Idempotent once paired.
    let alloc_b_again = ipam.allocate_or_get("peer-b", fp_b).expect("idempotent");
    assert_eq!(alloc_b_again.ip, alloc_b.ip);

    // Explicit override rejects occupied, out-of-range, and reserved addresses.
    assert_eq!(
        ipam.assign_explicit_override("peer-b", fp_b, b_primary),
        Err(IpamError::IpAlreadyAssigned {
            ip: b_primary,
            owner_peer_id: "peer-a".to_string(),
        })
    );
    assert_eq!(
        ipam.assign_explicit_override("peer-b", fp_b, Ipv4Addr::new(192, 168, 1, 10)),
        Err(IpamError::OutsideCgnatRange(Ipv4Addr::new(192, 168, 1, 10)))
    );
    assert_eq!(
        ipam.assign_explicit_override("peer-b", fp_b, CGNAT_RESERVED_MAGIC_DNS_IP),
        Err(IpamError::ReservedAddress(CGNAT_RESERVED_MAGIC_DNS_IP))
    );
    assert_eq!(
        ipam.assign_explicit_override("peer-b", fp_b, Ipv4Addr::new(100, 65, 2, 0)),
        Err(IpamError::ReservedAddress(Ipv4Addr::new(100, 65, 2, 0)))
    );
    assert_eq!(
        ipam.assign_explicit_override("peer-b", fp_b, Ipv4Addr::new(100, 65, 2, 255)),
        Err(IpamError::ReservedAddress(Ipv4Addr::new(100, 65, 2, 255)))
    );
}

#[tokio::test]
async fn magic_dns_forward_reverse_injection_rejection_and_live_udp_wire() {
    // Reject path, label, control, bidi, and reserved name injections.
    assert_eq!(
        normalize_device_slug("Mac Studio_01").expect("valid slug"),
        "mac-studio-01"
    );
    for bad in [
        "../etc/passwd",
        "evil.com",
        "foo/bar",
        "foo\\bar",
        "node\0null",
        "dev\u{202E}rtl",
        "dev;rm",
        "localhost",
        "flx",
    ] {
        assert!(
            normalize_device_slug(bad).is_err(),
            "unsafe device name '{bad}' MUST be rejected"
        );
    }

    let mut dns = MagicDnsResolver::new();
    let ip_mac = Ipv4Addr::new(100, 65, 10, 42);
    let rec = dns
        .register_trusted_peer("peer-mac", "Mac Studio_01", ip_mac, true)
        .expect("register peer");
    assert_eq!(rec.fqdn, "mac-studio-01.flx");
    assert_eq!(rec.reverse_ptr, "42.10.65.100.in-addr.arpa");

    // Slug hijacking by another peer is rejected.
    assert_eq!(
        dns.register_trusted_peer(
            "peer-attacker",
            "mac-studio-01",
            Ipv4Addr::new(100, 65, 10, 99),
            true
        ),
        Err(MagicDnsError::SlugConflict {
            slug: "mac-studio-01".to_string(),
            owner_peer_id: "peer-mac".to_string(),
        })
    );

    // Forward A, route query (ssh/ping <device>.flx), and reverse PTR resolution.
    assert_eq!(dns.resolve_a("mac-studio-01.flx"), Some(ip_mac));
    assert_eq!(dns.resolve_a("MAC-STUDIO-01.FLX."), Some(ip_mac));
    assert_eq!(dns.resolve_a("evil.mac-studio-01.flx"), None);
    let route = dns
        .resolve_route("mac-studio-01.flx")
        .expect("ssh/ping route query");
    assert_eq!(route.target_ip, ip_mac);
    assert_eq!(route.peer_id, "peer-mac");
    assert_eq!(
        dns.resolve_ptr(&format_ipv4_ptr(ip_mac)),
        Some("mac-studio-01.flx".to_string())
    );

    // Real loopback UDP MagicDNS RFC 1035 query/response roundtrip (zero mock).
    let srv_sock = UdpSocket::bind("127.0.0.1:0").await.expect("bind dns srv");
    let srv_addr = srv_sock.local_addr().expect("srv addr");
    let cli_sock = UdpSocket::bind("127.0.0.1:0").await.expect("bind dns cli");

    let q_a = build_dns_query_packet(0x4242, "mac-studio-01.flx", 1);
    cli_sock.send_to(&q_a, srv_addr).await.expect("send A");
    let mut rx = [0u8; 512];
    let (n, from) = srv_sock.recv_from(&mut rx).await.expect("srv recv");
    let ans = dns.answer_dns_packet(&rx[..n]).expect("answer A");
    srv_sock.send_to(&ans, from).await.expect("send reply");
    let (rn, _) = timeout(Duration::from_secs(1), cli_sock.recv_from(&mut rx))
        .await
        .expect("reply wait")
        .expect("cli recv");
    assert_eq!(&rx[0..2], &[0x42, 0x42]);
    assert_eq!(rx[3] & 0x0F, 0, "expected NOERROR RCODE");
    assert_eq!(&rx[rn - 4..rn], &ip_mac.octets());

    // Disconnecting immediately invalidates forward, PTR, and UDP DNS (returns NXDOMAIN).
    assert!(dns.set_peer_connected("peer-mac", false));
    assert_eq!(dns.resolve_a("mac-studio-01.flx"), None);
    assert_eq!(dns.resolve_ptr(&format_ipv4_ptr(ip_mac)), None);
    let nx = dns.answer_dns_packet(&q_a).expect("answer NXDOMAIN");
    assert_eq!(nx[3] & 0x0F, 3, "disconnected peer MUST return NXDOMAIN");

    // Reconnecting restores immediately; forgetting purges permanently.
    assert!(dns.set_peer_connected("peer-mac", true));
    assert_eq!(dns.resolve_a("mac-studio-01.flx"), Some(ip_mac));
    assert!(dns.forget_peer("peer-mac"));
    assert_eq!(dns.resolve_a("mac-studio-01.flx"), None);
    assert_eq!(dns.resolve_ptr_ip(ip_mac), None);
}

#[test]
fn mesh_engine_sovereign_lifecycle_syncs_ipam_magic_dns_and_subnet_guard() {
    let (sovereign, host_id) = SovereignPairManager::from_seed(
        [21u8; 32],
        "https://relay.flx.network:443".to_string(),
        1000,
    )
    .expect("host sovereign");
    let mut engine = MeshEngine::from_sovereign(
        host_id,
        sovereign,
        MeshNetworkConfig::zero_account("studio", "shared-secret"),
    );
    let pairing = engine.export_permanent_pairing(None).expect("pairing view");
    let peer_id_obj = PeerIdentity::from_seed(&[22u8; 32]).expect("peer id");

    let pending = engine
        .submit_permanent_pair_request(
            &pairing.short_code,
            peer_id_obj.pubkey_hex(),
            "Linux Build Box",
            1001,
        )
        .expect("submit pair");
    // Before approval: MagicDNS MUST NOT resolve.
    assert_eq!(engine.magic_dns.resolve_a("linux-build-box.flx"), None);

    let approved = engine
        .approve_pending_peer(&pending.request_id, true, 1002)
        .expect("approve");
    let ip_first = engine
        .magic_dns
        .resolve_a("linux-build-box.flx")
        .expect("resolved after approve");
    assert!(is_valid_cgnat_host_ip(ip_first));
    assert_eq!(
        engine.magic_dns.resolve_ptr_ip(ip_first),
        Some("linux-build-box.flx".to_string())
    );

    // Advertise & approve a subnet route on the trusted peer.
    engine
        .subnet_guard
        .advertise_route(
            &approved.peer_id,
            IpAddr::V4(ip_first),
            "192.168.50.0/24",
            10,
            1003,
        )
        .expect("advertise");
    engine
        .subnet_guard
        .approve_route(&approved.peer_id, "192.168.50.0/24", 1004)
        .expect("approve subnet");
    assert!(
        engine
            .subnet_guard
            .lookup(IpAddr::V4(Ipv4Addr::new(192, 168, 50, 9)))
            .is_some()
    );

    // Disconnect immediately revokes MagicDNS + Subnet routing while keeping IPAM pin.
    engine
        .disconnect_trusted_peer(&approved.peer_id, 1005)
        .expect("disconnect");
    assert_eq!(engine.magic_dns.resolve_a("linux-build-box.flx"), None);
    assert!(
        engine
            .subnet_guard
            .lookup(IpAddr::V4(Ipv4Addr::new(192, 168, 50, 9)))
            .is_none()
    );

    // Reconnect restores exact same pinned IP + MagicDNS + Subnet route.
    engine
        .reconnect_trusted_peer(&approved.peer_id, 1006)
        .expect("reconnect");
    assert_eq!(
        engine.magic_dns.resolve_a("linux-build-box.flx"),
        Some(ip_first)
    );
    assert!(
        engine
            .subnet_guard
            .lookup(IpAddr::V4(Ipv4Addr::new(192, 168, 50, 9)))
            .is_some()
    );

    // Forget permanently purges IPAM, MagicDNS, and subnet routes.
    engine
        .forget_trusted_peer(&approved.peer_id)
        .expect("forget");
    assert_eq!(engine.magic_dns.resolve_a("linux-build-box.flx"), None);
    assert!(engine.ipam.lookup_by_peer(&approved.peer_id).is_none());
    assert!(engine.subnet_guard.list_all().is_empty());
}

#[test]
fn subnet_router_fail_closed_approval_lpm_and_loop_prevention() {
    let mut guard = SubnetRouteGuard::new("node-local");
    guard.add_local_subnet("10.0.0.0/24").expect("local lan");
    guard.set_peer_trusted("gw-office", true);
    guard.set_peer_trusted("gw-lab", true);

    let gw_office_vip = IpAddr::V4(Ipv4Addr::new(100, 65, 1, 10));
    let gw_lab_vip = IpAddr::V4(Ipv4Addr::new(100, 65, 1, 20));

    // Untrusted peer cannot advertise.
    assert_eq!(
        guard.advertise_route("gw-unknown", gw_office_vip, "192.168.1.0/24", 10, 100),
        Err(SubnetRouterError::UntrustedGateway(
            "gw-unknown".to_string()
        ))
    );

    // Anti-loop guards reject default route, self-gateway, CGNAT overlap, local LAN overlap, and gateway VIP containment.
    assert!(matches!(
        guard.advertise_route("gw-office", gw_office_vip, "0.0.0.0/0", 1, 100),
        Err(SubnetRouterError::DefaultRouteRequiresExitNode(_))
    ));
    guard.set_peer_trusted("node-local", true);
    assert!(matches!(
        guard.advertise_route("node-local", gw_office_vip, "192.168.99.0/24", 1, 100),
        Err(SubnetRouterError::LoopDetected { .. })
    ));
    assert!(matches!(
        guard.advertise_route("gw-office", gw_office_vip, "100.65.0.0/16", 1, 100),
        Err(SubnetRouterError::LoopDetected { .. })
    ));
    assert!(matches!(
        guard.advertise_route("gw-office", gw_office_vip, "10.0.0.0/24", 1, 100),
        Err(SubnetRouterError::LoopDetected { .. })
    ));
    assert!(matches!(
        guard.advertise_route(
            "gw-office",
            IpAddr::V4(Ipv4Addr::new(172, 16, 5, 1)),
            "172.16.5.0/24",
            1,
            100
        ),
        Err(SubnetRouterError::LoopDetected { .. })
    ));

    // Fail-closed: advertised routes start PendingApproval and DO NOT route until approved.
    let pending_16 = guard
        .advertise_route("gw-office", gw_office_vip, "192.168.0.0/16", 1, 101)
        .expect("adv /16");
    let pending_24 = guard
        .advertise_route("gw-office", gw_office_vip, "192.168.1.0/24", 10, 102)
        .expect("adv /24");
    let pending_25 = guard
        .advertise_route("gw-lab", gw_lab_vip, "192.168.1.128/25", 200, 103)
        .expect("adv /25");
    assert_eq!(pending_16.state, SubnetApprovalState::PendingApproval);
    assert_eq!(pending_24.state, SubnetApprovalState::PendingApproval);
    assert_eq!(pending_25.state, SubnetApprovalState::PendingApproval);
    assert!(
        guard
            .lookup(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 200)))
            .is_none(),
        "unapproved routes MUST NEVER take effect"
    );

    // Approve all three and verify strict Longest-Prefix Match (LPM) overrides metric.
    guard
        .approve_route("gw-office", "192.168.0.0/16", 104)
        .expect("ok");
    guard
        .approve_route("gw-office", "192.168.1.0/24", 105)
        .expect("ok");
    guard
        .approve_route("gw-lab", "192.168.1.128/25", 106)
        .expect("ok");

    let d_25 = guard
        .lookup(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 200)))
        .expect("match /25");
    assert_eq!(d_25.route.gateway_peer_id, "gw-lab");
    assert_eq!(d_25.matched_prefix_len, 25);

    let d_24 = guard
        .lookup(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 10)))
        .expect("match /24");
    assert_eq!(d_24.route.gateway_peer_id, "gw-office");
    assert_eq!(d_24.matched_prefix_len, 24);

    // Split-horizon forwarding loop guard rejects hairpinning back to ingress peer.
    assert!(matches!(
        guard.check_forwarding_loop(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 200)), "gw-lab"),
        Err(SubnetRouterError::LoopDetected { .. })
    ));
    assert!(
        guard
            .check_forwarding_loop(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 200)), "gw-office")
            .is_ok()
    );

    // Revoking /25 immediately falls back to /24.
    guard
        .revoke_route("gw-lab", "192.168.1.128/25", 107)
        .expect("revoke");
    let fallback = guard
        .lookup(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 200)))
        .expect("fallback /24");
    assert_eq!(fallback.route.gateway_peer_id, "gw-office");
    assert_eq!(fallback.matched_prefix_len, 24);
}
