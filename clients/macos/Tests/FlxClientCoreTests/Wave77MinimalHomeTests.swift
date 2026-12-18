// SPDX-License-Identifier: Apache-2.0

import Foundation
import XCTest
@testable import FlxClientCore

private struct Wave77NoopTransport: FlxRpcTransport {
    func call(method: String, params: JSONValue, locale: String?) async -> ResponseEnvelope {
        ResponseEnvelope(
            ok: true, code: .ok, stepId: method, retryable: false, facts: .object([:]),
            activeLocale: locale ?? "zh-Hans", direction: .ltr, messageKey: "ok",
            params: [:], message: "ok", nextAction: nil, diagnostic: nil
        )
    }
}

final class Wave77MinimalHomeTests: XCTestCase {
    private func makeDefaults() -> UserDefaults {
        let suite = "dev.flx.tests.wave77.\(UUID().uuidString)"
        let d = UserDefaults(suiteName: suite) ?? .standard
        d.removePersistentDomain(forName: suite)
        return d
    }

    @MainActor
    private func makeLocale(_ code: String) -> GlobalLocaleStore {
        let d = makeDefaults()
        let ls = GlobalLocaleStore(defaults: d, preferredLanguages: [code], initialPreference: code)
        ls.setPreference(code)
        return ls
    }

    private func macosRoot() -> URL {
        URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
    }

    // 1. NodeDisplayFormatter cleans real screenshot dirty strings (broken brackets, domains, protocols, white-flag emoji, ISO codes)
    @MainActor
    func testNodeDisplayFormatterCleansRealDirtyStringsAndSubscriptions() {
        let zh = makeLocale("zh-Hans")
        let en = makeLocale("en")

        // Real dirty strings captured in live QA screenshots (escaped Unicode scalars: zero literal emoji in Swift source)
        let whiteFlag = "\u{1F3F3}\u{FE0F}"
        let blackFlag = "\u{1F3F4}"
        let globeEmoji = "\u{1F310}"
        let boltEmoji = "\u{26A1}"

        XCTAssertEqual(
            NodeDisplayFormatter.humanizedNodeLabel(rawName: "\(whiteFlag)[www.v2nodes.com] ss- #6", localeStore: zh),
            "优选线路 6"
        )
        XCTAssertEqual(
            NodeDisplayFormatter.humanizedNodeLabel(rawName: "\(whiteFlag)[www.v2nodes.com] ss- #6", group: "resourcemap.lol", localeStore: zh),
            "优选线路 6"
        )
        XCTAssertEqual(
            NodeDisplayFormatter.humanizedNodeLabel(rawName: "\(whiteFlag)[www.v2nodes.com] ss- #6", localeStore: en),
            "Preferred Route 6"
        )
        XCTAssertEqual(
            NodeDisplayFormatter.humanizedNodeLabel(rawName: "www.v2nodes.com] ss-NL-1614", localeStore: zh),
            "荷兰 1614"
        )
        XCTAssertEqual(
            NodeDisplayFormatter.humanizedNodeLabel(rawName: "www.v2nodes.com] ss-NL-1614", localeStore: en),
            "Netherlands 1614"
        )
        XCTAssertEqual(
            NodeDisplayFormatter.humanizedNodeLabel(rawName: "[www.v2nodes.com] ss-NL-1564", localeStore: zh),
            "荷兰 1564"
        )
        XCTAssertEqual(
            NodeDisplayFormatter.humanizedNodeLabel(rawName: "[foo.bar] vless-JP-08", localeStore: zh),
            "日本 8"
        )
        XCTAssertEqual(
            NodeDisplayFormatter.humanizedNodeLabel(rawName: "\(globeEmoji)\(boltEmoji) hy2-SG-02", localeStore: zh),
            "新加坡 2"
        )
        XCTAssertEqual(
            NodeDisplayFormatter.humanizedNodeLabel(rawName: "\(blackFlag) trojan-US-12", localeStore: zh),
            "美国 12"
        )
        XCTAssertEqual(
            NodeDisplayFormatter.humanizedNodeLabel(rawName: "vmess-HK-05", localeStore: zh),
            "香港 5"
        )
        XCTAssertEqual(
            NodeDisplayFormatter.humanizedNodeLabel(rawName: "tuic-DE-03", localeStore: zh),
            "德国 3"
        )
        XCTAssertEqual(
            NodeDisplayFormatter.humanizedNodeLabel(rawName: "anytls-TW-04", localeStore: zh),
            "台湾 4"
        )
        XCTAssertEqual(
            NodeDisplayFormatter.humanizedNodeLabel(rawName: "wg-KR-09", localeStore: zh),
            "韩国 9"
        )
        XCTAssertEqual(
            NodeDisplayFormatter.humanizedNodeLabel(rawName: "ssr-UK-07", localeStore: zh),
            "英国 7"
        )
        XCTAssertEqual(
            NodeDisplayFormatter.humanizedNodeLabel(rawName: "hysteria2-GB-11", localeStore: en),
            "United Kingdom 11"
        )

        // Ensure zero decorative emoji remain in any formatted output
        for raw in ["\(whiteFlag)[www.v2nodes.com] ss- #6", "\(globeEmoji)\(boltEmoji) hy2-SG-02", "\(blackFlag) trojan-US-12"] {
            let out = NodeDisplayFormatter.humanizedNodeLabel(rawName: raw, localeStore: zh)
            for scalar in out.unicodeScalars {
                let cp = scalar.value
                XCTAssertFalse((0x1F300...0x1FAFF).contains(cp) || (0x2600...0x27BF).contains(cp) || cp == 0xFE0F)
            }
        }

        // Subscription title humanization
        XCTAssertEqual(NodeDisplayFormatter.humanizedSubscriptionTitle("resourcemap.lol", localeStore: zh), "Resourcemap")
        XCTAssertEqual(NodeDisplayFormatter.humanizedSubscriptionTitle("www.v2nodes.com", localeStore: zh), "V2nodes")
        XCTAssertEqual(NodeDisplayFormatter.humanizedSubscriptionTitle("https://a*******9.com", localeStore: zh), "订阅节点")
        XCTAssertEqual(NodeDisplayFormatter.humanizedSubscriptionTitle("亚洲专线", localeStore: zh), "亚洲专线")
    }

