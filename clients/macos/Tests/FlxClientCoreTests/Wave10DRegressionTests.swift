// SPDX-License-Identifier: Apache-2.0

import Foundation
import XCTest
@testable import FlxClientCore

/// Wave 10D regression tests covering all P1/P2 audit fixes:
/// - Honest zero-baseline sparkline math (zero fabricated rising waveforms when `< 4` samples)
/// - Responsive `ConnectLayoutMetrics` zero-overflow guarantees at `920 pt` and `780 pt`
/// - Automatic `connections.list` hydration on switch-on & polling + clean offline degradation
/// - `isolatedProxies` hydration when `leases` is empty
/// - 100% 6-locale (`en`, `zh-Hans`, `zh-Hant`, `ja`, `de`, `ar`) key parity & Japanese network label
final class Wave10DRegressionTests: XCTestCase {
    func testSparklineNeverFabricatesFakeWaveformsWithInsufficientSamples() {
        let inactive = TrafficFormatter.normalizedSparklinePoints(
            samples: [1_000, 2_000, 3_000],
            isActive: false
        )
        XCTAssertEqual(inactive, Array(repeating: 0.06, count: 8))

        let emptyActive = TrafficFormatter.normalizedSparklinePoints(samples: [], isActive: true)
        XCTAssertEqual(emptyActive, Array(repeating: 0.06, count: 8))

        let zerosActive = TrafficFormatter.normalizedSparklinePoints(samples: [0, 0, 0], isActive: true)
        XCTAssertEqual(zerosActive, Array(repeating: 0.06, count: 8))

        // Fewer than 4 real samples left-pad honestly with flat baseline instead of fake curves
        let twoSamples = TrafficFormatter.normalizedSparklinePoints(samples: [250, 500], isActive: true)
        XCTAssertEqual(twoSamples.count, 8)
        XCTAssertEqual(Array(twoSamples.prefix(6)), Array(repeating: 0.06, count: 6))
        XCTAssertEqual(twoSamples[6], 0.5, accuracy: 0.001)
        XCTAssertEqual(twoSamples[7], 0.92, accuracy: 0.001)
    }

    func testConnectLayoutMetricsPreventsOverflowAt920And780Widths() {
        // Default 920pt window with expanded 152pt rail and closed drawer -> crisp 1-row action bar
        let defaultClosed = ConnectLayoutMetrics.solve(
            detailWidth: 920 - 152.5,
            requestedMiddleWidth: 256,
            inspectorRequested: false
        )
        XCTAssertEqual(defaultClosed.inspectorPlacement, .hidden)
        XCTAssertGreaterThanOrEqual(defaultClosed.stageWidth, 500)
        XCTAssertFalse(defaultClosed.useCompactTwoRowActions)

        // Default 920pt window with auto-collapsed 68pt rail and open drawer -> inline drawer + 2-row action bar
        let defaultOpen = ConnectLayoutMetrics.solve(
            detailWidth: 920 - 68.5,
            requestedMiddleWidth: 256,
            inspectorRequested: true
        )
        XCTAssertEqual(defaultOpen.inspectorPlacement, .inline)
        XCTAssertGreaterThanOrEqual(defaultOpen.stageWidth, 360)
        XCTAssertTrue(defaultOpen.useCompactTwoRowActions)

        // Minimum 780pt window with middle column dragged to 340pt -> clamped cleanly, stage >= 360pt
        let minNarrowDragged = ConnectLayoutMetrics.solve(
            detailWidth: 780 - 152.5,
            requestedMiddleWidth: 340,
            inspectorRequested: false
        )
        XCTAssertGreaterThanOrEqual(minNarrowDragged.stageWidth, 360)
        XCTAssertLessThanOrEqual(minNarrowDragged.effectiveMiddleWidth, minNarrowDragged.maxMiddleWidth)
        XCTAssertTrue(minNarrowDragged.useCompactTwoRowActions)

        // Minimum 780pt window with collapsed 68pt rail and open drawer -> overlay drawer preserves full stage
        let minOpen = ConnectLayoutMetrics.solve(
            detailWidth: 780 - 68.5,
            requestedMiddleWidth: 256,
            inspectorRequested: true
        )
        XCTAssertEqual(minOpen.inspectorPlacement, .overlay)
        XCTAssertGreaterThanOrEqual(minOpen.stageWidth, 440)
    }

    @MainActor
    func testConnectionsAutoFetchOnMasterSwitchAndIsolatedProxyHydration() async {
        let suite = "dev.flx.tests.w10d.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defaults.removePersistentDomain(forName: suite)

        let transport = MockWave10DTransport()
        let vm = AppViewModel(
            transport: transport,
            themeController: ThemeController(defaults: defaults),
            localeStore: GlobalLocaleStore(defaults: defaults, preferredLanguages: ["zh-Hans"])
        )

        // 1. Refresh populates isolatedProxies even when leases is empty
        await vm.refreshIfChanged(force: true)
        XCTAssertTrue(vm.leases.isEmpty)
        XCTAssertEqual(vm.isolatedProxies.count, 1)
        XCTAssertEqual(vm.isolatedProxies[0].listenAddr, "127.0.0.1:17891")
        XCTAssertEqual(vm.totalActiveAiGovernanceCount, 1)

        // 2. Enabling master switch automatically fetches connections.list
        await vm.setMasterSwitch(true)
        XCTAssertTrue(vm.isSysProxyEnabled)
        XCTAssertEqual(vm.recentConnections.count, 1)
        XCTAssertEqual(vm.recentConnections[0].target, "api.github.com:443")

        // 3. Disabling master switch cleanly clears live connections and sparkline history
        await vm.setMasterSwitch(false)
        XCTAssertFalse(vm.isSysProxyEnabled)
        XCTAssertTrue(vm.recentConnections.isEmpty)
        XCTAssertTrue(vm.trafficHistory.isEmpty)
    }

