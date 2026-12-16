//! Wave 26–28 security audit negative regression suite (`flx-capture`):
//! - P1-1: `ProxySnapshotFile::load` refuses symlinks (`O_NOFOLLOW`)
//! - P1-3: `utun` route commands emit `-interface` for interface fallback, emit bypass routes for
//!   `CgnatMesh`/`PrivateLan`/`Custom`, sanitize flag injection, and `TunLoopGuard` catches
//!   IPv4-mapped IPv6 (`::ffff:127.0.0.1` / `::ffff:<proxy_ip>`).

use std::fs;
use std::io::ErrorKind;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::{SystemTime, UNIX_EPOCH};

use flx_capture::{
    ProxySnapshotFile, TunLoopGuard, TunRoutePlannerInput, build_ipv6_udp_packet,
    build_macos_utun_route_plan, parse_l3_packet,
};

#[cfg(unix)]
#[test]
fn p1_1_proxy_snapshot_load_refuses_symlink() {
    use std::os::unix::fs::symlink;

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("flx-p11-snap-{}-{nanos}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let real_file = dir.join("real.json");
    fs::write(&real_file, "{}").unwrap();
    let link_file = dir.join("snap-link.json");
    symlink(&real_file, &link_file).unwrap();

    let store = ProxySnapshotFile::new(&link_file);
    let err = store.load().unwrap_err();
    assert_eq!(
        err.kind(),
        ErrorKind::PermissionDenied,
        "ProxySnapshotFile::load MUST refuse symlinks, got: {err}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn p1_3_utun_route_cmds_emit_interface_flag_bypass_cidrs_and_block_flag_injection() {
    let input = TunRoutePlannerInput {
        tun_interface: "-evil-flag".into(),
        tun_ipv4: Ipv4Addr::new(198, 18, 0, 1),
        tun_ipv6: Some("fd18:198::1".parse().unwrap()),
        fake_ip_cidr: "-bad-cidr".into(),
        primary_egress_iface: Some("en0".into()),
        default_gateway_v4: None,
        default_gateway_v6: None,
        proxy_server_ips: vec![IpAddr::V4(Ipv4Addr::new(1, 2, 3, 4))],
        control_plane_ips: vec![IpAddr::V4(Ipv4Addr::new(203, 0, 113, 5))],
        extra_bypass_cidrs: vec!["10.20.0.0/16".into()],
    };

    let plan = build_macos_utun_route_plan(&input, 1);
    assert_eq!(plan.tun_interface, "utun9");
    assert_eq!(plan.takeover_routes[0].destination_cidr, "198.18.0.0/16");

    // Verify `-interface en0` is emitted for proxy egress, CGNAT, PrivateLan, and Custom CIDRs
    for expected_cidr in [
        "1.2.3.4/32",
        "203.0.113.5/32",
        "100.64.0.0/10",
        "192.168.0.0/16",
        "10.20.0.0/16",
    ] {
        let found = plan.dry_run_commands.iter().any(|cmd| {
            cmd.iter().any(|a| a == expected_cidr)
                && cmd
                    .windows(2)
                    .any(|w| w[0] == "-interface" && w[1] == "en0")
        });
        assert!(
            found,
            "missing /sbin/route bypass with `-interface en0` for {expected_cidr}: {:?}",
            plan.dry_run_commands
        );
    }

    // Verify no command argument injects a spoofed `-evil-flag` or `-bad-cidr`
    for cmd in &plan.dry_run_commands {
        assert!(!cmd.iter().any(|a| a == "-evil-flag" || a == "-bad-cidr"));
    }
}

#[test]
fn p1_3_tun_loop_guard_catches_ipv4_mapped_ipv6_loopback_and_protected_proxy() {
    let mut guard = TunLoopGuard::default();
    guard.protect_ip(IpAddr::V4(Ipv4Addr::new(198, 51, 100, 10)));

    let src_v6: Ipv6Addr = "fd18:198::2".parse().unwrap();
    let mapped_loopback: Ipv6Addr = "::ffff:127.0.0.1".parse().unwrap();
    let pkt_lo = build_ipv6_udp_packet(src_v6, mapped_loopback, 40000, 53, 64, b"lo");
    let parsed_lo = parse_l3_packet(&pkt_lo).unwrap();
    assert_eq!(
        guard.check_loop(&parsed_lo, None),
        Some("loopback_anti_loop")
    );

    let mapped_proxy: Ipv6Addr = "::ffff:198.51.100.10".parse().unwrap();
    let pkt_proxy = build_ipv6_udp_packet(src_v6, mapped_proxy, 40001, 443, 64, b"encap");
    let parsed_proxy = parse_l3_packet(&pkt_proxy).unwrap();
    assert_eq!(
        guard.check_loop(&parsed_proxy, None),
        Some("protected_outbound_ip")
    );
}
