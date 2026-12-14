// SPDX-License-Identifier: Apache-2.0

import Foundation
import XCTest
@testable import FlxClientCore

final class Wave8LiquidTests: XCTestCase {
    func testEndStateTruthStrictGreenInvariant() {
        XCTAssertTrue(EgressTruth.verified.isVerified)
        XCTAssertFalse(EgressTruth.degraded.isVerified)
        XCTAssertFalse(EgressTruth.unreachable.isVerified)
    }

    func testPairCreateResultRedactsPlaintextUriInDebugDescription() {
        let pair = PairCreateResult(
            stateVersion: 4,
            uri: "flx://pair?relay=https%3A%2F%2Frelay.flx.example&token=SECRET_ONE_TIME_TOKEN_VALUE&pub=abcd&exp=1760000999",
            relayUrl: "https://relay.flx.example",
            pubkeyHex: "abcd",
            pubkeyFingerprint: "fp:abcd",
            tokenFingerprintSha256: "9b4f21c8e7a03d55612a9c4e7f8810bc2d3e4f5a6b7c8d9e0f1a2b3c4d5e6f70",
            routingTag: "a1b2c3d4e5f60718",
            expiresAt: 1_760_000_999,
            ttlSecs: 300
        )
        let debugText = String(reflecting: pair)
        XCTAssertFalse(debugText.contains("SECRET_ONE_TIME_TOKEN_VALUE"))
        XCTAssertFalse(debugText.contains("flx://pair?"))
        XCTAssertTrue(debugText.contains("<redacted>"))
        XCTAssertEqual(pair.shortTokenFingerprint, "fp:9b4f21c8e7a03d55")
    }

    func testLiquidRouteKindDecodesCanonicalAndAliasValues() throws {
        let decoder = JSONDecoder()
        XCTAssertEqual(
            try decoder.decode(LiquidRouteKind.self, from: Data("\"local_direct\"".utf8)),
            .localDirect
        )
        XCTAssertEqual(
            try decoder.decode(LiquidRouteKind.self, from: Data("\"peer_single_hop_egress\"".utf8)),
            .peerSingleHopEgress
        )
        XCTAssertEqual(
            try decoder.decode(LiquidRouteKind.self, from: Data("\"peer_multi_hop_cascade\"".utf8)),
            .peerMultiHopCascade
        )
        XCTAssertEqual(
            try decoder.decode(LiquidRouteKind.self, from: Data("\"pinned_bypass\"".utf8)),
            .pinnedBypass
        )
        XCTAssertEqual(
            try decoder.decode(LiquidMedium.self, from: Data("\"relay_443\"".utf8)),
            .relay443
        )
    }

    func testWave8SixLocaleCopyCoverageWithoutFallbackKeys() {
        let keys = [
            "mesh.subtab.liquid",
            "liquid.title",
            "liquid.share.auto",
            "liquid.share.always",
            "liquid.share.off",
            "liquid.truth.verified",
            "liquid.truth.degraded",
            "liquid.truth.unreachable",
            "liquid.kind.local_direct",
            "liquid.kind.pinned_bypass",
            "pair.title",
            "pair.generate",
            "pair.copy",
            "pair.fingerprint"
        ]
        for locale in ["en", "zh-Hans", "zh-Hant", "ja", "de", "ar"] {
            for key in keys {
                let translated = UiCopyCatalog.translate(key: key, chain: [locale, "en"])
                XCTAssertNotEqual(translated, key, "Missing translation for \(key) in \(locale)")
                XCTAssertFalse(translated.isEmpty)
            }
        }
    }

