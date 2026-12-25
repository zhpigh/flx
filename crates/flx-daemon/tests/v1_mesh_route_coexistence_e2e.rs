//! Real E2E verification for `flx-daemon` cross-subnet Mesh route coexistence (`mesh.route_plan`),
//! approved subnet synchronization into `TunPacketPipeline`, and Clash Fake-IP (`198.18.0.0/15`)
//! coexistence without host default-route hijack.

use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

use flx_capture::{
    KillSwitch, L3TunnelKind, MESH_CGNAT_CIDR, TunPacketPipeline, TunPumpConfig, TunPumpDecision,
    build_ipv4_icmp_echo_request, build_ipv4_udp_packet, parse_ipv4_icmp_echo,
    verify_ipv4_icmp_checksums,
};
use flx_core::{ControlPlane, Profile, RoutingEngine, cjson as json};
use flx_daemon::{
    DaemonRuntime, RpcRequest, dispatch_rpc_with_runtime, sync_mesh_subnets_to_pipeline,
};

fn rpc(method: &str, params: serde_json::Value) -> RpcRequest {
    RpcRequest {
        jsonrpc: "2.0".to_string(),
        id: json!(1),
        method: method.to_string(),
        params,
        token: None,
        locale: None,
    }
}

fn sample_dns_query(txid: u16, host: &str) -> Vec<u8> {
    let mut out = vec![
        (txid >> 8) as u8,
        (txid & 0xFF) as u8,
        0x01,
        0x00,
        0,
        1,
        0,
        0,
        0,
        0,
        0,
        0,
    ];
    for label in host.split('.') {
        out.push(label.len() as u8);
        out.extend_from_slice(label.as_bytes());
    }
    out.push(0);
    out.extend_from_slice(&[0, 1, 0, 1]);
    out
}

