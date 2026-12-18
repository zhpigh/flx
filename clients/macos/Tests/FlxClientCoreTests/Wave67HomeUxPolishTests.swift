// SPDX-License-Identifier: Apache-2.0

import Foundation
import XCTest
@testable import FlxClientCore

private struct Wave67NoopTransport: FlxRpcTransport {
    func call(method: String, params: JSONValue, locale: String?) async -> ResponseEnvelope {
        ResponseEnvelope(
            ok: true, code: .ok, stepId: method, retryable: false, facts: .object([:]),
            activeLocale: locale ?? "zh-Hans", direction: .ltr, messageKey: "ok",
            params: [:], message: "ok", nextAction: nil, diagnostic: nil
        )
    }
}

final class Wave67HomeUxPolishTests: XCTestCase {
    private func makeIsolatedDefaults() -> UserDefaults {
        let suite = "dev.flx.tests.wave67.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite) ?? .standard
        defaults.removePersistentDomain(forName: suite)
        return defaults
    }

    @MainActor
    private func makeLocaleStore(_ locale: String) -> GlobalLocaleStore {
        let defaults = makeIsolatedDefaults()
        let store = GlobalLocaleStore(defaults: defaults, preferredLanguages: [locale])
        store.setPreference(locale)
        return store
    }

    // 1. Main window left sidebar strictly excludes duplicate top-level AI and Logs entries
    func testLeftSidebarEliminatesDuplicateAiAndLogsEntries() throws {
        XCTAssertEqual(
            AppPage.sidebarPrimaryPages,
            [.home, .connect, .rules, .devices],
            "Left rail primary pillars must be limited to Home / Nodes / Rules / Mesh"
        )
        XCTAssertFalse(AppPage.sidebarPrimaryPages.contains(.ai), "AI must live only under Settings -> AI & Models")
        XCTAssertFalse(AppPage.sidebarPrimaryPages.contains(.logs), "Operational logs must live under Settings -> Advanced -> Activity Log")

        let macosRoot = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()

        let mainWindowSrc = try String(
            contentsOf: macosRoot.appendingPathComponent("Sources/FlxMacApp/MainControlWindow.swift"),
            encoding: .utf8
        )
        XCTAssertTrue(mainWindowSrc.contains("private let primaryPages: [AppPage] = AppPage.sidebarPrimaryPages"))
        XCTAssertFalse(mainWindowSrc.contains("[.home, .connect, .rules, .devices, .ai, .logs]"))
        XCTAssertFalse(mainWindowSrc.contains("id: \"live_connections\""), "Wave 78 Phase 2 moved Live Connections to ⌘K and Settings -> Advanced")
        XCTAssertTrue(mainWindowSrc.contains("viewModel.openSettings(section: viewModel.activeSettingsSection)"))

        let homeSrc = try String(
            contentsOf: macosRoot.appendingPathComponent("Sources/FlxMacApp/HomeOverviewView.swift"),
            encoding: .utf8
        )
        XCTAssertFalse(homeSrc.contains("selectPage(.ai)"), "Home must route active AI notice to Settings -> AI & Models, not removed .ai page")
        XCTAssertFalse(homeSrc.contains("selectPage(.logs)"), "Home must never jump to removed .logs page")
        XCTAssertTrue(homeSrc.contains("openSettings(section: .aiModels)"))
        XCTAssertTrue(homeSrc.contains("RoutingMode.allCases"))
        XCTAssertFalse(homeSrc.contains("triggerManualRoam()"), "Wave 77 removed standalone Refresh Network button from Home")
        XCTAssertFalse(homeSrc.contains("openLiveConnectionsSheet()"), "Wave 77 removed duplicate Live Connections strip from Home")
        XCTAssertFalse(homeSrc.contains("quickNodesCard"), "Wave 77 removed Quick Nodes grid from Home")
    }

