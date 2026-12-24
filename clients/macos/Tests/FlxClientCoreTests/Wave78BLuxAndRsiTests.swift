// SPDX-License-Identifier: Apache-2.0

import AppKit
import Foundation
import XCTest
@testable import FlxClientCore

private final class Wave78BExternalLocaleAndLatencyTransport: FlxRpcTransport, @unchecked Sendable {
    private let lock = NSLock()
    var stateVersion: UInt64 = 1
    var daemonLocale: String = "zh-CN"
    var daemonActiveLocale: String = "zh-Hans"
    var selectedOutbound: String = "auto:fastest"
    var nodes: [[String: JSONValue]] = []
    var latencyResponses: [[NodeLatencyResult]] = []
    var failLatencyRpc: Bool = false
    var recordedLatencyBatches: [[String]] = []

    func call(method: String, params: JSONValue, locale: String?) async -> ResponseEnvelope {
        let snapshot: (UInt64, String, String, String, [[String: JSONValue]]) = lock.withLock {
            (stateVersion, daemonLocale, daemonActiveLocale, selectedOutbound, nodes)
        }
        switch method {
        case "status":
            let facts: JSONValue = .object([
                "state_version": .int(Int64(snapshot.0)),
                "mode": .string("rule"),
                "selected_outbound": .string(snapshot.3),
                "theme": .string("light"),
                "effective_theme": .string("light"),
                "locale": .string(snapshot.1),
                "active_locale": .string(snapshot.2),
                "fake_ip": .bool(true),
                "sniffing": .bool(true),
                "kill_switch": .bool(false),
                "node_count": .int(Int64(snapshot.4.count)),
                "active_leases": .int(0),
                "active_isolated_proxies": .int(0),
                "sysproxy_enabled": .bool(true)
            ])
            return ResponseEnvelope(
                ok: true, code: .ok, stepId: method, retryable: false, facts: facts,
                activeLocale: snapshot.2, direction: .ltr, messageKey: "status.running",
                params: [:], message: "OK", nextAction: nil, diagnostic: nil
            )
        case "nodes.list":
            return ResponseEnvelope(
                ok: true, code: .ok, stepId: method, retryable: false,
                facts: .object(["nodes": .array(snapshot.4.map { .object($0) })]),
                activeLocale: snapshot.2, direction: .ltr, messageKey: "ok",
                params: [:], message: "OK", nextAction: nil, diagnostic: nil
            )
        case "nodes.test_latency":
            let batchNames: [String]
            if case .array(let arr) = params["names"] {
                batchNames = arr.compactMap(\.stringValue)
            } else {
                batchNames = []
            }
            let (shouldFail, results): (Bool, [NodeLatencyResult]) = lock.withLock {
                recordedLatencyBatches.append(batchNames)
                let next = latencyResponses.isEmpty ? [] : latencyResponses.removeFirst()
                return (failLatencyRpc, next)
            }
            if shouldFail {
                return ResponseEnvelope(
                    ok: false, code: .internalError, stepId: method, retryable: true,
                    facts: .object([:]), activeLocale: snapshot.2, direction: .ltr,
                    messageKey: "err.timeout", params: [:], message: "probe timeout",
                    nextAction: nil, diagnostic: nil
                )
            }
            let encodedResults: [JSONValue] = results.map { item in
                var obj: [String: JSONValue] = [
                    "name": .string(item.name),
                    "host": .string(item.host),
                    "port": .int(Int64(item.port)),
                    "reachable": .bool(item.reachable)
                ]
                if let rtt = item.rttMs { obj["rtt_ms"] = .int(Int64(rtt)) }
                if let err = item.error { obj["error"] = .string(err) }
                return .object(obj)
            }
            let reachable = results.filter(\.reachable).count
            return ResponseEnvelope(
                ok: true, code: .ok, stepId: method, retryable: false,
                facts: .object([
                    "state_version": .int(Int64(snapshot.0)),
                    "results": .array(encodedResults),
                    "tested_count": .int(Int64(results.count)),
                    "reachable_count": .int(Int64(reachable))
                ]),
                activeLocale: snapshot.2, direction: .ltr, messageKey: "ok",
                params: [:], message: "OK", nextAction: nil, diagnostic: nil
            )
        default:
            return ResponseEnvelope(
                ok: true, code: .ok, stepId: method, retryable: false, facts: .object([:]),
                activeLocale: snapshot.2, direction: .ltr, messageKey: "ok",
                params: [:], message: "OK", nextAction: nil, diagnostic: nil
            )
        }
    }
}

final class Wave78BLuxAndRsiTests: XCTestCase {
    private func makeDefaults() -> UserDefaults {
        let suite = "dev.flx.tests.wave78b.\(UUID().uuidString)"
        let d = UserDefaults(suiteName: suite) ?? .standard
        d.removePersistentDomain(forName: suite)
        return d
    }