#[tokio::test]
async fn daemon_mesh_route_plan_coexists_with_fake_ip_and_syncs_approved_subnets_to_tun() {
    let cp = ControlPlane::new(Profile::default(), Duration::from_secs(30));
    let rt = DaemonRuntime::new(cp);

    // 1. Advertise 3 remote peer subnets; approve 2, leave 1 pending (fail-closed!)
    for cidr in ["192.168.55.0/24", "10.20.0.0/24", "172.30.0.0/24"] {
        let env = dispatch_rpc_with_runtime(
            &rt,
            &rpc(
                "mesh.subnet_set",
                json!({
                    "actor_kind": "human",
                    "actor_id": "owner",
                    "gateway_peer_id": "peer-office",
                    "gateway_virtual_ip": "100.64.2.2",
                    "cidr": cidr,
                    "metric": 10
                }),
            ),
        )
        .await;
        assert!(env.ok, "advertise {cidr} failed: {env:?}");
    }
    for cidr in ["192.168.55.0/24", "10.20.0.0/24"] {
        let env = dispatch_rpc_with_runtime(
            &rt,
            &rpc(
                "mesh.subnet_approve",
                json!({
                    "actor_kind": "human",
                    "actor_id": "owner",
                    "gateway_peer_id": "peer-office",
                    "cidr": cidr,
                    "approve": true
                }),
            ),
        )
        .await;
        assert!(env.ok, "approve {cidr} failed: {env:?}");
    }
    // Enable local subnet sharing so Linux plan emits SNAT/MASQUERADE rules
    let share_env = dispatch_rpc_with_runtime(
        &rt,
        &rpc(
            "mesh.subnet_set",
            json!({
                "actor_kind": "human",
                "actor_id": "owner",
                "share_local_subnet": true,
                "cidrs": ["192.168.1.0/24"]
            }),
        ),
    )
    .await;
    assert!(share_env.ok);

    // 2. Verify mesh.route_plan RPC across macOS, Linux (with SNAT), and Windows
    for (os, tun_if, egress) in [
        ("macos", "utun10", None),
        ("linux", "flx0", Some("eth0")),
        ("windows", "flx-mesh", None),
    ] {
        let mut params = json!({
            "os": os,
            "tun_interface": tun_if,
            "local_lan_cidrs": ["192.168.1.0/24"],
            "clash_fake_ip_cidr": "198.18.0.0/15",
            "rollback_deadline_secs": 10
        });
        if let Some(eg) = egress {
            params["egress_lan_iface"] = json!(eg);
        }
        let env = dispatch_rpc_with_runtime(&rt, &rpc("mesh.route_plan", params)).await;
        assert!(env.ok, "mesh.route_plan ({os}) failed: {env:?}");
        assert_eq!(env.facts["coexistence_verified"], json!(true));
        assert_eq!(env.facts["approved_subnet_count"], json!(2));

        let routes = env.facts["plan"]["routes"].as_array().expect("routes");
        let cidrs: Vec<&str> = routes
            .iter()
            .filter_map(|r| r["destination_cidr"].as_str())
            .collect();
        assert!(cidrs.contains(&MESH_CGNAT_CIDR));
        assert!(cidrs.contains(&"192.168.55.0/24"));
        assert!(cidrs.contains(&"10.20.0.0/24"));
        assert!(
            !cidrs.contains(&"172.30.0.0/24"),
            "unapproved pending subnet must never enter route table"
        );
        assert!(
            !cidrs
                .iter()
                .any(|c| c.starts_with("198.18.") || *c == "0.0.0.0/0"),
            "must never overlap Fake-IP or hijack default route"
        );
        assert_eq!(env.facts["plan"]["rollback_deadline_secs"], json!(10));
        if os == "linux" {
            assert_eq!(env.facts["plan"]["firewall"]["snat_enabled"], json!(true));
        }
        if os == "windows" {
            assert_eq!(
                env.facts["plan"]["firewall"]["interface_scoped"],
                json!(true)
            );
        }
    }

    // 3. Sync approved subnets into TunPacketPipeline and verify ICMP + Fake-IP coexistence
    let mut pipeline = TunPacketPipeline::new(
        TunPumpConfig::default(),
        KillSwitch::new(false, true),
        RoutingEngine::compile(&[], "direct"),
    );
    sync_mesh_subnets_to_pipeline(&rt, &mut pipeline).await;
    let self_vip = pipeline.config.local_mesh_ipv4.expect("local mesh ipv4");

    // Self VIP ICMP Echo -> authentic Echo Reply
    let req_self = build_ipv4_icmp_echo_request(
        Ipv4Addr::new(100, 64, 2, 2),
        self_vip,
        0x7788,
        1,
        64,
        b"daemon-self-ping",
    );
    let TunPumpDecision::ReplyFrame(reply) = pipeline.process_raw_frame(&req_self) else {
        panic!("expected authentic self ICMP reply");
    };
    assert!(verify_ipv4_icmp_checksums(&reply));
    assert_eq!(parse_ipv4_icmp_echo(&reply).unwrap().src_ip, self_vip);

    // Approved remote subnet ICMP Echo -> Mesh L3FastPath (never dropped!)
    let req_remote = build_ipv4_icmp_echo_request(
        self_vip,
        Ipv4Addr::new(192, 168, 55, 10),
        0x7788,
        2,
        64,
        b"daemon-remote-subnet-ping",
    );
    assert!(matches!(
        pipeline.process_raw_frame(&req_remote),
        TunPumpDecision::L3FastPath {
            tunnel_kind: L3TunnelKind::Mesh,
            dst_ip: IpAddr::V4(ip),
            ..
        } if ip == Ipv4Addr::new(192, 168, 55, 10)
    ));

    // Unapproved pending subnet 172.30.0.10 MUST NOT enter Mesh L3FastPath
    let req_pending = build_ipv4_icmp_echo_request(
        self_vip,
        Ipv4Addr::new(172, 30, 0, 10),
        0x7788,
        3,
        64,
        b"unapproved-subnet",
    );
    assert!(!matches!(
        pipeline.process_raw_frame(&req_pending),
        TunPumpDecision::L3FastPath { .. }
    ));

    // Fake-IP DNS (198.18.0.2:53) continues working cleanly side-by-side!
    let dns_pkt = build_ipv4_udp_packet(
        Ipv4Addr::new(10, 0, 0, 5),
        Ipv4Addr::new(198, 18, 0, 2),
        51234,
        53,
        64,
        &sample_dns_query(0x4321, "api.example.com"),
    );
    assert!(matches!(
        pipeline.process_raw_frame(&dns_pkt),
        TunPumpDecision::ReplyFrame(_)
    ));
}
