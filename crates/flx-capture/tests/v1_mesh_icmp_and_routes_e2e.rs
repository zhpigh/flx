//! Real E2E verification for `flx-capture` IPv4 ICMP TUN tunneling (self VIP, peer VIP,
//! approved remote subnet) and cross-subnet Mesh route / Clash Fake-IP coexistence + firewall rules.

use std::net::{IpAddr, Ipv4Addr};

use flx_capture::{
    DEFAULT_FAKE_IP_CIDR, KillSwitch, L3TunnelKind, MESH_CGNAT_CIDR, MeshRouteOs,
    MeshRoutePlanInput, TunPacketPipeline, TunPumpConfig, TunPumpDecision,
    build_ipv4_icmp_echo_request, build_mesh_route_plan, parse_ipv4_icmp_echo,
    strip_utun_pi_header, verify_ipv4_icmp_checksums, wrap_utun_pi_header,
};
use flx_core::RoutingEngine;

#[test]
fn tun_pipeline_never_drops_mesh_icmp_for_self_peer_or_advertised_subnet() {
    let cfg = TunPumpConfig::from_json_str(
        r#"{
            "mtu": 1500,
            "local_mesh_ipv4": "100.64.1.1",
            "mesh_subnets": ["192.168.55.0/24", "10.20.0.0/24"]
        }"#,
    )
    .expect("parse pump config");
    let mut pipeline = TunPacketPipeline::new(
        cfg,
        KillSwitch::new(false, true),
        RoutingEngine::compile(&[], "direct"),
    );

    // (a) Peer virtual IP in 100.64.0.0/10 -> L3FastPath (never dropped!)
    let req_peer = build_ipv4_icmp_echo_request(
        Ipv4Addr::new(100, 64, 1, 1),
        Ipv4Addr::new(100, 64, 2, 5),
        0x1122,
        1,
        64,
        b"peer-vip-ping",
    );
    let framed_peer = wrap_utun_pi_header(Some([0, 0, 0, 2]), req_peer.clone());
    match pipeline.process_raw_frame(&framed_peer) {
        TunPumpDecision::L3FastPath {
            outbound,
            tunnel_kind,
            dst_ip,
            raw_packet,
            utun_pi,
        } => {
            assert_eq!(outbound, "mesh");
            assert_eq!(tunnel_kind, L3TunnelKind::Mesh);
            assert_eq!(dst_ip, IpAddr::V4(Ipv4Addr::new(100, 64, 2, 5)));
            assert_eq!(raw_packet, req_peer);
            assert_eq!(utun_pi, Some([0, 0, 0, 2]));
        }
        other => panic!("expected Mesh L3FastPath for peer VIP ICMP, got {other:?}"),
    }

    // (b) Approved remote advertised physical subnet -> L3FastPath (never dropped!)
    let req_subnet = build_ipv4_icmp_echo_request(
        Ipv4Addr::new(100, 64, 1, 1),
        Ipv4Addr::new(192, 168, 55, 10),
        0x3344,
        2,
        64,
        b"remote-subnet-ping",
    );
    match pipeline.process_raw_frame(&req_subnet) {
        TunPumpDecision::L3FastPath {
            outbound,
            tunnel_kind,
            dst_ip,
            raw_packet,
            ..
        } => {
            assert_eq!(outbound, "mesh");
            assert_eq!(tunnel_kind, L3TunnelKind::Mesh);
            assert_eq!(dst_ip, IpAddr::V4(Ipv4Addr::new(192, 168, 55, 10)));
            assert_eq!(raw_packet, req_subnet);
        }
        other => panic!("expected Mesh L3FastPath for advertised subnet ICMP, got {other:?}"),
    }

    // (c) Local self virtual IP (100.64.1.1) -> immediate authentic ICMP Echo Reply!
    let req_self = build_ipv4_icmp_echo_request(
        Ipv4Addr::new(100, 64, 2, 5),
        Ipv4Addr::new(100, 64, 1, 1),
        0x5566,
        3,
        64,
        b"self-vip-ping",
    );
    let framed_self = wrap_utun_pi_header(Some([0, 0, 0, 2]), req_self);
    let TunPumpDecision::ReplyFrame(resp) = pipeline.process_raw_frame(&framed_self) else {
        panic!("expected authentic ICMP Echo Reply for self virtual IP");
    };
    let (pi, inner) = strip_utun_pi_header(&resp);
    assert_eq!(pi, Some([0, 0, 0, 2]));
    assert!(verify_ipv4_icmp_checksums(inner));
    let view = parse_ipv4_icmp_echo(inner).expect("parse self echo reply");
    assert!(view.is_echo_reply());
    assert_eq!(view.src_ip, Ipv4Addr::new(100, 64, 1, 1));
    assert_eq!(view.dst_ip, Ipv4Addr::new(100, 64, 2, 5));
    assert_eq!(view.identifier, 0x5566);
    assert_eq!(view.sequence, 3);
    assert_eq!(view.payload, b"self-vip-ping");
    assert_eq!(pipeline.stats.icmp_packets, 3);
}