    // 2. Zero fake 0 ms: latency <= 0 is strictly .untested, never .measured(0)
    @MainActor
    func testZeroLatencyIsStrictlyUntestedNeverMeasuredZero() {
        let vm = AppViewModel(
            transport: Wave77NoopTransport(),
            localeStore: makeLocale("zh-Hans"),
            nodeOverrideDefaults: makeDefaults()
        )
        let zeroRttNode = OutboundNode(name: "NL-1614", protocolName: "ss", server: "nl.edge.internal", port: 443, lastRttMs: 0)
        let untestedNode = OutboundNode(name: "JP-01", protocolName: "vless", server: "jp.edge.internal", port: 443, lastRttMs: nil)
        let realNode = OutboundNode(name: "SG-02", protocolName: "hy2", server: "sg.edge.internal", port: 443, lastRttMs: 42)
        vm.nodes = [zeroRttNode, untestedNode, realNode]
        vm.latencyByNode["NL-1614"] = 0

        XCTAssertEqual(vm.latencyDisplay(for: zeroRttNode), .untested, "0 ms must never be reported as .measured(0)")
        XCTAssertEqual(vm.latencyDisplay(for: untestedNode), .untested)
        XCTAssertEqual(vm.latencyDisplay(for: realNode), .measured(42))
        XCTAssertEqual(vm.autoSelectFastestNode?.name, "SG-02", "Auto select must pick real positive latency node over 0 ms node")
    }

