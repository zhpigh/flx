// SPDX-License-Identifier: Apache-2.0

import Foundation
import XCTest
@testable import FlxClientCore

private actor Wave68MockTransport: FlxRpcTransport {
    private(set) var calls: [(method: String, params: JSONValue)] = []

    func call(method: String, params: JSONValue, locale: String?) async -> ResponseEnvelope {
        calls.append((method, params))
        let facts: JSONValue
        switch method {
        case "feedback.preview":
            facts = .object([
                "preview": .object([
                    "payload": .object(["id": .string("fb-prev-1")]),
                    "json_plaintext": .string("{\"summary\":\"redacted\"}"),
                    "markdown_bundle": .string("# Redacted"),
                    "redaction_report": .object(["total_redactions": .int(2), "verified": .bool(true)])
                ])
            ])
        case "feedback.submit":
            facts = .object([
                "feedback_id": .string("fb-1"),
                "channel": params["channel"] ?? .string("anonymous-relay"),
                "outbound_sent": .bool(true),
                "pending_crash_cleared": .bool(false)
            ])
        default:
            facts = .object([:])
        }
        return ResponseEnvelope(
            ok: true, code: .ok, stepId: method, retryable: false, facts: facts,
            activeLocale: locale ?? "zh-Hans", direction: .ltr, messageKey: "ok",
            params: [:], message: "ok", nextAction: nil, diagnostic: nil
        )
    }
}

