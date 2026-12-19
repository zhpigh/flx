// SPDX-License-Identifier: Apache-2.0

import XCTest
@testable import FlxIosModels

final class FlxIosWave86L1Tests: XCTestCase {
    func testDecodesWave83To85FfiL1SummaryPayload() {
        let modes = FlxRoutingMode.allCases.map { "\"\($0.rawValue)\"" }.joined(separator: ",")
        let sample = """
        {
          "schema": "flx.ffi.l1_summary.v1",
          "abi_version": 65536,
          "protocol_ladder": {
            "tiers": ["quic_high_throughput", "stealth_tcp_utls", "covert_tunnel", "fallback"],
            "default_tier": "quic_high_throughput",
            "strict_hold_supported": true
          },
          "pq_hybrid": {
            "enabled": true,
            "suite": "hybrid_x25519_ml_kem_768",
            "label": "X25519+ML-KEM-768",
            "standard": "FIPS-203",
            "wire_key_share_bytes": 1216,
            "anti_downgrade": true
          },
          "l1_pipes": {
            "stream": {"version": "sovereign.stream.v1", "capabilities": ["fec_xor", "abr"]},
            "transfer": {"version": "sovereign.transfer.v1", "capabilities": ["chunked_resume"]},
            "sync": {"version": "sovereign.sync.v1", "capabilities": ["opaque_ciphertext"]},
            "tunnel": {"version": "sovereign.tunnel.v1", "capabilities": ["strict_hold"]}
          },
          "l1_observability": {
            "active_tunnels": true,
            "split_dns": true,
            "zero_fake_0ms_probe": true
          },
          "multipath_dtn": {
            "enabled": true,
            "roam_target_ms": 300,
            "bounded_outage_queue": true
          },
          "capture_har": {
            "fail_closed_privacy_bypass": true,
            "har_version": "1.2"
          },
          "routing_5d": {
            "mn_multi_exit": true,
            "geo_hot_reload": true,
            "magicdns_flx_isolated": true
          },
          "anti_dpi_morph": {
            "enabled": true,
            "max_overhead_pct": 15
          },
          "utun_self_heal": {
            "anti_loopback_tcp_udp_quic": true,
            "roam_target_ms": 300
          },
          "nat_traversal": {
            "multi_stun": true,
            "upnp_pcp": true,
            "relay_zero_sec_p2p_upgrade": true
          },
          "routing_modes": [\(modes)]
        }
        """

        guard let summary = FlxL1Summary.parse(json: sample) else {
            XCTFail("Failed to decode FlxL1Summary from FFI JSON payload")
            return
        }
        XCTAssertTrue(summary.isWave86Compliant)
        XCTAssertTrue(summary.isWave88Compliant)
        XCTAssertEqual(summary.protocolLadder.defaultTier, "quic_high_throughput")
        XCTAssertTrue(summary.protocolLadder.strictHoldSupported)
        XCTAssertTrue(summary.l1Observability.activeTunnels)
        XCTAssertTrue(summary.l1Observability.splitDns)
        XCTAssertTrue(summary.l1Observability.zeroFake0msProbe)
        XCTAssertTrue(summary.multipathDtn.enabled)
        XCTAssertEqual(summary.multipathDtn.roamTargetMs, 300)
        XCTAssertTrue(summary.multipathDtn.boundedOutageQueue)
        XCTAssertTrue(summary.captureHar.failClosedPrivacyBypass)
        XCTAssertEqual(summary.captureHar.harVersion, "1.2")
        XCTAssertEqual(summary.routing5d?.mnMultiExit, true)
        XCTAssertEqual(summary.routing5d?.geoHotReload, true)
        XCTAssertEqual(summary.routing5d?.magicdnsFlxIsolated, true)
        XCTAssertEqual(summary.antiDpiMorph?.enabled, true)
        XCTAssertEqual(summary.antiDpiMorph?.maxOverheadPct, 15)
        XCTAssertEqual(summary.utunSelfHeal?.antiLoopbackTcpUdpQuic, true)
        XCTAssertEqual(summary.utunSelfHeal?.roamTargetMs, 300)
        XCTAssertEqual(summary.natTraversal?.multiStun, true)
        XCTAssertEqual(summary.natTraversal?.upnpPcp, true)
        XCTAssertEqual(summary.natTraversal?.relayZeroSecP2pUpgrade, true)
        XCTAssertEqual(summary.routingModes.count, 3)
    }

    func testZeroFake0msLatencyFormatterRendersEmDashForUnmeasuredOrZero() {
        XCTAssertEqual(FlxLatencyFormatter.formatMs(nil), "—")
        XCTAssertEqual(FlxLatencyFormatter.formatMs(0), "—")
        XCTAssertEqual(FlxLatencyFormatter.formatMs(-12), "—")
        XCTAssertEqual(FlxLatencyFormatter.formatMs(1), "1 ms")
        XCTAssertEqual(FlxLatencyFormatter.formatMs(38), "38 ms")
    }

    func testPacketTunnelMemoryBudgetStaysStrictlyUnder15MB() {
        XCTAssertEqual(FlxL1Summary.packetTunnelMemoryHardLimitBytes, 15 * 1024 * 1024)
        let okSnap = FlxTunnelMemoryBudget.evaluate(footprintBytes: 10 * 1024 * 1024)
        XCTAssertTrue(okSnap.withinBudget)
        let overSnap = FlxTunnelMemoryBudget.evaluate(footprintBytes: 15 * 1024 * 1024)
        XCTAssertFalse(overSnap.withinBudget)
    }
}
