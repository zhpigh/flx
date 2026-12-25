// SPDX-License-Identifier: Apache-2.0

import Foundation
import XCTest
@testable import FlxClientCore

private struct Wave78OkEmptyTransport: FlxRpcTransport {
    func call(method: String, params: JSONValue, locale: String?) async -> ResponseEnvelope {
        ResponseEnvelope(
            ok: true, code: .ok, stepId: method, retryable: false, facts: .object([:]),
            activeLocale: locale ?? "zh-Hans", direction: .ltr, messageKey: "ok",
            params: [:], message: "OK", nextAction: nil, diagnostic: nil
        )
    }
}

final class Wave78P0AuditTests: XCTestCase {
    private func makeDefaults() -> UserDefaults {
        let suite = "dev.flx.tests.wave78.\(UUID().uuidString)"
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

    // 1. P0 #1: Canonical 30-option selector exact order, dynamic system label, zero 跟随系统, < 16ms hot switch, canonical config.json persistence
    @MainActor
    func testCanonical13LanguageSelectorHotSwitchAndStandardCodePersistence() async throws {
        let expectedCodes = [
            "system", "zh-CN", "zh-TW", "en", "ja", "ko", "fr", "de", "es", "pt",
            "it", "nl", "ru", "uk", "pl", "tr", "ar", "fa", "he", "hi",
            "th", "vi", "id", "ms", "sv", "da", "nb", "fi", "cs", "el"
        ]
        XCTAssertEqual(SovereignLanguages.standardCodes, expectedCodes)

        let repoPacksURL = try XCTUnwrap(DynamicI18nPackStore.discoverRepoPacksDirectory())
        let cacheDir = FileManager.default.temporaryDirectory.appendingPathComponent("flx-w78-i18n-\(UUID().uuidString)", isDirectory: true)
        addTeardownBlock { try? FileManager.default.removeItem(at: cacheDir) }
        let packStore = DynamicI18nPackStore(cacheDirectory: cacheDir, baseURLs: [repoPacksURL.absoluteString])
        let ls = GlobalLocaleStore(defaults: makeDefaults(), preferredLanguages: ["zh-Hans-CN"], packStore: packStore)
        let optsZh = ls.canonicalSelectorOptions
        XCTAssertEqual(optsZh.map(\.code), expectedCodes)
        XCTAssertEqual(optsZh.first?.label, "系统")
        XCTAssertEqual(ls.selectedLanguageDisplayLabel, "系统")
        XCTAssertFalse(ls.selectedLanguageDisplayLabel.contains("跟随系统"))

        // Pre-fetch dynamic packs for hot-switch latency check (built-in zh-CN/en + cached dynamic packs)
        for code in ["zh-TW", "ja", "ko", "fr", "de", "es", "pt", "ru", "ar", "hi"] {
            let loaded = await packStore.fetchPack(code: code)
            XCTAssertTrue(loaded, "Expected dynamic pack \(code) to load from repo packs")
        }
        let expectedSystemLabels: [(String, String)] = [
            ("zh-CN", "系统"), ("zh-TW", "系統"), ("en", "System"), ("ja", "システム"),
            ("ko", "시스템"), ("fr", "Système"), ("de", "System"), ("es", "Sistema"),
            ("pt", "Sistema"), ("ru", "Система"), ("ar", "النظام"), ("hi", "सिस्टम")
        ]
        for (code, expected) in expectedSystemLabels {
            XCTAssertEqual(SovereignLanguages.systemLabel(for: code, packStore: packStore), expected, "System label mismatch for \(code)")
        }

        // Measure hot-switch cycle zh-CN -> en -> ja -> ar -> ko -> fr -> zh-CN (must be < 16ms each once cached)
        let cycle: [(code: String, navHome: String, dir: TextDirection)] = [
            ("zh-CN", "首页", .ltr),
            ("en", "Home", .ltr),
            ("ja", "ホーム", .ltr),
            ("ar", "الرئيسية", .rtl),
            ("ko", "홈", .ltr),
            ("fr", "Accueil", .ltr),
            ("zh-CN", "首页", .ltr)
        ]
        for step in cycle {
            let t0 = DispatchTime.now().uptimeNanoseconds
            ls.setPreference(step.code)
            let elapsedMs = Double(DispatchTime.now().uptimeNanoseconds - t0) / 1_000_000.0
            XCTAssertLessThan(elapsedMs, 16.0, "Hot switch to \(step.code) took \(elapsedMs) ms (>= 16ms)")
            XCTAssertEqual(ls.canonicalLanguageCode, step.code)
            XCTAssertEqual(ls.direction, step.dir)
            XCTAssertEqual(ls.ui("nav.home"), step.navHome)
        }

        // SovereignPrefsStore must persist ONLY canonical standard codes on disk
        let tmpDir = FileManager.default.temporaryDirectory.appendingPathComponent("flx-w78-prefs-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tmpDir, withIntermediateDirectories: true)
        addTeardownBlock { try? FileManager.default.removeItem(at: tmpDir) }
        let cfgURL = tmpDir.appendingPathComponent("apps/flx/config.json")
        let store = SovereignPrefsStore(fileURL: cfgURL)
        for (input, expected) in [("zh-Hans", "zh-CN"), ("zh-Hant", "zh-TW"), ("pt-BR", "pt"), ("en-US", "en"), ("system", "system")] {
            XCTAssertTrue(store.write(language: input, theme: .light))
            let raw = try Data(contentsOf: cfgURL)
            let obj = try XCTUnwrap(try JSONSerialization.jsonObject(with: raw) as? [String: Any])
            XCTAssertEqual(obj["language"] as? String, expected)
            let vals = try XCTUnwrap(obj["values"] as? [String: Any])
            XCTAssertEqual(vals["general.language"] as? String, expected)
        }
    }

    // 2. P0 #2: AI & Models full sovereign.brain.v1 5-block blueprint + pure brand names + 6pt solid green dot + 3-tabs
    func testBrainSettingsThreeBlockBlueprintInvariants() throws {
        let root = macosRoot()
        let brainSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/BrainSettingsView.swift"), encoding: .utf8)
        XCTAssertTrue(brainSrc.contains("primarySummaryCard("))
        XCTAssertTrue(brainSrc.contains("reasoningEffortBar("))
        XCTAssertTrue(brainSrc.contains("mainThreeTabsSection("))
        XCTAssertTrue(brainSrc.contains("scenePreferencesBlock("))
        XCTAssertTrue(brainSrc.contains("externalCapabilitiesCard("))
        XCTAssertTrue(brainSrc.contains("CraftStatusDot(color: p.statusGreen, size: 6)"))
        XCTAssertFalse(brainSrc.contains("Gemini CLI"), "Local tool display names must strip CLI suffix")
        XCTAssertFalse(brainSrc.contains("\"豆包\""), "Doubao provider label must be localized, not hardcoded Chinese")

        let modalSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/BrainAddEditModalView.swift"), encoding: .utf8)
        XCTAssertTrue(modalSrc.contains("addModelModalOverlay("))
        XCTAssertTrue(modalSrc.contains("editEndpointModalOverlay("))

        let settingsSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/SettingsView.swift"), encoding: .utf8)
        XCTAssertTrue(settingsSrc.contains("FlxBrainSettingsUI.modalOverlays("))
        XCTAssertTrue(settingsSrc.contains("localeStore.canonicalSelectorOptions"))
        XCTAssertFalse(settingsSrc.contains("priorityLanguageOrder"))
        XCTAssertFalse(settingsSrc.contains("followSystemLabel"))
    }

    // 3. P0 #3 & #4 & Phase 2: 0px Splitter, zero red-dot OK bug, humanized LiveConn rules, simplified Advanced/Proxy/Mesh, left rail cleanup
    @MainActor
    func testSplitterZeroGapLiveConnNoOkErrorAndPhase2Simplifications() async throws {
        let root = macosRoot()

        // 0px Splitter: physical 1px hairline layout width (`flxVDivider`) + overlay hit-zone
        let controlsSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/CraftControls.swift"), encoding: .utf8)
        XCTAssertTrue(controlsSrc.contains("flxVDivider(palette.hairline)"))
        XCTAssertTrue(controlsSrc.contains(".overlay {"))
        XCTAssertTrue(controlsSrc.contains(".zIndex(10)"))
        XCTAssertFalse(controlsSrc.contains(".flxFrame(width: 6)"), "Splitter must NEVER occupy 6pt layout width")

        // Live Connections: ok=true with empty facts must NEVER render red-dot "OK" banner
        let vm = AppViewModel(
            transport: Wave78OkEmptyTransport(),
            localeStore: GlobalLocaleStore(defaults: makeDefaults(), preferredLanguages: ["zh-Hans"], initialPreference: "zh-CN"),
            nodeOverrideDefaults: makeDefaults()
        )
        vm.connectionPhase = .connected
        _ = await vm.refreshLiveConnectionsSnapshot(silent: true)
        XCTAssertNil(vm.liveConnState.statusBanner, "Silent refresh with ok=true must never render red-dot OK error bar")
        XCTAssertFalse(vm.liveConnState.isStatusBannerError)

        vm.setLiveConnBanner("OK", isError: true)
        XCTAssertNil(vm.liveConnState.statusBanner, "Red error banner must reject literal 'OK'")

        // Humanized rule labels in LiveConnectionsSheetView
        let liveSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/LiveConnectionsSheetView.swift"), encoding: .utf8)
        XCTAssertTrue(liveSrc.contains("localizedRuleDisplay(for: conn)"))
        XCTAssertTrue(liveSrc.contains("liveconn.rule_type.service_pack"))
        XCTAssertTrue(liveSrc.contains("liveconn.rule_type.default"))
        XCTAssertTrue(liveSrc.contains("liveconn.rule_type.rule"))

        // Simplified Advanced (no engineer knobs, no duplicate open_config button, Live Connections moved here)
        let settingsSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/SettingsView.swift"), encoding: .utf8)
        XCTAssertFalse(settingsSrc.contains("settings.dns_health"))
        XCTAssertFalse(settingsSrc.contains("settings.node_health"))
        XCTAssertTrue(settingsSrc.contains("flx.cfg.safety.kill_switch.label"))
        XCTAssertTrue(settingsSrc.contains("liveconn.view_btn"))

        let icebergViewsSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/IcebergSettingsViews.swift"), encoding: .utf8)
        XCTAssertTrue(icebergViewsSrc.contains("iceberg.adv.config_file_label"))
        XCTAssertTrue(icebergViewsSrc.contains("iceberg.adv.reveal_in_finder"))
        XCTAssertTrue(icebergViewsSrc.contains("iceberg.adv.reset_defaults_label"))

        // Phase 2: MainControlWindow left rail removes Live Connections; Devices removes DevicesPathProbeCard and adds zero-device empty guide
        let mainSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/MainControlWindow.swift"), encoding: .utf8)
        XCTAssertFalse(mainSrc.contains("id: \"live_connections\""), "Left rail bottom must only contain Settings")

        let devicesSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/DevicesView.swift"), encoding: .utf8)
        XCTAssertFalse(devicesSrc.contains("DevicesPathProbeCard"))
        XCTAssertTrue(devicesSrc.contains("DevicesZeroEmptyStateView("))
        XCTAssertFalse(FileManager.default.fileExists(atPath: root.appendingPathComponent("Sources/FlxMacApp/DevicesPathProbeCard.swift").path))

        // Wave 78 copy parity across all 12 concrete languages
        let all12 = ["en", "zh-Hans", "zh-Hant", "ja", "de", "ar", "ko", "fr", "es", "pt", "ru", "hi"]
        for key in UiCopyCatalogWave78.allEnglishKeys {
            for loc in all12 {
                XCTAssertTrue(UiCopyCatalog.hasDirectTranslation(key: key, locale: loc), "Missing \(loc)[\(key)]")
                let val = UiCopyCatalog.translate(key: key, chain: [loc]).trimmingCharacters(in: .whitespacesAndNewlines)
                XCTAssertFalse(val.isEmpty, "Empty \(loc)[\(key)]")
            }
        }
        // Zero "跟随系统" / "Follow System" / "200" in prefs.language.*
        for loc in all12 {
            let sysTxt = UiCopyCatalog.translate(key: "prefs.language.follow_system", chain: [loc])
            XCTAssertFalse(sysTxt.contains("跟随系统"), "Forbidden 跟随系统 in \(loc): \(sysTxt)")
            XCTAssertFalse(sysTxt.lowercased().contains("follow system"), "Forbidden Follow System in \(loc): \(sysTxt)")
            let searchTxt = UiCopyCatalog.translate(key: "prefs.language.search", chain: [loc])
            XCTAssertFalse(searchTxt.contains("200"), "Forbidden 200 in \(loc): \(searchTxt)")
            XCTAssertFalse(searchTxt.contains("184"), "Forbidden 184 in \(loc): \(searchTxt)")
        }

        // Live dogfooding regression: ShareEgressPolicy copy keys must all translate cleanly across 12 languages (never leak raw key)
        for policy in ShareEgressPolicy.allCases {
            for loc in all12 {
                XCTAssertTrue(UiCopyCatalog.hasDirectTranslation(key: policy.copyKey, locale: loc), "Missing \(loc)[\(policy.copyKey)]")
                let val = UiCopyCatalog.translate(key: policy.copyKey, chain: [loc])
                XCTAssertNotEqual(val, policy.copyKey)
                XCTAssertFalse(val.contains("liquid.share."))
            }
        }

        // Home stays strictly Wave 77 3-card layout with 分流规则: 规则 / 全局 / 直连
        let homeSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/HomeOverviewView.swift"), encoding: .utf8)
        XCTAssertFalse(homeSrc.contains("quickNodesCard"))
        XCTAssertEqual(UiCopyCatalog.translate(key: "home.mode_card_title", chain: ["zh-Hans"]), "分流规则")
    }
}
