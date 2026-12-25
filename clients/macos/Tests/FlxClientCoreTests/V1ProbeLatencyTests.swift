// SPDX-License-Identifier: Apache-2.0

import Foundation
import XCTest
@testable import FlxClientCore

private final class ProbeEpochMockTransport: FlxRpcTransport, @unchecked Sendable {
    private let lock = NSLock()
    var stateVersion: UInt64 = 5
    var probeEpoch: UInt64 = 0
    var nodes: [[String: JSONValue]] = []
    var latencyResponses: [NodeLatencyResult] = []

    func call(method: String, params: JSONValue, locale: String?) async -> ResponseEnvelope {
        let snap: (UInt64, UInt64, [[String: JSONValue]], [NodeLatencyResult]) = lock.withLock {
            (stateVersion, probeEpoch, nodes, latencyResponses)
        }
        switch method {
        case "status":
            let facts: JSONValue = .object([
                "state_version": .int(Int64(snap.0)),
                "mode": .string("rule"),
                "selected_outbound": .string("HK-01"),
                "theme": .string("light"),
                "effective_theme": .string("light"),
                "locale": .string("zh-CN"),
                "active_locale": .string("zh-Hans"),
                "fake_ip": .bool(true),
                "sniffing": .bool(true),
                "kill_switch": .bool(false),
                "node_count": .int(Int64(snap.2.count)),
                "active_leases": .int(0),
                "active_isolated_proxies": .int(0),
                "sysproxy_enabled": .bool(false),
                "probe_epoch": .int(Int64(snap.1))
            ])
            return ResponseEnvelope(
                ok: true, code: .ok, stepId: method, retryable: false, facts: facts,
                activeLocale: "zh-Hans", direction: .ltr, messageKey: "status.running",
                params: [:], message: "OK", nextAction: nil, diagnostic: nil
            )
        case "nodes.list":
            return ResponseEnvelope(
                ok: true, code: .ok, stepId: method, retryable: false,
                facts: .object(["nodes": .array(snap.2.map { .object($0) })]),
                activeLocale: "zh-Hans", direction: .ltr, messageKey: "ok",
                params: [:], message: "OK", nextAction: nil, diagnostic: nil
            )
        case "nodes.test_latency":
            let newEpoch = lock.withLock { () -> UInt64 in
                probeEpoch += 1
                return probeEpoch
            }
            let encoded: [JSONValue] = snap.3.map { item in
                var obj: [String: JSONValue] = [
                    "name": .string(item.name),
                    "host": .string(item.host),
                    "port": .int(Int64(item.port)),
                    "reachable": .bool(item.reachable)
                ]
                if let rtt = item.rttMs { obj["rtt_ms"] = .int(Int64(rtt)) }
                if let err = item.error { obj["error"] = .string(err) }
                if let st = item.latencyStatus { obj["latency"] = .object(["status": .string(st)]) }
                return .object(obj)
            }
            return ResponseEnvelope(
                ok: true, code: .ok, stepId: method, retryable: false,
                facts: .object([
                    "state_version": .int(Int64(snap.0)),
                    "probe_epoch": .int(Int64(newEpoch)),
                    "results": .array(encoded),
                    "tested_count": .int(Int64(snap.3.count)),
                    "reachable_count": .int(Int64(snap.3.filter(\.reachable).count))
                ]),
                activeLocale: "zh-Hans", direction: .ltr, messageKey: "ok",
                params: [:], message: "OK", nextAction: nil, diagnostic: nil
            )
        default:
            return ResponseEnvelope(
                ok: true, code: .ok, stepId: method, retryable: false, facts: .object([:]),
                activeLocale: "zh-Hans", direction: .ltr, messageKey: "ok",
                params: [:], message: "OK", nextAction: nil, diagnostic: nil
            )
        }
    }
}

