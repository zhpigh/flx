// SPDX-License-Identifier: Apache-2.0

import Darwin
import Foundation
import XCTest
@testable import FlxClientCore

/// Wave 11B zero-regex routing rules unit tests + real Swift <-> Rust Wave 11A UDS E2E.
/// Launches the real `flxctl daemon` (`FLX_LIVE_DAEMON_BIN`) with `FLX_SYSPROXY_DRY_RUN=1`
/// and verifies `rules.list`, `rules.set` (ServicePack, AppProcess, DomainSuffix, AI guard,
/// toggle & delete), and `rules.test` end-to-end with zero mocks.
final class Wave11RulesE2ETests: XCTestCase {
    func testExtractDisplayHostStripsUrlSchemesPathsPortsAndWildcards() {
        XCTAssertEqual(
            RuleTargetFormatter.extractDisplayHost(from: "https://gemini.google.com/app?hl=zh#top"),
            "gemini.google.com"
        )
        XCTAssertEqual(
            RuleTargetFormatter.extractDisplayHost(from: "api.github.com:443"),
            "api.github.com"
        )
        XCTAssertEqual(
            RuleTargetFormatter.extractDisplayHost(from: "*.openai.com"),
            "openai.com"
        )
        XCTAssertEqual(
            RuleTargetFormatter.extractDisplayHost(from: "  .claude.ai/chat  "),
            "claude.ai"
        )
        XCTAssertEqual(
            RuleTargetFormatter.extractDisplayHost(from: "[2001:db8::1]:443"),
            "2001:db8::1"
        )
        XCTAssertEqual(RuleTargetFormatter.extractDisplayHost(from: "   "), "")
    }

    @MainActor
    func testHumanOutboundLabelsAcrossLocalesAndRuleTestVerdict() {
        let suite = "dev.flx.tests.wave11.labels.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defaults.removePersistentDomain(forName: suite)

        let zhStore = GlobalLocaleStore(defaults: defaults, preferredLanguages: ["zh-Hans"])
        zhStore.setPreference("zh-Hans")
        XCTAssertEqual(RuleTargetFormatter.humanOutboundLabel(for: "auto:US", localeStore: zhStore), "美国 · 自动最快")
        XCTAssertEqual(RuleTargetFormatter.humanOutboundLabel(for: "auto:JP", localeStore: zhStore), "日本 · 自动最快")
        XCTAssertEqual(RuleTargetFormatter.humanOutboundLabel(for: "auto:HK", localeStore: zhStore), "香港 · 自动最快")
        XCTAssertEqual(RuleTargetFormatter.humanOutboundLabel(for: "auto:SG", localeStore: zhStore), "新加坡 · 自动最快")
        XCTAssertEqual(RuleTargetFormatter.humanOutboundLabel(for: "auto:fastest", localeStore: zhStore), "全球最快")
        XCTAssertEqual(RuleTargetFormatter.humanOutboundLabel(for: "direct", localeStore: zhStore), "直连")
        XCTAssertEqual(RuleTargetFormatter.humanOutboundLabel(for: "reject", localeStore: zhStore), "拦截")
        XCTAssertEqual(RuleTargetFormatter.humanOutboundLabel(for: "United States 01", localeStore: zhStore), "United States 01")

        let enStore = GlobalLocaleStore(defaults: defaults, preferredLanguages: ["en"])
        enStore.setPreference("en")
        XCTAssertEqual(RuleTargetFormatter.humanOutboundLabel(for: "auto:US", localeStore: enStore), "US · Auto Fastest")
        XCTAssertEqual(RuleTargetFormatter.humanOutboundLabel(for: "auto:fastest", localeStore: enStore), "Global Fastest")
        XCTAssertEqual(RuleTargetFormatter.humanOutboundLabel(for: "direct", localeStore: enStore), "Direct")
        XCTAssertEqual(RuleTargetFormatter.humanOutboundLabel(for: "reject", localeStore: enStore), "Block")
    }