final class Wave68UxPainPointsTests: XCTestCase {
    private func makeDefaults() -> UserDefaults {
        let suite = "dev.flx.tests.wave68.\(UUID().uuidString)"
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

    // 1. Standalone macOS Settings window (⌘, / Esc), 8-section single-level sidebar, strictly 3-item General, Sync in ⌘K
    @MainActor
    func testStandaloneSettingsWindowEightSectionsAndGeneralThreeItems() throws {
        XCTAssertEqual(
            SettingsSection.allCases,
            [.general, .proxyRouting, .mesh, .aiModels, .permissions, .activityLog, .feedback, .advanced]
        )
        let vm = AppViewModel(transport: Wave68MockTransport(), nodeOverrideDefaults: makeDefaults())
        var openedCount = 0
        vm.icebergState.onOpenSettingsWindow = { openedCount += 1 }

        vm.openSettings(section: .aiModels)
        XCTAssertEqual(openedCount, 1)
        XCTAssertTrue(vm.icebergState.isSettingsWindowPresented)
        XCTAssertEqual(vm.activeSettingsSection, .aiModels)
        XCTAssertEqual(vm.activePage, .home, "Opening standalone Settings must never switch main window to nested .settings")

        // Sync to Other Apps lives in ⌘K palette, NOT General
        let syncHits = vm.filteredIcebergPaletteEntries(query: "同步")
        XCTAssertTrue(syncHits.contains { $0.id == "action.sync_prefs_other_apps" })

        let root = macosRoot()
        let appSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/FlxMacApp.swift"), encoding: .utf8)
        XCTAssertTrue(appSrc.contains("id: \"settings\""))
        XCTAssertTrue(appSrc.contains("CommandGroup(replacing: .appSettings)"))
        XCTAssertTrue(appSrc.contains(".keyboardShortcut(\",\", modifiers: [.command])"))

        let mainSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/MainControlWindow.swift"), encoding: .utf8)
        XCTAssertFalse(mainSrc.contains("SettingsView("), "MainControlWindow must never embed SettingsView (zero double sidebar)")

        let settingsSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/SettingsView.swift"), encoding: .utf8)
        XCTAssertTrue(settingsSrc.contains("struct SettingsWindowContent: View"))
        XCTAssertTrue(settingsSrc.contains(".keyboardShortcut(.escape, modifiers: [])"))
        XCTAssertTrue(settingsSrc.contains("generalCard: AnyView { sectionCard([themeRow, languageRow, launchAtLoginRow]) }"))
        XCTAssertFalse(settingsSrc.contains("syncOthersRow"), "General must not show prominent Sync to Other Apps button")
        XCTAssertFalse(settingsSrc.contains("advancedSidebarSubItems"), "Advanced must not duplicate sidebar sub-items")
    }

    // 2. 1-step direct feedback: includeEnv default true, preview collapsed by default, auto redaction on send
    @MainActor
    func testOneStepFeedbackDefaultsAndAutomaticRedactionGuard() async throws {
        let transport = Wave68MockTransport()
        let vm = AppViewModel(transport: transport, localeStore: makeLocale("zh-Hans"), nodeOverrideDefaults: makeDefaults())

        let secretHome = ["/", "Us", "ers", "/alice/secret.conf"].joined()
        let rawInput = "Broken with https://sub.example.com/api?token=xyz987 at \(secretHome)"
        let outcome = await vm.submitFeedbackOneStep(kind: .bug, summary: rawInput, includeEnv: true)
        XCTAssertNotNil(outcome)

        let submitCall = await transport.calls.last { $0.method == "feedback.submit" }
        XCTAssertEqual(submitCall?.params["user_consented"], .bool(true))
        let sentSummary = submitCall?.params["summary"]?.stringValue ?? ""
        XCTAssertFalse(sentSummary.contains("sub.example.com"), "URL must be redacted before submit")
        XCTAssertFalse(sentSummary.contains("xyz987"), "Token must be redacted before submit")
        XCTAssertFalse(sentSummary.contains("alice"), "Home path must be redacted before submit")

        // Underlying explicit false consent still fails closed
        let rejected = await vm.submitFeedback(channel: .anonymousRelay, userConsented: false, kind: .bug, summary: "test")
        XCTAssertNil(rejected)

        let fbSrc = try String(contentsOf: macosRoot().appendingPathComponent("Sources/FlxMacApp/FeedbackSheetView.swift"), encoding: .utf8)
        XCTAssertTrue(fbSrc.contains("@State private var includeEnv: Bool = true"))
        XCTAssertTrue(fbSrc.contains("@State private var isPreviewExpanded: Bool = false"))
        XCTAssertFalse(fbSrc.contains("@State private var userConsented"), "1-step feedback must not require separate consent gate")
        XCTAssertTrue(fbSrc.contains("fb.send_now"))
    }

    // 3. Single listen-port truth source (zero 7890 vs 50528 conflict) & Advanced deduplication
    @MainActor
    func testSingleListenPortTruthSourceAndAdvancedDeduplication() {
        let vm = AppViewModel(transport: Wave68MockTransport(), nodeOverrideDefaults: makeDefaults())
        vm.status = StatusSnapshot(
            stateVersion: 1, mode: .rule, selectedOutbound: "auto:fastest",
            theme: .light, effectiveTheme: .light, locale: "zh-Hans", activeLocale: "zh-Hans",
            fakeIp: true, sniffing: true, killSwitch: true, nodeCount: 1,
            activeLeases: 0, activeIsolatedProxies: 0, mixedListen: "127.0.0.1:50528",
            sysproxyEnabled: true, lastRttMs: 30
        )

        XCTAssertEqual(vm.resolvedLiveListenPort, 50528)
        XCTAssertEqual(vm.resolvedListenAddress, "127.0.0.1:50528")
        XCTAssertEqual(vm.icebergEffectiveValue(for: "inbound.mixed_port"), .int(50528))
        XCTAssertFalse(vm.advancedOnlyL3Specs.contains { $0.key == "inbound.mixed_port" })
        XCTAssertFalse(vm.advancedOnlyL3Specs.contains { $0.key == "capture.tun_enabled" })
    }

    // 4. System permissions exclude launchAtLogin & pin unenabled items to top
    @MainActor
    func testSystemPermissionsExcludeLaunchAtLoginAndPinUnenabledFirst() {
        XCTAssertFalse(FlxPermissionKind.systemPermissionKinds.contains(.launchAtLogin))
        let center = FlxPermissionCenter(
            probe: { kind in
                switch kind {
                case .networkTakeover: return .enabled
                case .localNetworkMesh: return .optional
                case .notifications: return .enabled
                case .camera: return .notEnabled
                case .launchAtLogin: return .notEnabled
                }
            },
            defaults: makeDefaults(),
            openURL: { _ in true }
        )
        center.preflight()
        let ordered = center.orderedSystemPermissionKinds()
        XCTAssertEqual(ordered.first, .camera, "Unenabled permission must be pinned to the top")
        XCTAssertFalse(ordered.contains(.launchAtLogin), "Launch at Login belongs in General, not System Permissions")
    }

    // 5. Slimmed AI & Models defaults + MCP/CLI 1-click copy + on-demand gentle AI prompt
    @MainActor
    func testSlimmedAiModelsMcpCliCopyAndOnDemandGentlePrompt() {
        let vm = AppViewModel(transport: Wave68MockTransport(), nodeOverrideDefaults: makeDefaults())
        XCTAssertFalse(vm.brainState.addModelExpanded, "Unconfigured/uninstalled providers must be hidden inside + Add Model by default")
        XCTAssertFalse(vm.brainState.exposeJsonExpanded, "MCP JSON must stay collapsed until user clicks View")
        XCTAssertFalse(vm.brainState.aiRequiredNoticeVisible, "Zero disturbance before user invokes an AI feature")
        XCTAssertTrue(SovereignBrainConfig.mcpServerConfigJson.contains("flxctl"))
        XCTAssertTrue(SovereignBrainConfig.mcpServerConfigJson.contains("mcp"))
        XCTAssertTrue(SovereignBrainConfig.cliQuickCommands.contains("flxctl status"))

        // Clicking an AI feature while unconfigured shows gentle on-demand notice
        XCTAssertFalse(vm.requestOnDemandAiFeature())
        XCTAssertTrue(vm.brainState.aiRequiredNoticeVisible)
        vm.dismissOnDemandAiNotice()
        XCTAssertFalse(vm.brainState.aiRequiredNoticeVisible)

        // Once a model is configured, on-demand gate passes silently
        vm.brainState.config.endpoints = [
            BrainEndpointEntry(id: "local-ollama", displayName: "Ollama", kind: .localTool, provider: "ollama", installed: true, loggedIn: true)
        ]
        XCTAssertTrue(vm.requestOnDemandAiFeature())
        XCTAssertFalse(vm.brainState.aiRequiredNoticeVisible)
    }

    // 6. Upgraded NodeDisplayFormatter cleans 11@shadowsockskeys, 节点 #1, URLs, emails, and preserves region names
    @MainActor
    func testHumanizedNodeLabelCleansGarbageAndPreservesRegions() {
        let zh = makeLocale("zh-Hans")
        let en = makeLocale("en")

        XCTAssertEqual(NodeDisplayFormatter.humanizedNodeLabel(rawName: "11@shadowsockskeys", fallbackIndex: 1, localeStore: zh), "优选线路 1")
        XCTAssertEqual(NodeDisplayFormatter.humanizedNodeLabel(rawName: "11@shadowsockskeys", fallbackIndex: 2, localeStore: zh), "优选线路 2")
        XCTAssertEqual(NodeDisplayFormatter.humanizedNodeLabel(rawName: "11@shadowsockskeys", protocolName: "ss", localeStore: zh), "SS 优选线路")
        XCTAssertEqual(NodeDisplayFormatter.humanizedNodeLabel(rawName: "https://a*******9.com #1", group: "https://a*******9.com", fallbackIndex: 1, localeStore: zh), "优选线路 1")
        XCTAssertEqual(NodeDisplayFormatter.humanizedNodeLabel(rawName: "节点 #1", localeStore: zh), "优选线路 1")
        XCTAssertEqual(NodeDisplayFormatter.humanizedNodeLabel(rawName: "节点 #2", localeStore: zh), "优选线路 2")
        XCTAssertEqual(NodeDisplayFormatter.humanizedNodeLabel(rawName: "Node #1", localeStore: en), "Preferred Route 1")
        XCTAssertEqual(NodeDisplayFormatter.humanizedNodeLabel(rawName: "Node #2", localeStore: en), "Preferred Route 2")
        XCTAssertEqual(NodeDisplayFormatter.humanizedNodeLabel(rawName: "alice@gmail.com", fallbackIndex: 1, localeStore: zh), "优选线路 1")
        XCTAssertEqual(NodeDisplayFormatter.humanizedNodeLabel(rawName: "JP-Tokyo 01 @shadowsockskeys", localeStore: zh), "JP-Tokyo 01")
        XCTAssertEqual(NodeDisplayFormatter.humanizedNodeLabel(rawName: "日本东京 01", localeStore: zh), "日本东京 01")
        XCTAssertEqual(NodeDisplayFormatter.humanizedNodeLabel(rawName: "SG-Direct-02", localeStore: zh), "SG-Direct-02")
    }

    // 7. 6-locale parity, concise appearance labels (系统 / 浅色 / 深色), zero 产品专属, zero force unwraps, <= 400 lines
    func testSixLocaleWave68ParityConciseThemeLabelsAndZeroForceUnwraps() throws {
        let locales = ["en", "zh-Hans", "zh-Hant", "ja", "de", "ar"]
        XCTAssertEqual(UiCopyCatalog.translate(key: "prefs.theme.system", chain: ["zh-Hans"]), "系统")
        XCTAssertEqual(UiCopyCatalog.translate(key: "prefs.theme.system", chain: ["zh-Hant"]), "系統")
        XCTAssertEqual(UiCopyCatalog.translate(key: "prefs.theme.system", chain: ["en"]), "System")
        XCTAssertEqual(UiCopyCatalog.translate(key: "prefs.theme.system", chain: ["ja"]), "システム")

        let keys = UiCopyCatalogWave68.allEnglishKeys
        XCTAssertGreaterThanOrEqual(keys.count, 30)
        for loc in locales {
            for k in keys {
                XCTAssertTrue(UiCopyCatalog.hasDirectTranslation(key: k, locale: loc), "Missing \(loc)[\(k)]")
                let val = UiCopyCatalog.translate(key: k, chain: [loc])
                XCTAssertFalse(val.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                XCTAssertFalse(val.contains("产品专属"), "Forbidden '产品专属' copy in \(loc)[\(k)]")
            }
        }
        // Global check across all keys for forbidden "产品专属"
        for (loc, table) in UiCopyCatalog.allTablesForAudit {
            for (k, v) in table {
                XCTAssertFalse(v.contains("产品专属"), "Forbidden '产品专属' copy in \(loc)[\(k)]")
            }
        }

        let forcePattern = try NSRegularExpression(pattern: #"([A-Za-z0-9_)\]]|\?)!(?!=)"#)
        let sourcesDir = macosRoot().appendingPathComponent("Sources")
        let enumerator = FileManager.default.enumerator(at: sourcesDir, includingPropertiesForKeys: nil)
        while let url = enumerator?.nextObject() as? URL {
            guard url.pathExtension == "swift" else { continue }
            let src = try String(contentsOf: url, encoding: .utf8)
            let lines = src.split(separator: "\n", omittingEmptySubsequences: false)
            XCTAssertLessThanOrEqual(lines.count, 400, "\(url.lastPathComponent) exceeds 400-line cap (\(lines.count))")
            for (idx, line) in lines.enumerated() {
                let code = String(line).components(separatedBy: "//").first ?? ""
                let ns = code as NSString
                XCTAssertNil(forcePattern.firstMatch(in: code, range: NSRange(location: 0, length: ns.length)),
                             "Forbidden Swift force unwrap in \(url.lastPathComponent):\(idx + 1)")
            }
        }
    }
}