    private func macosRoot() -> URL {
        URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
    }

    // 1. Lux P0-1, P0-2, P1-1..P1-5, P2 static + NSFont width invariants
    @MainActor
    func testLuxP0P1P2VisualCopyAndZeroSidebarTruncationInvariants() throws {
        let root = macosRoot()

        // P0-1: RuleTesterCardView single unified fused bar (zero nested input box stroke inside outer card)
        let testerSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/RuleTesterCardView.swift"), encoding: .utf8)
        XCTAssertTrue(testerSrc.contains("let unifiedBar ="))
        XCTAssertFalse(testerSrc.contains(".craftBoxSurface(fill: palette.inputFill"), "Rule tester must not nest bordered input inside outer card")

        // P0-2: Arabic AI & Models concise translation + RTL 212pt sidebar + 0 truncation across all 12 concrete locales
        XCTAssertEqual(UiCopyCatalog.translate(key: "iceberg.nav.brain", chain: ["ar"]), "الذكاء والنماذج")
        XCTAssertEqual(UiCopyCatalog.translate(key: "settings.ai_models", chain: ["ar"]), "الذكاء والنماذج")

        let settingsSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/SettingsView.swift"), encoding: .utf8)
        XCTAssertTrue(settingsSrc.contains("rtlSidebarWidth: CGFloat = 212"))
        XCTAssertTrue(settingsSrc.contains(".flxFillBg(p.rail)"), "Settings sidebar must use pure-neutral p.rail (#131313 dark / #F8F8F8 light)")
        XCTAssertTrue(settingsSrc.contains("SilentPopUpButton: NSPopUpButton"), "Language dropdown must expose native AXPopUpButton/AXValue")
        XCTAssertTrue(settingsSrc.contains("override func accessibilityValue()"))

        let font = NSFont.systemFont(ofSize: 12.5, weight: .semibold)
        let attrs: [NSAttributedString.Key: Any] = [.font: font]
        let all12 = ["en", "zh-Hans", "zh-Hant", "ja", "ko", "fr", "de", "es", "pt", "ru", "ar", "hi"]
        for loc in all12 {
            let maxTextWidth: CGFloat = (loc == "ar") ? (212.0 - 59.0) : (184.0 - 44.0)
            for section in SettingsSection.v1Sections {
                let label = UiCopyCatalog.hasDirectTranslation(key: section.titleKey, locale: "en")
                    ? UiCopyCatalog.translate(key: section.titleKey, chain: [loc])
                    : section.fallbackLabel
                let width = (label as NSString).size(withAttributes: attrs).width
                XCTAssertLessThanOrEqual(
                    width,
                    maxTextWidth,
                    "Settings sidebar item '\(label)' (\(loc)[\(section.titleKey)]) width \(width)pt exceeds \(maxTextWidth)pt"
                )
            }
        }

        // P1-1 & P1-2: Chinese fullwidth punctuation + Arabic RTL inline ⌘K BiDi LTR isolation
        for zh in ["zh-Hans", "zh-Hant"] {
            let hint = UiCopyCatalog.translate(key: "iceberg.nav.cmdk_hint", chain: [zh], params: ["shortcut": "⌘K"])
            XCTAssertFalse(hint.contains("?"), "Forbidden half-width '?' in \(zh): \(hint)")
            XCTAssertFalse(hint.contains(","), "Forbidden half-width ',' in \(zh): \(hint)")
            XCTAssertTrue(hint.contains("？") && hint.contains("，"), "Expected full-width Chinese punctuation in \(zh): \(hint)")
        }
        let icebergSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/IcebergSettingsViews.swift"), encoding: .utf8)
        XCTAssertTrue(icebergSrc.contains("\\u{2066}⌘K\\u{2069}"), "Inline ⌘K must use Unicode LTR Isolate U+2066..U+2069")

        // P1-3 & P2: LiveConnectionsSheetView content-adaptive height + GitHub/Gemini + no duplicate refresh icon
        let liveSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/LiveConnectionsSheetView.swift"), encoding: .utf8)
        XCTAssertTrue(liveSrc.contains("ViewThatFits(in: .vertical)"))
        XCTAssertTrue(liveSrc.contains("case \"github\": payloadLabel = \"GitHub\""))
        XCTAssertTrue(liveSrc.contains("case \"gemini\": payloadLabel = \"Gemini\""))
        XCTAssertFalse(liveSrc.contains("isRefreshHovered"), "Duplicate adjacent refresh icon button must be removed")

        // P1-4: Nodes right stage de-duplication, VLESS collapsed under Advanced, green dot reduction, fullwidth colon
        let tabsSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/ConnectInspectorTabsView.swift"), encoding: .utf8)
        XCTAssertFalse(tabsSrc.contains("subscriptionsOverviewCard"), "Right stage must not duplicate middle column Subscriptions Overview")
        let barSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/ConnectGlobalControlCard.swift"), encoding: .utf8)
        XCTAssertFalse(barSrc.contains("refreshAllSubscriptions"), "Right stage bar must not duplicate Refresh Subs")
        XCTAssertFalse(barSrc.contains("isAddSheetPresented"), "Right stage bar must not duplicate Import button")
        let drawerSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/ConnectNodeInspectorDrawer.swift"), encoding: .utf8)
        let advIdx = try XCTUnwrap(drawerSrc.range(of: "if showAdvancedDetails {")?.lowerBound)
        let protoIdx = try XCTUnwrap(drawerSrc.range(of: "inspector.protocol")?.lowerBound)
        XCTAssertGreaterThan(protoIdx, advIdx, "Protocol row must live inside collapsed Advanced disclosure")
        let rowsSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/NodeListRows.swift"), encoding: .utf8)
        let autoRange = try XCTUnwrap(rowsSrc.range(of: "struct AutoSelectNodeRow"))
        let masterRange = try XCTUnwrap(rowsSrc.range(of: "struct MasterNodeRow"))
        let autoSlice = String(rowsSrc[autoRange.lowerBound..<masterRange.lowerBound])
        XCTAssertFalse(autoSlice.contains("CraftStatusDot"), "Auto Select row must not show redundant green dot")
        let subHdrSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/SubscriptionGroupHeaderView.swift"), encoding: .utf8)
        XCTAssertFalse(subHdrSrc.contains("CraftStatusDot"), "Subscription group header must not show redundant green dot")
        let zhSubCurrent = UiCopyCatalog.translate(key: "nodes.auto_select_sub_current", chain: ["zh-Hans"], params: ["node": "日本 东京 01"])
        XCTAssertEqual(zhSubCurrent, "当前：日本 东京 01")

        // P1-5 & P2: Evidence-only sample rules + settings-general-zh screenshot + ai-empty primary CTA
        let evidence78Src = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/EvidenceWave78.swift"), encoding: .utf8)
        XCTAssertTrue(evidence78Src.contains("settings-general-zh.png"))
        let brainSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/BrainSettingsView.swift"), encoding: .utf8)
        XCTAssertTrue(brainSrc.contains("CraftPrimaryButton("), "Empty AI state must promote + Add Model to Strategy B solid primary button")
    }