    func testWave11CopyKeysHave100PercentSixLocaleParity() {
        let wave11Keys = UiCopyCatalogWave11.allEnglishKeys
        XCTAssertGreaterThanOrEqual(wave11Keys.count, 50)
        for locale in ["en", "zh-Hans", "zh-Hant", "ja", "de", "ar"] {
            let missing = wave11Keys.filter { !UiCopyCatalog.hasDirectTranslation(key: $0, locale: locale) }
            XCTAssertTrue(
                missing.isEmpty,
                "Wave 11 locale \(locale) missing keys: \(missing.sorted())"
            )
        }
    }

    @MainActor
    func testLiveRustDaemonWave11ZeroRegexRulesE2E() async throws {
        let env = ProcessInfo.processInfo.environment
        guard let binPath = env["FLX_LIVE_DAEMON_BIN"] ?? env["FLX_DAEMON_BIN"],
              !binPath.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            throw XCTSkip("Set FLX_LIVE_DAEMON_BIN to run Wave 11A real Rust UDS E2E")
        }

        let runtimeDir = try EmbeddedDaemonManager.makeIsolatedTempDirectory(prefix: "flx-w11")
        let config = EmbeddedDaemonConfig(
            binaryURL: URL(fileURLWithPath: binPath),
            runtimeDirectory: runtimeDir,
            mixedListenAddr: "127.0.0.1:0",
            confirmMs: 10_000,
            startupTimeoutSeconds: 8.0,
            shutdownTimeoutSeconds: 3.0,
            removeRuntimeDirectoryOnStop: true,
            extraEnvironment: ["FLX_SYSPROXY_DRY_RUN": "1"]
        )
        let daemon = EmbeddedDaemonManager(config: config)
        defer { daemon.stop() }

        try daemon.start()
        let daemonPid = try XCTUnwrap(daemon.processIdentifier)
        let client = daemon.makeRpcClient(defaultLocale: "zh-Hans", timeoutSeconds: 8.0)

        let suite = "dev.flx.tests.wave11.e2e.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defaults.removePersistentDomain(forName: suite)
        let vm = AppViewModel(
            transport: client,
            themeController: ThemeController(defaults: defaults),
            localeStore: GlobalLocaleStore(defaults: defaults, preferredLanguages: ["zh-Hans"])
        )

        // 1. Import real regional nodes (US, JP, HK) into live Rust daemon
        let surgeConfig = """
        [Proxy]
        United States 01 = trojan, 127.0.0.1, 18443, password=test
        Japan Tokyo 01 = trojan, 127.0.0.1, 18444, password=test
        Hong Kong 01 = trojan, 127.0.0.1, 18445, password=test
        """
        let importEnv = await client.importNodes(payload: surgeConfig)
        XCTAssertTrue(importEnv.ok, "Import failed: \(importEnv.diagnostic ?? importEnv.message)")
        await vm.refreshIfChanged(force: true)

        // 2. rules.list loads all 8 built-in service packs & discovered auto-region groups
        await vm.refreshRules()
        let packIds = Set(vm.servicePacks.map(\.id))
        for expected in ["gemini", "openai", "claude", "tiktok", "netflix", "youtube", "github", "china_direct"] {
            XCTAssertTrue(packIds.contains(expected), "Missing built-in service pack: \(expected)")
        }
        let regionTargets = Set(vm.regionGroups.map(\.target))
        XCTAssertTrue(regionTargets.contains("auto:fastest"))
        XCTAssertTrue(regionTargets.contains("auto:US"))
        XCTAssertTrue(regionTargets.contains("auto:JP"))
        XCTAssertTrue(regionTargets.contains("auto:HK"))

        // 3. AI actor must be rejected by rules.set Human-only guard
        let aiReject = await client.upsertRule(
            condition: .servicePack(id: "gemini"),
            outbound: "auto:US",
            actorKind: "ai",
            actorId: "untrusted-agent"
        )
        XCTAssertFalse(aiReject.ok)
        XCTAssertEqual(aiReject.code, .unauthorized)