#[test]
fn mesh_split_routes_coexist_with_clash_fake_ip_and_generate_os_firewall_rules() {
    let base_subnets = vec![
        "192.168.55.0/24".to_string(),
        "10.20.0.0/24".to_string(),
        // Adversarial / colliding CIDRs that MUST be rejected cleanly:
        "0.0.0.0/0".to_string(),
        "0.0.0.0/1".to_string(),
        "198.18.10.0/24".to_string(), // Clash Fake-IP overlap!
        "127.0.0.0/8".to_string(),
        "192.168.1.0/24".to_string(), // Local host LAN overlap!
    ];

    // 1. macOS coexistence plan
    let mac_plan = build_mesh_route_plan(&MeshRoutePlanInput {
        os: MeshRouteOs::MacOs,
        tun_interface: "utun10".to_string(),
        local_mesh_ipv4: Ipv4Addr::new(100, 64, 1, 1),
        local_lan_cidrs: vec!["192.168.1.0/24".to_string()],
        approved_remote_subnets: base_subnets.clone(),
        clash_fake_ip_cidr: DEFAULT_FAKE_IP_CIDR.to_string(),
        enable_subnet_router_snat: false,
        egress_lan_iface: None,
        rollback_deadline_secs: 10,
    });
    assert!(mac_plan.verify_coexistence().is_ok());
    assert_eq!(mac_plan.rollback_deadline_secs, 10);
    let cidrs: Vec<&str> = mac_plan
        .routes
        .iter()
        .map(|r| r.destination_cidr.as_str())
        .collect();
    assert_eq!(
        cidrs,
        vec![MESH_CGNAT_CIDR, "192.168.55.0/24", "10.20.0.0/24"]
    );
    assert_eq!(mac_plan.rejected_subnets.len(), 5);
    assert!(
        mac_plan
            .rejected_subnets
            .iter()
            .any(|r| r.cidr == "198.18.10.0/24" && r.reason == "overlaps_clash_fake_ip")
    );
    assert!(
        mac_plan
            .rejected_subnets
            .iter()
            .any(|r| r.cidr == "0.0.0.0/0" && r.reason == "default_route_hijack_forbidden")
    );
    assert_eq!(mac_plan.rollback_commands.len(), 3);

    // 2. Windows advfirewall ICMPv4 echo-in rule scoped strictly to flx Mesh
    let win_plan = build_mesh_route_plan(&MeshRoutePlanInput {
        os: MeshRouteOs::Windows,
        tun_interface: "flx-mesh".to_string(),
        local_mesh_ipv4: Ipv4Addr::new(100, 64, 1, 1),
        local_lan_cidrs: vec!["192.168.1.0/24".to_string()],
        approved_remote_subnets: vec!["192.168.55.0/24".to_string()],
        clash_fake_ip_cidr: DEFAULT_FAKE_IP_CIDR.to_string(),
        enable_subnet_router_snat: false,
        egress_lan_iface: None,
        rollback_deadline_secs: 10,
    });
    assert!(win_plan.verify_coexistence().is_ok());
    assert!(win_plan.firewall.interface_scoped);
    assert!(
        win_plan
            .firewall
            .apply_commands
            .iter()
            .any(|c| c.iter().any(|a| a == "advfirewall")
                && c.iter().any(|a| a == "protocol=icmpv4:8,any"))
    );
    assert_eq!(win_plan.firewall.rollback_commands.len(), 1);

    // 3. Linux iptables INPUT ICMP + FORWARD + MASQUERADE SNAT + symmetric rollback
    let linux_plan = build_mesh_route_plan(&MeshRoutePlanInput {
        os: MeshRouteOs::Linux,
        tun_interface: "flx0".to_string(),
        local_mesh_ipv4: Ipv4Addr::new(100, 64, 1, 1),
        local_lan_cidrs: vec!["192.168.1.0/24".to_string()],
        approved_remote_subnets: vec!["192.168.55.0/24".to_string()],
        clash_fake_ip_cidr: DEFAULT_FAKE_IP_CIDR.to_string(),
        enable_subnet_router_snat: true,
        egress_lan_iface: Some("eth0".to_string()),
        rollback_deadline_secs: 10,
    });
    assert!(linux_plan.verify_coexistence().is_ok());
    assert!(linux_plan.firewall.snat_enabled);
    assert_eq!(linux_plan.firewall.apply_commands.len(), 4);
    assert_eq!(linux_plan.firewall.rollback_commands.len(), 4);
    assert!(
        linux_plan
            .firewall
            .apply_commands
            .iter()
            .any(|c| c.iter().any(|a| a == "MASQUERADE"))
    );
}