@MainActor
final class V1ProbeLatencyTests: XCTestCase {
    private func makeDefaults() -> UserDefaults {
        let suite = "flx.v1.probe.\(UUID().uuidString)"
        let ud = UserDefaults(suiteName: suite)!
        ud.removePersistentDomain(forName: suite)
        return ud
    }

    func testSsrfAndConfigSkipErrorsAreNotMislabeledAsTimeoutAndProbeEpochSyncsExternalLatencies() async throws {
        let transport = ProbeEpochMockTransport()
        transport.nodes = [
            ["name": .string("HK-01"), "protocol": .string("any_tls"), "server": .string("hk.example.com"), "port": .int(443)],
            ["name": .string("SSRF-Lit"), "protocol": .string("any_tls"), "server": .string("198.18.0.1"), "port": .int(443)],
            ["name": .string("Dead-01"), "protocol": .string("any_tls"), "server": .string("dead.example.com"), "port": .int(443)]
        ]
        let ls = GlobalLocaleStore(defaults: makeDefaults(), preferredLanguages: ["zh-Hans"], initialPreference: "zh-CN")
        let vm = AppViewModel(transport: transport, localeStore: ls, nodeOverrideDefaults: makeDefaults())
        await vm.refreshIfChanged(force: true)
        XCTAssertEqual(vm.uiRefreshCount, 1)

        // SSRF-skipped node must stay .untested (not falsely labeled "超时"), while real timeout becomes .timeout.
        transport.latencyResponses = [
            NodeLatencyResult(name: "HK-01", host: "hk.example.com", port: 443, reachable: true, rttMs: 108, error: nil, latencyStatus: "reachable_ms"),
            NodeLatencyResult(name: "SSRF-Lit", host: "198.18.0.1", port: 443, reachable: false, rttMs: nil, error: "ssrf_host_rejected", latencyStatus: "untested"),
            NodeLatencyResult(name: "Dead-01", host: "dead.example.com", port: 443, reachable: false, rttMs: nil, error: "timeout", latencyStatus: "timeout")
        ]
        await vm.testLatency(names: ["HK-01", "SSRF-Lit", "Dead-01"])
        XCTAssertEqual(vm.latencyDisplay(for: vm.nodes[0]), .measured(108))
        XCTAssertEqual(vm.latencyDisplay(for: vm.nodes[1]), .untested, "SSRF/config skip must NOT be mislabeled as timeout")
        XCTAssertEqual(vm.latencyDisplay(for: vm.nodes[2]), .timeout)

        // Simulate external CLI `flx nodes test` updating daemon probe_epoch & nodes.list without changing state_version.
        transport.probeEpoch = 2
        transport.nodes = [
            ["name": .string("HK-01"), "protocol": .string("any_tls"), "server": .string("hk.example.com"), "port": .int(443), "last_rtt_ms": .int(95), "probe_latency": .object(["status": .string("reachable_ms"), "latency_ms": .int(95)])],
            ["name": .string("SSRF-Lit"), "protocol": .string("any_tls"), "server": .string("198.18.0.1"), "port": .int(443), "probe_latency": .object(["status": .string("untested")])],
            ["name": .string("Dead-01"), "protocol": .string("any_tls"), "server": .string("dead.example.com"), "port": .int(443), "last_rtt_ms": .int(164), "probe_latency": .object(["status": .string("reachable_ms"), "latency_ms": .int(164)])]
        ]
        let refreshed = await vm.refreshIfChanged()
        XCTAssertFalse(refreshed)
        XCTAssertEqual(vm.uiRefreshCount, 1, "Idle state_version must not trigger full UI churn")
        XCTAssertEqual(vm.latencyDisplay(for: vm.nodes[0]), .measured(95))
        XCTAssertEqual(vm.latencyDisplay(for: vm.nodes[1]), .untested)
        XCTAssertEqual(vm.latencyDisplay(for: vm.nodes[2]), .measured(164), "External CLI probe recovery must clear stale timeout")
    }
}
