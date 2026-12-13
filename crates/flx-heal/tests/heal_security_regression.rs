//! Wave 5 P2-4 & P2-5 security/dual-stack regression tests for `flx-heal`:
//! - P2-4: HTTP probe header CRLF injection guard in `probe_captive_portal` & `dial_via_http_connect_proxy`
//! - P2-5: Dual-stack UDP wildcard bind selector (`0.0.0.0:0` for IPv4, `[::]:0` for IPv6)

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use flx_heal::{
    CaptivePortalStatus, dial_via_http_connect_proxy, probe_captive_portal, udp_bind_addr_for,
};

#[tokio::test]
async fn regression_p2_4_http_probes_reject_crlf_header_injection() {
    let dummy_addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 1);

    let portal = probe_captive_portal(
        dummy_addr,
        "evil.example\r\nX-Injected: yes",
        Duration::from_millis(100),
    )
    .await;
    assert!(matches!(
        portal,
        CaptivePortalStatus::ProbeUnreachable { ref detail } if detail.contains("CRLF")
    ));

    let proxy_err = dial_via_http_connect_proxy(
        dummy_addr,
        "evil.example\r\nProxy-Authorization: forged",
        443,
        Duration::from_millis(100),
    )
    .await
    .expect_err("CRLF in HTTP CONNECT target_host must be rejected");
    assert_eq!(proxy_err.kind(), std::io::ErrorKind::InvalidInput);
}

#[test]
fn regression_p2_5_udp_probe_bind_addr_matches_target_address_family() {
    let v4 = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1)), 53);
    let v6 = SocketAddr::new(
        IpAddr::V6(Ipv6Addr::new(0x2606, 0x4700, 0x4700, 0, 0, 0, 0, 0x1111)),
        53,
    );
    assert_eq!(udp_bind_addr_for(v4), "0.0.0.0:0");
    assert_eq!(udp_bind_addr_for(v6), "[::]:0");
}