    // 3. Default Nodes sorting: healthy low-latency ascending -> untested middle -> timed-out sunk to bottom
    @MainActor
    func testDefaultNodeSortingHealthyLowLatencyFirstUntestedMiddleTimeoutBottom() {
        let vm = AppViewModel(
            transport: Wave77NoopTransport(),
            localeStore: makeLocale("zh-Hans"),
            nodeOverrideDefaults: makeDefaults()
        )
        vm.nodes = [
            OutboundNode(name: "Timeout-A", protocolName: "ss", server: "t1.internal", port: 443, group: "resourcemap.lol"),
            OutboundNode(name: "Timeout-B", protocolName: "ss", server: "t2.internal", port: 443, group: "resourcemap.lol"),
            OutboundNode(name: "Untested-1", protocolName: "ss", server: "u1.internal", port: 443, group: "resourcemap.lol"),
            OutboundNode(name: "Slow-180", protocolName: "ss", server: "s1.internal", port: 443, group: "resourcemap.lol", lastRttMs: 180),
            OutboundNode(name: "ZeroRtt-Untested", protocolName: "ss", server: "z1.internal", port: 443, group: "resourcemap.lol", lastRttMs: 0),
            OutboundNode(name: "Fast-28", protocolName: "vless", server: "f1.internal", port: 443, group: "resourcemap.lol", lastRttMs: 28),
            OutboundNode(name: "Mid-64", protocolName: "hy2", server: "m1.internal", port: 443, group: "resourcemap.lol", lastRttMs: 64),
            OutboundNode(name: "direct", protocolName: "direct", server: "", port: 0)
        ]
        vm.latencyFailedNodes = ["Timeout-A", "Timeout-B"]

        let groups = vm.groupedUserNodes(defaultGroupTitle: "手动导入")
        XCTAssertEqual(groups.count, 1)
        XCTAssertEqual(
            groups[0].nodes.map(\.name),
            ["Fast-28", "Mid-64", "Slow-180", "Untested-1", "ZeroRtt-Untested", "Timeout-A", "Timeout-B"]
        )

        // Preserving original order option remains available for explicit user toggle
        let original = vm.groupedUserNodes(defaultGroupTitle: "手动导入", preserveOriginalOrder: true)
        XCTAssertEqual(original[0].nodes.first?.name, "Timeout-A")
    }