    // 2. RSI P0-1: External `flxctl locale en / ja` hot-sync via status polling + SovereignPrefsStore
    @MainActor
    func testExternalDaemonLocaleHotSyncRefreshesWindowsWithoutRestart() async throws {
        let transport = Wave78BExternalLocaleAndLatencyTransport()
        let tmpDir = FileManager.default.temporaryDirectory.appendingPathComponent("flx-w78b-sync-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tmpDir, withIntermediateDirectories: true)
        addTeardownBlock { try? FileManager.default.removeItem(at: tmpDir) }
        let prefsStore = SovereignPrefsStore(fileURL: tmpDir.appendingPathComponent("apps/flx/config.json"))
        let ls = GlobalLocaleStore(defaults: makeDefaults(), preferredLanguages: ["zh-Hans-CN"], initialPreference: "zh-CN")
        let vm = AppViewModel(
            transport: transport,
            localeStore: ls,
            nodeOverrideDefaults: makeDefaults(),
            sovereignPrefsStore: prefsStore
        )

        // Baseline poll at zh-CN
        await vm.refreshIfChanged(force: true)
        XCTAssertEqual(ls.canonicalLanguageCode, "zh-CN")
        XCTAssertEqual(ls.ui("nav.home"), "首页")

        // External `flxctl locale en` updates daemon status (even before restart)
        transport.stateVersion = 2
        transport.daemonLocale = "en"
        transport.daemonActiveLocale = "en"
        await vm.refreshIfChanged()
        XCTAssertEqual(ls.canonicalLanguageCode, "en")
        XCTAssertEqual(ls.ui("nav.home"), "Home")
        XCTAssertEqual(prefsStore.reloadNow().language, "en")

        // External `flxctl locale ja` hot-switches immediately to Japanese
        transport.stateVersion = 3
        transport.daemonLocale = "ja"
        transport.daemonActiveLocale = "ja"
        await vm.refreshIfChanged()
        XCTAssertEqual(ls.canonicalLanguageCode, "ja")
        XCTAssertEqual(ls.ui("nav.home"), "ホーム")

        // External `flxctl locale system` restores system preference
        transport.stateVersion = 4
        transport.daemonLocale = "system"
        transport.daemonActiveLocale = "zh-Hans"
        await vm.refreshIfChanged()
        XCTAssertEqual(ls.canonicalLanguageCode, "system")

        // Active-locale-only transition to Arabic RTL also syncs immediately (even on fast-path)
        transport.daemonActiveLocale = "ar"
        await vm.refreshIfChanged()
        XCTAssertEqual(ls.canonicalLanguageCode, "ar")
        XCTAssertEqual(ls.direction, .rtl)
        XCTAssertEqual(ls.ui("nav.home"), "الرئيسية")
    }

    // 3. RSI P1-3: Home speedtest immediately echoes real >= 1 ms latency (or explicit timeout, never stuck at "—")
    @MainActor
    func testHomeSpeedTestEchoesRealLatencyAndHandlesSubMsTimeoutAndBatching() async throws {
        let transport = Wave78BExternalLocaleAndLatencyTransport()
        transport.selectedOutbound = "JP-01"
        transport.nodes = [
            ["name": .string("JP-01"), "protocol": .string("vless"), "server": .string("jp.internal"), "port": .int(443)],
            ["name": .string("US-01"), "protocol": .string("ss"), "server": .string("us.internal"), "port": .int(443)],
            ["name": .string("direct"), "protocol": .string("direct"), "server": .string(""), "port": .int(0)]
        ]
        let ls = GlobalLocaleStore(defaults: makeDefaults(), preferredLanguages: ["zh-Hans"], initialPreference: "zh-CN")
        let vm = AppViewModel(transport: transport, localeStore: ls, nodeOverrideDefaults: makeDefaults())
        await vm.refreshIfChanged(force: true)

        let jp01 = try XCTUnwrap(vm.effectiveDefaultExitNode)
        XCTAssertEqual(jp01.name, "JP-01")
        XCTAssertEqual(vm.latencyDisplay(for: jp01), .untested)

        // Sub-ms reachable probe (rttMs == 0) must clamp to 1 ms, never stay untested "—"
        transport.latencyResponses = [[
            NodeLatencyResult(name: "JP-01", host: "jp.internal", port: 443, reachable: true, rttMs: 0),
            NodeLatencyResult(name: "US-01", host: "us.internal", port: 443, reachable: true, rttMs: 42)
        ]]
        await vm.testLatency()
        XCTAssertEqual(vm.latencyDisplay(for: jp01), .measured(1))
        XCTAssertEqual(vm.latencyByNode["US-01"], 42)

        // Normal positive latency immediately refreshes Home active node display
        transport.latencyResponses = [[
            NodeLatencyResult(name: "JP-01", host: "jp.internal", port: 443, reachable: true, rttMs: 37),
            NodeLatencyResult(name: "US-01", host: "us.internal", port: 443, reachable: false, rttMs: nil)
        ]]
        await vm.testLatency()
        XCTAssertEqual(vm.latencyDisplay(for: jp01), .measured(37))

        // All unreachable -> active node becomes .timeout (explicit "超时") + toast surfaced, never silent "—"
        transport.latencyResponses = [[
            NodeLatencyResult(name: "JP-01", host: "jp.internal", port: 443, reachable: false, rttMs: nil),
            NodeLatencyResult(name: "US-01", host: "us.internal", port: 443, reachable: false, rttMs: nil)
        ]]
        await vm.testLatency()
        XCTAssertEqual(vm.latencyDisplay(for: jp01), .timeout)
        XCTAssertNotNil(vm.activeToast, "All-unreachable speedtest must surface explicit feedback toast")

        // Large node list (> 32) prioritizes active node in batch 0 and chunks into <= 32-node batches
        var bigNodes: [[String: JSONValue]] = []
        for idx in 1...40 {
            bigNodes.append(["name": .string("Node-\(idx)"), "protocol": .string("ss"), "server": .string("n\(idx).internal"), "port": .int(443)])
        }
        transport.nodes = bigNodes
        transport.selectedOutbound = "Node-39"
        transport.stateVersion = 99
        transport.recordedLatencyBatches = []
        transport.latencyResponses = [
            [NodeLatencyResult(name: "Node-39", host: "n39.internal", port: 443, reachable: true, rttMs: 29)],
            []
        ]
        await vm.refreshIfChanged(force: true)
        await vm.testLatency()
        XCTAssertEqual(transport.recordedLatencyBatches.count, 2)
        XCTAssertEqual(transport.recordedLatencyBatches[0].count, 32)
        XCTAssertEqual(transport.recordedLatencyBatches[0].first, "Node-39", "Active Home exit must be probed first in chunk 0")
        XCTAssertEqual(vm.latencyByNode["Node-39"], 29)
    }
}