        // 4. Upsert Gemini -> auto:US and Cursor AppProcess -> auto:JP via AppViewModel
        let savedGemini = await vm.upsertRule(
            id: "rule-e2e-gemini",
            condition: .servicePack(id: "gemini"),
            outbound: "auto:US"
        )
        XCTAssertTrue(savedGemini)

        let savedCursor = await vm.upsertRule(
            id: "rule-e2e-cursor",
            condition: .appProcess(nameOrBundle: "Cursor", includeChildren: true),
            outbound: "auto:JP",
            note: "Cursor"
        )
        XCTAssertTrue(savedCursor)

        // 5. 1-click quick domain rule from a Live Connections target (`api.github.com:443`)
        let savedQuick = await vm.createQuickDomainRule(
            fromTarget: "api.github.com:443",
            outbound: "auto:HK"
        )
        XCTAssertTrue(savedQuick)
        XCTAssertEqual(vm.userRules.count, 3)

        // 6. rules.test verifies Gemini URL resolves to auto:US -> United States 01
        await vm.testRule(target: "https://gemini.google.com/app")
        let geminiResult = try XCTUnwrap(vm.lastRuleTestResult)
        XCTAssertEqual(geminiResult.canonicalHost, "gemini.google.com")
        XCTAssertEqual(geminiResult.matchedRule, "rule-e2e-gemini")
        XCTAssertEqual(geminiResult.targetPolicy, "auto:US")
        XCTAssertEqual(geminiResult.resolvedOutbound, "United States 01")
        XCTAssertFalse(geminiResult.failClosed)
        XCTAssertTrue(vm.formatRuleTestVerdict(geminiResult).contains("United States 01"))

        // 7. rules.test verifies AppProcess (`Cursor`) resolves to auto:JP -> Japan Tokyo 01
        await vm.testRule(target: "https://example.org/workspace", app: "Cursor")
        let cursorResult = try XCTUnwrap(vm.lastRuleTestResult)
        XCTAssertEqual(cursorResult.matchedRule, "rule-e2e-cursor")
        XCTAssertEqual(cursorResult.targetPolicy, "auto:JP")
        XCTAssertEqual(cursorResult.resolvedOutbound, "Japan Tokyo 01")
        XCTAssertFalse(cursorResult.failClosed)

        // 8. rules.test verifies quick domain rule resolves api.github.com -> auto:HK -> Hong Kong 01
        await vm.testRule(target: "https://api.github.com/repos/flx")
        let ghResult = try XCTUnwrap(vm.lastRuleTestResult)
        XCTAssertEqual(ghResult.targetPolicy, "auto:HK")
        XCTAssertEqual(ghResult.resolvedOutbound, "Hong Kong 01")
        XCTAssertFalse(ghResult.failClosed)

        // 9. Toggle Gemini rule OFF -> no longer matches Gemini rule
        let toggled = await vm.toggleRule(id: "rule-e2e-gemini", enabled: false)
        XCTAssertTrue(toggled)
        await vm.testRule(target: "https://gemini.google.com/app")
        let afterDisable = try XCTUnwrap(vm.lastRuleTestResult)
        XCTAssertNotEqual(afterDisable.matchedRule, "rule-e2e-gemini")

        // 10. Delete Cursor rule -> persists cleanly
        let deleted = await vm.deleteRule(id: "rule-e2e-cursor")
        XCTAssertTrue(deleted)
        XCTAssertEqual(vm.userRules.count, 2)
        XCTAssertFalse(vm.userRules.contains(where: { $0.id == "rule-e2e-cursor" }))

        // 11. Clean daemon termination
        daemon.stop()
        XCTAssertEqual(Darwin.kill(daemonPid, 0), -1)
        XCTAssertEqual(errno, ESRCH)
    }
}
