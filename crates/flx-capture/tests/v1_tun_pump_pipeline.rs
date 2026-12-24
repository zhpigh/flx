//! Unit/integration tests for `flx-capture`'s pure-safe `TunPacketPipeline` and
//! `open_tun_with_handoff_or_fallback` descriptor handoff + automatic SysProxy fallback.

use std::net::Ipv4Addr;

use flx_capture::{
    CaptureMode, IpProtocol, KillSwitch, TunConfig, TunOpenOutcome, TunPacketPipeline,
    TunPumpConfig, TunPumpDecision, build_ipv4_udp_packet, open_tun_with_handoff_or_fallback,
    parse_l3_packet, strip_utun_pi_header, verify_ipv4_header_checksum, wrap_utun_pi_header,
};
use flx_core::RoutingEngine;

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

#[test]
fn tun_pipeline_answers_fake_ip_dns_and_blocks_when_killswitch_unhealthy() {
    let ks = KillSwitch::new(false, true);
    let mut pipeline = TunPacketPipeline::new(
        TunPumpConfig::default(),
        ks.clone(),
        RoutingEngine::compile(&[], "direct"),
    );

    let query = sample_dns_query(0x1234, "docs.flx.dev");
    let pkt = build_ipv4_udp_packet(
        Ipv4Addr::new(10, 0, 0, 5),
        Ipv4Addr::new(198, 18, 0, 2),
        51234,
        53,
        64,
        &query,
    );
    let framed = wrap_utun_pi_header(Some([0, 0, 0, 2]), pkt.clone());
    let TunPumpDecision::ReplyFrame(resp) = pipeline.process_raw_frame(&framed) else {
        panic!("expected Fake-IP DNS reply frame");
    };
    let (pi, inner) = strip_utun_pi_header(&resp);
    assert_eq!(pi, Some([0, 0, 0, 2]));
    assert!(verify_ipv4_header_checksum(&inner[..20]));
    let parsed = parse_l3_packet(inner).unwrap();
    assert_eq!(parsed.proto, IpProtocol::Udp);
    assert_eq!(parsed.src_port, Some(53));
    assert_eq!(parsed.dst_port, Some(51234));
    assert_eq!(pipeline.stats.dns_packets, 1);
    assert_eq!(pipeline.stats.packets_tx, 1);

    // Arm KillSwitch with unhealthy tunnel -> must reject with synthesized ICMP Unreachable
    ks.set_armed(true);
    ks.set_tunnel_healthy(false);
    let TunPumpDecision::ReplyFrame(icmp_resp) = pipeline.process_raw_frame(&pkt) else {
        panic!("expected ICMP unreachable reject packet");
    };
    let parsed_icmp = parse_l3_packet(&icmp_resp).unwrap();
    assert_eq!(parsed_icmp.proto, IpProtocol::Icmp);
    assert_eq!(pipeline.stats.rejected_packets, 1);
}

#[test]
fn open_tun_with_handoff_supports_fd_and_falls_back_to_sysproxy_without_lockout() {
    let cfg = TunConfig::default();
    let handoff = open_tun_with_handoff_or_fallback(&cfg, true, true);
    match handoff {
        TunOpenOutcome::ReadyForNativeTun { report, .. } => {
            assert_eq!(report.effective_mode, CaptureMode::TunActive);
            assert!(report.device_available);
        }
        other => panic!("expected ReadyForNativeTun for descriptor handoff, got {other:?}"),
    }

    let without_handoff = open_tun_with_handoff_or_fallback(&cfg, false, true);
    match without_handoff {
        TunOpenOutcome::Fallback {
            fallback_mode,
            report,
        } => {
            assert_eq!(fallback_mode, CaptureMode::SysProxyFallback);
            assert_eq!(report.effective_mode, CaptureMode::SysProxyFallback);
        }
        TunOpenOutcome::ReadyForNativeTun { report, .. } => {
            // Running as root/CAP_NET_ADMIN is also valid!
            assert_eq!(report.effective_mode, CaptureMode::TunActive);
        }
    }
}