    // 4. Home 3-card minimalist structure & Nodes 10-point overhaul source invariants
    func testMinimalistThreeCardHomeAndNodesOverhaulInvariants() throws {
        let root = macosRoot()

        // Home: strictly 3 cards, zero Quick Nodes, zero duplicate Live Connections, zero standalone Roam, zero .monospaced digits
        let homeSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/HomeOverviewView.swift"), encoding: .utf8)
        XCTAssertFalse(homeSrc.contains("quickNodesCard"))
        XCTAssertFalse(homeSrc.contains("liveAndMeshSummaryCard"))
        XCTAssertFalse(homeSrc.contains("triggerManualRoam"))
        XCTAssertFalse(homeSrc.contains(".monospaced"), "Home must use sans-serif + monospacedDigit, never slashed .monospaced")
        XCTAssertTrue(homeSrc.contains("routingRulesCard"))
        XCTAssertTrue(homeSrc.contains("meshSummaryCard"))

        let heroSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/HomeHeroControlCard.swift"), encoding: .utf8)
        XCTAssertFalse(heroSrc.contains(".monospaced"), "HomeHeroControlCard must use sans-serif + monospacedDigit")
        XCTAssertTrue(heroSrc.contains("home.disconnected_ready_hint"), "Disconnected Home must show calm ready hint instead of dead 0 B/s")
        XCTAssertTrue(heroSrc.contains("if isConnected"))

        // Nodes: zero duplicate Home master switch / mode switch / live connections / bottom footer / floating top-right button
        let connectSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/ConnectView.swift"), encoding: .utf8)
        XCTAssertFalse(connectSrc.contains("ConnectGlobalControlCard("))
        XCTAssertFalse(connectSrc.contains("isInspectorBtnHovered"), "Nodes must not float an isolated Node Rules pill at top-right")
        XCTAssertTrue(connectSrc.contains("ConnectNodesActionBar("))
        XCTAssertTrue(connectSrc.contains("ConnectNodeDetailCard("))
        XCTAssertTrue(connectSrc.contains("ConnectSubAndDiagCard("))

        let listSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/NodeListSectionView.swift"), encoding: .utf8)
        XCTAssertFalse(listSrc.contains("footerStatusBar"), "Middle node list must not duplicate disconnected/mode footer bar")
        XCTAssertTrue(listSrc.contains("case healthFirst"))
        XCTAssertFalse(listSrc.contains(".monospaced"))

        let rowsSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/NodeListRows.swift"), encoding: .utf8)
        XCTAssertFalse(rowsSrc.contains(".monospaced"))
        XCTAssertFalse(rowsSrc.contains("protocolShortBadge"))

        let subHeaderSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/SubscriptionGroupHeaderView.swift"), encoding: .utf8)
        XCTAssertTrue(subHeaderSrc.contains("humanizedSubscriptionTitle"))
        XCTAssertTrue(subHeaderSrc.contains("CraftThinProgressBar"))
        XCTAssertFalse(subHeaderSrc.contains(".monospaced"))

        // Latency guard in palette & signal bars
        let paletteSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/FlxThemePalette+SwiftUI.swift"), encoding: .utf8)
        XCTAssertTrue(paletteSrc.contains("guard ms > 0 else { return palette.textTertiary }"))
        XCTAssertTrue(paletteSrc.contains("return ms > 0 ? \"\\(ms) ms\" : \"—\""))
        XCTAssertTrue(paletteSrc.contains("timeoutText:"))

        let craftSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/CraftComponents.swift"), encoding: .utf8)
        XCTAssertTrue(craftSrc.contains("ms == 0 ? 0"))
        XCTAssertTrue(craftSrc.contains("func flxNumericText("))
    }

    // 5. Wave 77 6-locale copy parity & owner-mandated Chinese/English copy labels
    func testWave77SixLocaleCopyParityAndMandatedLabels() {
        XCTAssertEqual(UiCopyCatalog.translate(key: "home.mode_card_title", chain: ["zh-Hans"]), "分流规则")
        XCTAssertEqual(UiCopyCatalog.translate(key: "home.mode_card_title", chain: ["en"]), "Routing Rules")
        XCTAssertEqual(UiCopyCatalog.translate(key: "home.mode.rule", chain: ["zh-Hans"]), "规则")
        XCTAssertEqual(UiCopyCatalog.translate(key: "home.mode.global", chain: ["zh-Hans"]), "全局")
        XCTAssertEqual(UiCopyCatalog.translate(key: "home.mode.direct", chain: ["zh-Hans"]), "直连")
        XCTAssertEqual(UiCopyCatalog.translate(key: "home.mode.rule", chain: ["en"]), "Rules")
        XCTAssertEqual(UiCopyCatalog.translate(key: "home.mode.global", chain: ["en"]), "Global")
        XCTAssertEqual(UiCopyCatalog.translate(key: "home.mode.direct", chain: ["en"]), "Direct")

        let locales = ["en", "zh-Hans", "zh-Hant", "ja", "de", "ar"]
        let w77Keys = UiCopyCatalogWave77.allEnglishKeys
        XCTAssertGreaterThanOrEqual(w77Keys.count, 18)
        for loc in locales {
            for k in w77Keys {
                XCTAssertTrue(UiCopyCatalog.hasDirectTranslation(key: k, locale: loc), "Missing \(loc)[\(k)]")
                let val = UiCopyCatalog.translate(key: k, chain: [loc]).trimmingCharacters(in: .whitespacesAndNewlines)
                XCTAssertFalse(val.isEmpty, "Empty \(loc)[\(k)]")
            }
        }
    }
}