    // 2. humanizedNodeLabel strips raw/masked URLs while preserving clean names, aliases, and indices
    @MainActor
    func testHumanizedNodeLabelStripsMaskedUrlsAndPreservesCleanNames() {
        let zh = makeLocaleStore("zh-Hans")
        let en = makeLocaleStore("en")

        // Masked URL with ugly URL-like group -> friendly numbered route fallback
        let maskedZh = NodeDisplayFormatter.humanizedNodeLabel(
            rawName: "https://a*******9.com #1",
            group: "https://a*******9.com",
            protocolName: "vless",
            fallbackIndex: 1,
            localeStore: zh
        )
        XCTAssertEqual(maskedZh, "优选线路 1")
        XCTAssertFalse(maskedZh.contains("https://"))
        XCTAssertFalse(maskedZh.contains("*"))

        let maskedEn = NodeDisplayFormatter.humanizedNodeLabel(
            rawName: "https://a*******9.com #1",
            group: "a*******9.com",
            protocolName: "vless",
            fallbackIndex: 1,
            localeStore: en
        )
        XCTAssertEqual(maskedEn, "Preferred Route 1")

        // Masked URL with clean subscription alias -> uses alias + index
        let aliased = NodeDisplayFormatter.humanizedNodeLabel(
            rawName: "https://a*******9.com #2",
            group: "亚洲专线",
            protocolName: "hysteria2",
            fallbackIndex: 2,
            localeStore: zh
        )
        XCTAssertEqual(aliased, "亚洲专线 #2")

        // Bare masked domain and http subscription URL
        XCTAssertEqual(
            NodeDisplayFormatter.humanizedNodeLabel(rawName: "a*******9.com #3", localeStore: zh),
            "优选线路 3"
        )
        XCTAssertEqual(
            NodeDisplayFormatter.humanizedNodeLabel(rawName: "http://sub.example.com/api/v1?token=secret #4", localeStore: zh),
            "优选线路 4"
        )

        // Proxy URI without index falls back to protocol + generic route label
        let vlessOnly = NodeDisplayFormatter.humanizedNodeLabel(
            rawName: "vless://550e8400-e29b-41d4-a716-446655440000@edge.example.com:443",
            protocolName: "vless",
            localeStore: en
        )
        XCTAssertEqual(vlessOnly, "VLESS Preferred Route")
        XCTAssertFalse(vlessOnly.contains("vless://"))

        // Hybrid label keeps descriptive human text and strips embedded URL
        XCTAssertEqual(
            NodeDisplayFormatter.humanizedNodeLabel(rawName: "香港 01 (https://a*******9.com)", localeStore: zh),
            "香港 01"
        )
        XCTAssertEqual(
            NodeDisplayFormatter.humanizedNodeLabel(rawName: "https://a*******9.com - 东京 02", localeStore: zh),
            "东京 02"
        )

        // Clean human names are preserved verbatim
        XCTAssertEqual(NodeDisplayFormatter.humanizedNodeLabel(rawName: "香港 01 · 专线", localeStore: zh), "香港 01 · 专线")
        XCTAssertEqual(NodeDisplayFormatter.humanizedNodeLabel(rawName: "HK-Fast", localeStore: zh), "HK-Fast")
        XCTAssertEqual(NodeDisplayFormatter.humanizedNodeLabel(rawName: "direct", localeStore: zh), "直连")
    }

    // 3. Default exit display on AppViewModel never leaks masked URLs and preserves live latency
    @MainActor
    func testDefaultExitDisplayHumanizesAutoSelectAndPreservesLatency() {
        let defaults = makeIsolatedDefaults()
        let zh = makeLocaleStore("zh-Hans")
        let vm = AppViewModel(
            transport: Wave67NoopTransport(),
            themeController: ThemeController(defaults: defaults),
            localeStore: zh,
            nodeOverrideDefaults: defaults
        )
        let uglyNode = OutboundNode(
            name: "https://a*******9.com #1",
            protocolName: "vless",
            server: "edge-1.example.com",
            port: 443,
            group: "https://a*******9.com",
            lastRttMs: 42
        )
        vm.nodes = [uglyNode, OutboundNode(name: "direct", protocolName: "direct", server: "", port: 0)]
        vm.latencyByNode[uglyNode.name] = 42
        vm.status = StatusSnapshot(
            stateVersion: 1, mode: .rule, selectedOutbound: "auto:fastest",
            theme: .light, effectiveTheme: .light, locale: "zh-Hans", activeLocale: "zh-Hans",
            fakeIp: true, sniffing: true, killSwitch: false, nodeCount: 2,
            activeLeases: 0, activeIsolatedProxies: 0, sysproxyEnabled: true, lastRttMs: 42
        )

        let autoLabel = vm.defaultExitDisplayName()
        XCTAssertEqual(autoLabel, "自动选择（优选线路 1）")
        XCTAssertFalse(autoLabel.contains("https://"))
        XCTAssertFalse(autoLabel.contains("***"))
        XCTAssertEqual(vm.latencyDisplay(for: uglyNode), .measured(42))

        // Concrete manual selection of the same ugly node is also humanized
        vm.status = StatusSnapshot(
            stateVersion: 2, mode: .global, selectedOutbound: uglyNode.name,
            theme: .light, effectiveTheme: .light, locale: "zh-Hans", activeLocale: "zh-Hans",
            fakeIp: true, sniffing: true, killSwitch: false, nodeCount: 2,
            activeLeases: 0, activeIsolatedProxies: 0, sysproxyEnabled: true, lastRttMs: 42
        )
        XCTAssertEqual(vm.defaultExitDisplayName(), "优选线路 1")
        XCTAssertEqual(vm.autoSelectRowSubtitle(), "当前: 优选线路 1")
    }