    @MainActor
    func testAppViewModelWave8RoutePolicyAndPairLifecycle() async throws {
        let suite = "dev.flx.tests.wave8.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defaults.removePersistentDomain(forName: suite)

        let transport = MockWave8Transport()
        let fixedNow = Date(timeIntervalSince1970: 1_760_000_000)
        let vm = AppViewModel(
            transport: transport,
            themeController: ThemeController(defaults: defaults),
            localeStore: GlobalLocaleStore(defaults: defaults, preferredLanguages: ["zh-Hans"]),
            nowProvider: { fixedNow }
        )

        await vm.fetchWave8Collections()
        XCTAssertEqual(vm.liquidStatus?.verifiedEgressCount, 2)
        XCTAssertEqual(vm.liquidStatus?.shareEgress, .auto)

        await vm.probeLiquidRoute(target: "127.0.0.1", qosClass: .controlTunnel)
        XCTAssertEqual(vm.lastLiquidDecision?.selectedKind, .pinnedBypass)
        XCTAssertEqual(vm.lastLiquidDecision?.endStateTruth, .verified)

        await vm.setShareEgressPolicy(.always)
        XCTAssertEqual(vm.liquidStatus?.shareEgress, .always)

        await vm.createPairingCode(relayUrl: "https://relay.flx.example", ttlSecs: 300)
        let session = try XCTUnwrap(vm.activePairSession)
        XCTAssertTrue(session.uri.hasPrefix("flx://pair?"))
        XCTAssertEqual(vm.remainingPairSeconds(for: session), 300)

        // L-014 negative invariant: lastEnvelope MUST strip facts.uri and NEVER contain flx://pair? or token=
        let lastEnv = try XCTUnwrap(vm.lastEnvelope)
        XCTAssertNil(lastEnv.facts["uri"], "L-014: lastEnvelope.facts must not retain plaintext uri")
        XCTAssertEqual(lastEnv.facts["routing_tag"]?.stringValue, "a1b2c3d4e5f60718")
        let lastEnvJson = String(data: try JSONEncoder().encode(lastEnv), encoding: .utf8) ?? ""
        XCTAssertFalse(lastEnvJson.contains("flx://pair?"), "L-014: lastEnvelope JSON leaked flx://pair?")
        XCTAssertFalse(lastEnvJson.contains("token="), "L-014: lastEnvelope JSON leaked token=")
        let lastEnvDebug = String(reflecting: lastEnv)
        XCTAssertFalse(lastEnvDebug.contains("flx://pair?"))
        XCTAssertFalse(lastEnvDebug.contains("token="))

        vm.clearPairingCode()
        XCTAssertNil(vm.activePairSession)
        let afterClearEnv = try XCTUnwrap(vm.lastEnvelope)
        XCTAssertNil(afterClearEnv.facts["uri"])
        let afterClearJson = String(data: try JSONEncoder().encode(afterClearEnv), encoding: .utf8) ?? ""
        XCTAssertFalse(afterClearJson.contains("flx://pair?"))
        XCTAssertFalse(afterClearJson.contains("token="))
    }
}

private final class MockWave8Transport: FlxRpcTransport, @unchecked Sendable {
    private var sharePolicy: ShareEgressPolicy = .auto

    func call(method: String, params: JSONValue, locale: String?) async -> ResponseEnvelope {
        let facts: JSONValue
        switch method {
        case "liquid.status":
            facts = .object([
                "state_version": .int(10),
                "liquid": makeLiquidJson()
            ])
        case "liquid.policy":
            if let raw = params["share_egress"]?.stringValue,
               let parsed = ShareEgressPolicy(rawValue: raw) {
                sharePolicy = parsed
            }
            facts = .object([
                "state_version": .int(11),
                "liquid": makeLiquidJson()
            ])
        case "liquid.route":
            let target = params["target"]?.stringValue ?? "github.com"
            let kind = target == "127.0.0.1" ? "pinned_bypass" : "local_direct"
            facts = .object([
                "state_version": .int(11),
                "decision": .object([
                    "target": .string(target),
                    "qos_class": .string("control_tunnel"),
                    "selected_kind": .string(kind),
                    "hops": .array([.string("local-node")]),
                    "estimated_rtt_ms": .int(target == "127.0.0.1" ? 0 : 19),
                    "estimated_jitter_ms": .int(2),
                    "estimated_throughput_kbps": .int(90_000),
                    "end_state_truth": .string("verified"),
                    "reason_code": .string(target == "127.0.0.1" ? "anti_self_lockout_pinned_bypass" : "best_local_direct"),
                    "alternatives_considered": .array([])
                ])
            ])
        case "pair.create":
            facts = .object([
                "state_version": .int(12),
                "uri": .string("flx://pair?relay=https%3A%2F%2Frelay.flx.example&token=dGVzdF90b2tlbl8zMmJ5dGVzX3BsYWNlaG9sZGVy&pub=0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef&exp=1760000300"),
                "relay_url": .string("https://relay.flx.example"),
                "pubkey_hex": .string("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"),
                "pubkey_fingerprint": .string("fp:0123456789abcdef"),
                "token_fingerprint_sha256": .string("9b4f21c8e7a03d55612a9c4e7f8810bc2d3e4f5a6b7c8d9e0f1a2b3c4d5e6f70"),
                "routing_tag": .string("a1b2c3d4e5f60718"),
                "expires_at": .int(1_760_000_300),
                "ttl_secs": .int(300),
                "zero_audit_plaintext": .bool(true),
                "auth_domain_separated": .bool(true)
            ])
        default:
            facts = .object([:])
        }
        return ResponseEnvelope(
            ok: true,
            code: .ok,
            stepId: method,
            retryable: false,
            facts: facts,
            activeLocale: locale ?? "en",
            direction: .ltr,
            messageKey: "status.connected",
            params: [:],
            message: "OK",
            nextAction: nil,
            diagnostic: nil
        )
    }

    private func makeLiquidJson() -> JSONValue {
        .object([
            "local_node_id": .string("local-node"),
            "share_egress": .string(sharePolicy.rawValue),
            "paired_nodes_count": .int(3),
            "verified_egress_count": .int(2),
            "active_edges_count": .int(4),
            "active_route_cache_count": .int(2),
            "active_pins_count": .int(0),
            "hysteresis_holds": .int(1),
            "route_switches": .int(0),
            "end_state_truth": .string("verified")
        ])
    }
}