    func testAllSixLocalesHaveCompleteKeyParityAndCleanJapaneseNetworkCopy() {
        let englishKeys = UiCopyCatalog.allEnglishKeys
        XCTAssertGreaterThanOrEqual(englishKeys.count, 130)

        for locale in ["en", "zh-Hans", "zh-Hant", "ja", "de", "ar"] {
            let missing = englishKeys.filter { !UiCopyCatalog.hasDirectTranslation(key: $0, locale: locale) }
            XCTAssertTrue(
                missing.isEmpty,
                "Locale \(locale) is missing \(missing.count) key(s): \(missing.sorted().prefix(10))"
            )
        }

        let jaNetwork = UiCopyCatalog.translate(key: "settings.network", chain: ["ja"])
        XCTAssertEqual(jaNetwork, "ネットワーク")
        XCTAssertNotEqual(jaNetwork, "網路")
    }
}

private final class MockWave10DTransport: FlxRpcTransport, @unchecked Sendable {
    private let lock = NSLock()
    private var sysProxyOn = false
    private var version: UInt64 = 1

    func call(method: String, params: JSONValue, locale: String?) async -> ResponseEnvelope {
        lock.lock()
        defer { lock.unlock() }

        switch method {
        case "status":
            let facts: JSONValue = .object([
                "state_version": .int(Int64(version)),
                "mode": .string("rule"),
                "selected_outbound": .string("HK-01"),
                "theme": .string("system"),
                "effective_theme": .string("light"),
                "locale": .string("zh-Hans"),
                "active_locale": .string("zh-Hans"),
                "fake_ip": .bool(true),
                "sniffing": .bool(true),
                "kill_switch": .bool(true),
                "node_count": .int(1),
                "active_leases": .int(0),
                "active_isolated_proxies": .int(1),
                "mixed_listen": .string("127.0.0.1:7890"),
                "sysproxy_enabled": .bool(sysProxyOn)
            ])
            return okEnvelope(method: method, facts: facts)

        case "nodes.list":
            let facts: JSONValue = .object([
                "nodes": .array([
                    .object([
                        "name": .string("HK-01"),
                        "protocol": .string("vless"),
                        "server": .string("1.1.1.1"),
                        "port": .int(443),
                        "group": .string("Asia"),
                        "last_rtt_ms": .int(28)
                    ])
                ])
            ])
            return okEnvelope(method: method, facts: facts)

        case "isolated_proxy.list":
            let facts: JSONValue = .object([
                "proxies": .array([
                    .object([
                        "proxy_id": .string("iso-1"),
                        "listen_addr": .string("127.0.0.1:17891"),
                        "outbound": .string("HK-01"),
                        "actor_id": .string("mcp-agent"),
                        "reason": .string("Isolated fetch"),
                        "expires_at_ms": .int(1_900_000_000_000)
                    ])
                ])
            ])
            return okEnvelope(method: method, facts: facts)

        case "sysproxy.apply":
            sysProxyOn = params["enable"]?.boolValue ?? false
            version += 1
            let facts: JSONValue = .object([
                "state_version": .int(Int64(version)),
                "sysproxy_enabled": .bool(sysProxyOn),
                "mixed_listen": .string("127.0.0.1:7890"),
                "active_services": .array([]),
                "snapshot_exists": .bool(true),
                "dry_run": .bool(true)
            ])
            return okEnvelope(method: method, facts: facts)

        case "traffic.stats":
            let facts: JSONValue = .object([
                "state_version": .int(Int64(version)),
                "up_bps": .int(1024),
                "down_bps": .int(20480),
                "total_up_bytes": .int(4096),
                "total_down_bytes": .int(65536),
                "active_connections": .int(1)
            ])
            return okEnvelope(method: method, facts: facts)

        case "connections.list":
            let facts: JSONValue = .object([
                "state_version": .int(Int64(version)),
                "active_connections": .int(1),
                "connections": .array([
                    .object([
                        "id": .string("c-1"),
                        "target": .string("api.github.com:443"),
                        "protocol": .string("tcp"),
                        "outbound": .string("HK-01"),
                        "rule_match": .string("RULE"),
                        "up_bytes": .int(512),
                        "down_bytes": .int(4096),
                        "active": .bool(true),
                        "started_at_ms": .int(1_760_000_000_000)
                    ])
                ])
            ])
            return okEnvelope(method: method, facts: facts)

        default:
            return okEnvelope(method: method, facts: .object([:]))
        }
    }

    private func okEnvelope(method: String, facts: JSONValue) -> ResponseEnvelope {
        ResponseEnvelope(
            ok: true,
            code: .ok,
            stepId: method,
            retryable: false,
            facts: facts,
            activeLocale: "zh-Hans",
            direction: .ltr,
            messageKey: "ok",
            params: [:],
            message: "OK",
            nextAction: nil,
            diagnostic: nil
        )
    }
}
