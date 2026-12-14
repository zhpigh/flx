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
        let zhHelp = UiCopyCatalog.translate(key: "help.master_switch", chain: ["zh-Hans"])
        XCTAssertFalse(zhHelp.contains("系统代理"))
    }

    func testParseHostOrCidrConditionClassifiesIpV4IpV6CidrAndDomains() {
        XCTAssertEqual(
            RuleTargetFormatter.parseHostOrCidrCondition(from: "1.1.1.1:443"),
            .ipCidr(cidr: "1.1.1.1/32")
        )
        XCTAssertEqual(
            RuleTargetFormatter.parseHostOrCidrCondition(from: "https://8.8.8.8/dns-query"),
            .ipCidr(cidr: "8.8.8.8/32")
        )
        XCTAssertEqual(
            RuleTargetFormatter.parseHostOrCidrCondition(from: "10.0.0.0/8"),
            .ipCidr(cidr: "10.0.0.0/8")
        )
        XCTAssertEqual(
            RuleTargetFormatter.parseHostOrCidrCondition(from: "[2001:4860:4860::8888]:443"),
            .ipCidr(cidr: "2001:4860:4860::8888/128")
        )
        XCTAssertEqual(
            RuleTargetFormatter.parseHostOrCidrCondition(from: "2001:db8::/32"),
            .ipCidr(cidr: "2001:db8::/32")
        )
        XCTAssertEqual(
            RuleTargetFormatter.parseHostOrCidrCondition(from: "https://gemini.google.com/app"),
            .domainSuffix(domain: "gemini.google.com")
        )
    }

    func testAppBundleInspectorPrefersCFBundleExecutableOverBundleId() throws {
        let tmpRoot = try EmbeddedDaemonManager.makeIsolatedTempDirectory(prefix: "flx-app-meta")
        defer { try? FileManager.default.removeItem(at: tmpRoot) }

        let appURL = try makeSyntheticAppBundle(
            in: tmpRoot,
            folderName: "Cursor Preview.app",
            displayName: "Cursor IDE",
            executableName: "Cursor",
            bundleId: "com.todesktop.230313mzl4w4u92"
        )
        let inspected = try XCTUnwrap(AppBundleInspector.inspectAppBundle(at: appURL))
        XCTAssertEqual(inspected.displayName, "Cursor IDE")
        XCTAssertEqual(inspected.executableName, "Cursor")
        XCTAssertEqual(inspected.matchIdentifier, "Cursor")
        XCTAssertEqual(inspected.bundleId, "com.todesktop.230313mzl4w4u92")

        let fallbackURL = try makeSyntheticAppBundle(
            in: tmpRoot,
            folderName: "WeChat.app",
            displayName: nil,
            executableName: nil,
            bundleId: "com.tencent.xinWeChat"
        )
        let fallback = try XCTUnwrap(AppBundleInspector.inspectAppBundle(at: fallbackURL))
        XCTAssertEqual(fallback.displayName, "WeChat")
        XCTAssertEqual(fallback.matchIdentifier, "WeChat")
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

        // 4. Upsert Gemini -> auto:US and inspected .app bundle executable (`Cursor`) -> auto:JP
        let savedGemini = await vm.upsertRule(
            id: "rule-e2e-gemini",
            condition: .servicePack(id: "gemini"),
            outbound: "auto:US"
        )
        XCTAssertTrue(savedGemini)

        let syntheticAppDir = try EmbeddedDaemonManager.makeIsolatedTempDirectory(prefix: "flx-drop")
        defer { try? FileManager.default.removeItem(at: syntheticAppDir) }
        let droppedAppURL = try makeSyntheticAppBundle(
            in: syntheticAppDir,
            folderName: "Cursor Preview.app",
            displayName: "Cursor IDE",
            executableName: "Cursor",
            bundleId: "com.todesktop.230313mzl4w4u92"
        )
        let droppedMeta = try XCTUnwrap(AppBundleInspector.inspectAppBundle(at: droppedAppURL))
        XCTAssertEqual(droppedMeta.matchIdentifier, "Cursor")

        let savedCursor = await vm.upsertRule(
            id: "rule-e2e-cursor",
            condition: .appProcess(nameOrBundle: droppedMeta.matchIdentifier, includeChildren: true),
            outbound: "auto:JP",
            note: droppedMeta.displayName
        )
        XCTAssertTrue(savedCursor)

        // 5. 1-click quick rules: domain (`api.github.com:443`) & IP (`1.1.1.1:443` -> ip_cidr `1.1.1.1/32`)
        let savedQuick = await vm.createQuickDomainRule(
            fromTarget: "api.github.com:443",
            outbound: "auto:HK"
        )
        XCTAssertTrue(savedQuick)

        let savedIpRule = await vm.createQuickDomainRule(
            fromTarget: "1.1.1.1:443",
            outbound: "auto:US"
        )
        XCTAssertTrue(savedIpRule, "IP target must auto-route as ip_cidr without INVALID_ARGUMENT")
        XCTAssertTrue(vm.userRules.contains(where: { $0.conditionType == "ip_cidr" && $0.conditionValue == "1.1.1.1/32" }))
        XCTAssertEqual(vm.userRules.count, 4)

        // 5b. Anti-self-lockout rejection (`127.0.0.1:8080`) exposes inline sheet error (never silent)
        let rejectedLoopback = await vm.createQuickDomainRule(
            fromTarget: "127.0.0.1:8080",
            outbound: "auto:US"
        )
        XCTAssertFalse(rejectedLoopback)
        XCTAssertNotNil(vm.lastRuleMutationError)
        XCTAssertFalse(vm.lastRuleMutationError?.isEmpty ?? true)
        XCTAssertTrue(vm.isRuleFeedbackError)

        // 6. rules.test verifies Gemini URL resolves to auto:US -> United States 01
        await vm.testRule(target: "https://gemini.google.com/app")
        let geminiResult = try XCTUnwrap(vm.lastRuleTestResult)
        XCTAssertEqual(geminiResult.canonicalHost, "gemini.google.com")
        XCTAssertEqual(geminiResult.matchedRule, "rule-e2e-gemini")
        XCTAssertEqual(geminiResult.targetPolicy, "auto:US")
        XCTAssertEqual(geminiResult.resolvedOutbound, "United States 01")
        XCTAssertFalse(geminiResult.failClosed)
        XCTAssertTrue(vm.formatRuleTestVerdict(geminiResult).contains("United States 01"))

        // 7. rules.test verifies inspected `.app` CFBundleExecutable (`Cursor`) hits auto:JP -> Japan Tokyo 01
        await vm.testRule(target: "https://example.org/workspace", app: "Cursor")
        let cursorResult = try XCTUnwrap(vm.lastRuleTestResult)
        XCTAssertEqual(cursorResult.matchedRule, "rule-e2e-cursor")
        XCTAssertEqual(cursorResult.targetPolicy, "auto:JP")
        XCTAssertEqual(cursorResult.resolvedOutbound, "Japan Tokyo 01")
        XCTAssertFalse(cursorResult.failClosed)

        // 8. rules.test verifies quick domain (`api.github.com`) and IP CIDR (`1.1.1.1`) rules
        await vm.testRule(target: "https://api.github.com/repos/flx")
        let ghResult = try XCTUnwrap(vm.lastRuleTestResult)
        XCTAssertEqual(ghResult.targetPolicy, "auto:HK")
        XCTAssertEqual(ghResult.resolvedOutbound, "Hong Kong 01")
        XCTAssertFalse(ghResult.failClosed)

        await vm.testRule(target: "1.1.1.1")
        let ipResult = try XCTUnwrap(vm.lastRuleTestResult)
        XCTAssertEqual(ipResult.targetPolicy, "auto:US")
        XCTAssertEqual(ipResult.resolvedOutbound, "United States 01")
        XCTAssertFalse(ipResult.failClosed)

        // 9. Toggle Gemini rule OFF -> no longer matches Gemini rule
        let toggled = await vm.toggleRule(id: "rule-e2e-gemini", enabled: false)
        XCTAssertTrue(toggled)
        await vm.testRule(target: "https://gemini.google.com/app")
        let afterDisable = try XCTUnwrap(vm.lastRuleTestResult)
        XCTAssertNotEqual(afterDisable.matchedRule, "rule-e2e-gemini")

        // 10. Delete Cursor rule -> persists cleanly
        let deleted = await vm.deleteRule(id: "rule-e2e-cursor")
        XCTAssertTrue(deleted)
        XCTAssertEqual(vm.userRules.count, 3)
        XCTAssertFalse(vm.userRules.contains(where: { $0.id == "rule-e2e-cursor" }))

        // 11. Clean daemon termination
        daemon.stop()
        XCTAssertEqual(Darwin.kill(daemonPid, 0), -1)
        XCTAssertEqual(errno, ESRCH)
    }

    private func makeSyntheticAppBundle(
        in dir: URL,
        folderName: String,
        displayName: String?,
        executableName: String?,
        bundleId: String?
    ) throws -> URL {
        let appURL = dir.appendingPathComponent(folderName, isDirectory: true)
        let contentsURL = appURL.appendingPathComponent("Contents", isDirectory: true)
        try FileManager.default.createDirectory(at: contentsURL, withIntermediateDirectories: true)
        var plist: [String: Any] = [:]
        if let displayName { plist["CFBundleDisplayName"] = displayName }
        if let executableName { plist["CFBundleExecutable"] = executableName }
        if let bundleId { plist["CFBundleIdentifier"] = bundleId }
        let data = try PropertyListSerialization.data(fromPropertyList: plist, format: .xml, options: 0)
        try data.write(to: contentsURL.appendingPathComponent("Info.plist"))
        return appURL
    }
}