    // 4. Home quick-switch picks Top 4 lowest-latency routable nodes and keeps active concrete exit visible
    @MainActor
    func testHomeQuickSwitchNodesTopFourOrderingAndActiveGuarantee() {
        let defaults = makeIsolatedDefaults()
        let vm = AppViewModel(
            transport: Wave67NoopTransport(),
            themeController: ThemeController(defaults: defaults),
            localeStore: makeLocaleStore("zh-Hans"),
            nodeOverrideDefaults: defaults
        )
        vm.nodes = [
            OutboundNode(name: "Traffic Reset: 29 Days Left", protocolName: "vless", server: "127.0.0.53", port: 443, isInfoNode: true),
            OutboundNode(name: "US-Slow", protocolName: "vless", server: "us.example.com", port: 443, lastRttMs: 210),
            OutboundNode(name: "HK-01", protocolName: "vless", server: "hk.example.com", port: 443, lastRttMs: 28),
            OutboundNode(name: "SG-02", protocolName: "hysteria2", server: "sg.example.com", port: 443, lastRttMs: 52),
            OutboundNode(name: "JP-01", protocolName: "anytls", server: "jp.example.com", port: 443, lastRttMs: 74),
            OutboundNode(name: "TW-01", protocolName: "trojan", server: "tw.example.com", port: 443, lastRttMs: 96),
            OutboundNode(name: "UK-RuleOnly", protocolName: "vless", server: "uk.example.com", port: 443, lastRttMs: 18),
            OutboundNode(name: "direct", protocolName: "direct", server: "", port: 0)
        ]
        vm.nodeOverridePolicies["UK-RuleOnly"] = .ruleOnly
        vm.status = StatusSnapshot(
            stateVersion: 1, mode: .rule, selectedOutbound: "US-Slow",
            theme: .light, effectiveTheme: .light, locale: "zh-Hans", activeLocale: "zh-Hans",
            fakeIp: true, sniffing: true, killSwitch: false, nodeCount: vm.nodes.count,
            activeLeases: 0, activeIsolatedProxies: 0, sysproxyEnabled: true
        )

        let top4 = vm.homeQuickSwitchNodes.map(\.name)
        XCTAssertEqual(top4.count, 4)
        XCTAssertEqual(Array(top4.prefix(3)), ["HK-01", "SG-02", "JP-01"])
        XCTAssertTrue(top4.contains("US-Slow"), "Currently active concrete exit must stay visible in Home quick-switch")
        XCTAssertFalse(top4.contains("Traffic Reset: 29 Days Left"))
        XCTAssertFalse(top4.contains("UK-RuleOnly"))
    }

    // 5. Complete 6-locale parity for Wave 67 copy keys, zero force unwraps, <= 400 lines per Swift file
    func testSixLocaleParityZeroForceUnwrapsAndLineCap() throws {
        let keys = UiCopyCatalogWave67.allEnglishKeys
        XCTAssertGreaterThanOrEqual(keys.count, 18)
        let locales = ["en", "zh-Hans", "zh-Hant", "ja", "de", "ar"]
        for loc in locales {
            let missing = keys.filter { !UiCopyCatalog.hasDirectTranslation(key: $0, locale: loc) }
            XCTAssertTrue(missing.isEmpty, "Wave 67 locale \(loc) missing keys: \(missing.sorted())")
            for k in keys {
                let text = UiCopyCatalog.translate(key: k, chain: [loc]).trimmingCharacters(in: .whitespacesAndNewlines)
                XCTAssertFalse(text.isEmpty, "Empty Wave 67 translation for \(loc)[\(k)]")
            }
        }

        let macosRoot = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
        let forcePattern = try NSRegularExpression(pattern: #"([A-Za-z0-9_)\]]|\?)!(?!=)"#)
        let sourcesDir = macosRoot.appendingPathComponent("Sources")
        let enumerator = FileManager.default.enumerator(at: sourcesDir, includingPropertiesForKeys: nil)
        while let url = enumerator?.nextObject() as? URL {
            guard url.pathExtension == "swift" else { continue }
            let content = try String(contentsOf: url, encoding: .utf8)
            let lines = content.split(separator: "\n", omittingEmptySubsequences: false)
            XCTAssertLessThanOrEqual(lines.count, 400, "\(url.lastPathComponent) exceeds 400-line cap (\(lines.count))")
            for (idx, line) in lines.enumerated() {
                let code = String(line).components(separatedBy: "//").first ?? ""
                let ns = code as NSString
                let hit = forcePattern.firstMatch(in: code, range: NSRange(location: 0, length: ns.length))
                XCTAssertNil(hit, "Forbidden Swift force unwrap in \(url.lastPathComponent):\(idx + 1)")
            }
        }
    }
}
