// SPDX-License-Identifier: Apache-2.0

import Darwin
import Foundation
import XCTest
@testable import FlxClientCore

/// Wave 16B unit + zero-mock real Rust daemon UDS E2E tests (`api_endpoint`, `process_and_target`,
/// drag-reorder, `node_policies`, 4-layer `MatchedLayer`, `auto:fastest`, Launch at Login, silent auto-refresh, pairing).
final class Wave16FourLayerRulesE2ETests: XCTestCase {
    func testApiEndpointAndProcessTargetZeroRegexParsers() {
        let openai = RuleTargetFormatter.parseApiEndpoint(from: "api.openai.com:443/v1/")
        XCTAssertEqual(openai?.host, "api.openai.com")
        XCTAssertEqual(openai?.port, 443)
        XCTAssertEqual(openai?.pathPrefix, "/v1")
        XCTAssertEqual(openai?.summary, "api.openai.com:443/v1")

        let gemini = RuleTargetFormatter.parseApiEndpoint(
            from: "https://generativelanguage.googleapis.com/v1beta?key=ignored#frag"
        )
        XCTAssertEqual(gemini?.host, "generativelanguage.googleapis.com")
        XCTAssertNil(gemini?.port)
        XCTAssertEqual(gemini?.pathPrefix, "/v1beta")

        let ipv6 = RuleTargetFormatter.parseApiEndpoint(from: "[2001:db8::1]:8443/api")
        XCTAssertEqual(ipv6?.host, "2001:db8::1")
        XCTAssertEqual(ipv6?.port, 8443)
        XCTAssertEqual(ipv6?.pathPrefix, "/api")

        // Reject traversal, invalid ports, and whitespace/control characters
        XCTAssertNil(RuleTargetFormatter.parseApiEndpoint(from: "api.openai.com/v1/../admin"))
        XCTAssertNil(RuleTargetFormatter.parseApiEndpoint(from: "api.openai.com:0/v1"))
        XCTAssertNil(RuleTargetFormatter.parseApiEndpoint(from: "api.openai.com:70000/v1"))
        XCTAssertNil(RuleTargetFormatter.parseApiEndpoint(from: "api.openai.com/v1//v2"))

        let combo = RuleTargetFormatter.parseProcessAndTargetCondition(
            process: "  Cursor  ",
            target: "https://api.anthropic.com/v1/messages"
        )
        XCTAssertEqual(combo, .processAndTarget(process: "Cursor", targetHost: "api.anthropic.com"))
        XCTAssertNil(RuleTargetFormatter.parseProcessAndTargetCondition(process: "   ", target: "github.com"))

        // Per-node quick classifier keeps CIDR as ip_cidr and path/port as api_endpoint
        XCTAssertEqual(
            RuleTargetFormatter.parseNodePolicyCondition(from: "10.0.0.0/8"),
            .ipCidr(cidr: "10.0.0.0/8")
        )
        XCTAssertEqual(
            RuleTargetFormatter.parseNodePolicyCondition(from: "api.openai.com:443/v1"),
            .apiEndpoint(host: "api.openai.com", port: 443, pathPrefix: "/v1")
        )
        XCTAssertEqual(
            RuleTargetFormatter.parseNodePolicyCondition(from: "Cursor", isApp: true),
            .appProcess(nameOrBundle: "Cursor", includeChildren: true)
        )
        XCTAssertEqual(
            RuleTargetFormatter.parseNodePolicyCondition(from: "https://github.com/org/repo"),
            .apiEndpoint(host: "github.com", port: nil, pathPrefix: "/org/repo")
        )
        XCTAssertEqual(
            RuleTargetFormatter.parseNodePolicyCondition(from: "corp.internal"),
            .domainSuffix(domain: "corp.internal")
        )
    }

    func testWave16SixLocaleParityZeroCompetitorNamesAndZeroJargon() {
        let keys = UiCopyCatalogWave16.allEnglishKeys
        XCTAssertGreaterThanOrEqual(keys.count, 80)

        let locales = ["en", "zh-Hans", "zh-Hant", "ja", "de", "ar"]
        for locale in locales {
            let missing = keys.filter { !UiCopyCatalog.hasDirectTranslation(key: $0, locale: locale) }
            XCTAssertTrue(missing.isEmpty, "Wave 16 locale \(locale) missing keys: \(missing.sorted())")
        }

        let forbiddenTerms = [
            "clash", "mihomo", "shadowrocket", "surge", "sing-box", "singbox",
            "v2ray", "nekobox", "flclash", "mcp", "o(1)", "userrule", "smappservice"
        ]
        let allTables = UiCopyCatalog.allTablesForAudit
        for (locale, table) in allTables {
            for key in keys {
                let value = table[key] ?? ""
                let lowered = value.lowercased()
                for forbidden in forbiddenTerms {
                    XCTAssertFalse(
                        lowered.contains(forbidden),
                        "Forbidden term '\(forbidden)' in \(locale)[\(key)] = '\(value)'"
                    )
                }
            }
        }
    }

    @MainActor
    func testLaunchAtLoginFailureDoesNotCrashOrFalselyFlipState() {
        struct FailingLaunchManager: LaunchAtLoginManaging {
            func currentState() -> LaunchAtLoginState { .disabled }
            func setEnabled(_ enabled: Bool) throws {
                throw NSError(domain: "SMAppServiceError", code: 1, userInfo: nil)
            }
        }

        let defaults = makeIsolatedDefaults()
        let vm = AppViewModel(
            transport: IdleStubTransport(),
            themeController: ThemeController(defaults: defaults),
            localeStore: GlobalLocaleStore(defaults: defaults, preferredLanguages: ["zh-Hans"]),
            nodeOverrideDefaults: defaults,
            launchAtLoginManager: FailingLaunchManager()
        )
        XCTAssertFalse(vm.launchAtLoginEnabled)

        vm.setLaunchAtLogin(true)
        XCTAssertFalse(vm.launchAtLoginEnabled, "Failed registration must never falsely flip toggle to ON")
        XCTAssertNotNil(vm.launchAtLoginStatusMessage)
        XCTAssertFalse(vm.launchAtLoginStatusMessage?.isEmpty ?? true)
        XCTAssertTrue(vm.runtimeLogEvents.contains { $0.category == .warning })
    }

    @MainActor
    func testSilentBackgroundAutoRefreshRunsOnlyWhenEnabledDueAndIdleWithZeroToasts() async {
        let now = Date(timeIntervalSince1970: 1_750_000_000)
        let defaults = makeIsolatedDefaults()
        let transport = AutoRefreshProbeTransport(dueUnixSecs: 1_749_900_000, intervalSecs: 3600)
        let vm = AppViewModel(
            transport: transport,
            themeController: ThemeController(defaults: defaults),
            localeStore: GlobalLocaleStore(defaults: defaults, preferredLanguages: ["zh-Hans"]),
            nowProvider: { now },
            nodeOverrideDefaults: defaults
        )
        vm.connectionPhase = .connected
        vm.isSysProxyEnabled = true
        vm.trafficStats = TrafficStats(upBps: 1024, downBps: 2048, totalUpBytes: 0, totalDownBytes: 0, activeConnections: 0)
        await vm.refreshSubscriptionsList()
        XCTAssertEqual(vm.subscriptions.count, 1)

        // Disabled -> must not refresh
        vm.setAutoRefreshSubscriptions(false)
        let skipped = await vm.tickAutoRefreshSubscriptionsIfDue()
        XCTAssertEqual(skipped, 0)
        XCTAssertEqual(transport.refreshCount, 0)

        // Enabled + idle + due -> silently refreshes with ZERO Toast and records log
        vm.setAutoRefreshSubscriptions(true)
        let refreshed = await vm.tickAutoRefreshSubscriptionsIfDue()
        XCTAssertEqual(refreshed, 1)
        XCTAssertEqual(transport.refreshCount, 1)
        XCTAssertNil(vm.activeToast, "Silent background auto-refresh must never spam Toast")
        XCTAssertTrue(vm.runtimeLogEvents.contains { $0.summary.contains("MainPool") })
    }

    @MainActor
    func testAutoSelectFastestNodeSkipsInfoNodesAndRuleOnlyNodes() async {
        let defaults = makeIsolatedDefaults()
        let vm = AppViewModel(
            transport: IdleStubTransport(),
            themeController: ThemeController(defaults: defaults),
            localeStore: GlobalLocaleStore(defaults: defaults, preferredLanguages: ["zh-Hans"]),
            nodeOverrideDefaults: defaults
        )
        vm.nodes = [
            OutboundNode(name: "剩余流量：120 GB", protocolName: "ss", server: "info.example", port: 443, group: "Sub", lastRttMs: 3, isInfoNode: true),
            OutboundNode(name: "US-RuleOnly", protocolName: "anytls", server: "us.example", port: 443, group: "Sub", lastRttMs: 5),
            OutboundNode(name: "JP-Slow", protocolName: "anytls", server: "jp.example", port: 443, group: "Sub", lastRttMs: 92),
            OutboundNode(name: "HK-Fast", protocolName: "anytls", server: "hk.example", port: 443, group: "Sub", lastRttMs: 14)
        ]
        await vm.setNodeOverridePolicy(.ruleOnly, for: "US-RuleOnly")

        XCTAssertEqual(vm.autoSelectFastestNode?.name, "HK-Fast")
        vm.isClientAutoSelectActive = true
        XCTAssertTrue(vm.isAutoSelectOutbound)
        XCTAssertEqual(vm.defaultExitDisplayName(), "自动选择（HK-Fast）")
        XCTAssertEqual(RoutingMode.uiModes, [.rule, .global])
        XCTAssertEqual(RoutingMode(rawValue: "direct"), .direct)
        XCTAssertEqual(AppViewModel.formatShortPairingCode(from: "a1b2c3d4e5f60718"), "A1B2-C3D4-E5F6-0718")
    }

    @MainActor
    func testLiveRustDaemonWave16FourLayerRulesDragReorderNodePoliciesAndAutoSelectE2E() async throws {
        let env = ProcessInfo.processInfo.environment
        guard let binPath = env["FLX_LIVE_DAEMON_BIN"] ?? env["FLX_DAEMON_BIN"],
              !binPath.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            throw XCTSkip("Set FLX_LIVE_DAEMON_BIN to run Wave 16B real Rust UDS E2E")
        }

        let runtimeDir = try EmbeddedDaemonManager.makeIsolatedTempDirectory(prefix: "flx-w16")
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

        let defaults = makeIsolatedDefaults()
        let vm = AppViewModel(
            transport: client,
            themeController: ThemeController(defaults: defaults),
            localeStore: GlobalLocaleStore(defaults: defaults, preferredLanguages: ["zh-Hans"]),
            nodeOverrideDefaults: defaults
        )

        // 1. Import 3 real regional nodes into live Rust daemon
        let nodesConfig = """
        [Proxy]
        United States 01 = trojan, us01.flx.example, 19443, password=test
        Japan Tokyo 01 = trojan, jp01.flx.example, 19444, password=test
        Hong Kong 01 = trojan, hk01.flx.example, 19445, password=test
        """
        let imp = await client.importNodes(payload: nodesConfig)
        XCTAssertTrue(imp.ok, "Import failed: \(imp.diagnostic ?? imp.message)")
        await vm.refreshIfChanged(force: true)

        // 2. Native kernel `auto:fastest` selection works directly against live Rust daemon
        let autoOk = await vm.selectAutoFastest()
        XCTAssertTrue(autoOk)
        XCTAssertEqual(vm.status?.selectedOutbound, "auto:fastest")
        XCTAssertTrue(vm.isAutoSelectOutbound)

        // 3. Create Wave 16A `api_endpoint` + `process_and_target` + fallback domain rule
        let okApi = await vm.upsertRule(
            id: "w16-api",
            condition: .apiEndpoint(host: "api.openai.com", port: 443, pathPrefix: "/v1"),
            outbound: "auto:US"
        )
        let okCombo = await vm.upsertRule(
            id: "w16-combo",
            condition: .processAndTarget(process: "Cursor", targetHost: "api.openai.com"),
            outbound: "auto:JP"
        )
        let okDomain = await vm.upsertRule(
            id: "w16-domain",
            condition: .domainSuffix(domain: "openai.com"),
            outbound: "auto:HK"
        )
        XCTAssertTrue(okApi && okCombo && okDomain)
        XCTAssertEqual(vm.userRules.map(\.id), ["w16-api", "w16-combo", "w16-domain"])
        // 4. Verify `api_endpoint` hits on /v1:443 (`user_rule`) and falls through to domain rule on /v2
        await vm.testRule(target: "https://api.openai.com:443/v1/chat/completions")
        let hitV1 = try XCTUnwrap(vm.lastRuleTestResult)
        XCTAssertEqual(hitV1.matchedRule, "w16-api")
        XCTAssertEqual(hitV1.matchedLayer, .userRule)
        XCTAssertEqual(hitV1.resolvedOutbound, "United States 01")
        await vm.testRule(target: "https://api.openai.com:443/v2/models")
        let hitV2 = try XCTUnwrap(vm.lastRuleTestResult)
        XCTAssertEqual(hitV2.matchedRule, "w16-domain")
        XCTAssertEqual(hitV2.matchedLayer, .userRule)
        XCTAssertEqual(hitV2.resolvedOutbound, "Hong Kong 01")
        // 5. Drag-reorder `w16-combo` above `w16-api` -> persists in `rules.list` AND changes `rules.test` winner!
        let reordered = await vm.moveRule(fromId: "w16-combo", toId: "w16-api")
        XCTAssertTrue(reordered)
        XCTAssertEqual(vm.userRules.map(\.id), ["w16-combo", "w16-api", "w16-domain"])
        await vm.testRule(target: "https://api.openai.com:443/v1/chat", app: "Cursor")
        let comboWins = try XCTUnwrap(vm.lastRuleTestResult)
        XCTAssertEqual(comboWins.matchedRule, "w16-combo")
        XCTAssertEqual(comboWins.matchedLayer, .userRule)
        XCTAssertEqual(comboWins.resolvedOutbound, "Japan Tokyo 01")
        // 6. In-place toggle `w16-combo` OFF -> `w16-api` wins again
        let toggledOff = await vm.toggleRule(id: "w16-combo", enabled: false)
        XCTAssertTrue(toggledOff)
        await vm.testRule(target: "https://api.openai.com:443/v1/chat", app: "Cursor")
        XCTAssertEqual(vm.lastRuleTestResult?.matchedRule, "w16-api")

        // 7. Per-node exclusive policy (`node_policies`): select `Hong Kong 01`, add `direct_bypass` + `allow_only`
        await vm.selectNode("Hong Kong 01")
        XCTAssertEqual(vm.status?.selectedOutbound, "Hong Kong 01")
        let savedBypass = await vm.addNodePolicyCondition(
            for: "Hong Kong 01",
            condition: .domainSuffix(domain: "intranet.corp"),
            toAllowOnly: false
        )
        let savedAllow = await vm.addNodePolicyCondition(
            for: "Hong Kong 01",
            condition: .domainSuffix(domain: "allowed.example"),
            toAllowOnly: true
        )
        XCTAssertTrue(savedBypass && savedAllow)
        XCTAssertEqual(vm.nodePolicy(for: "Hong Kong 01")?.allowOnly.count, 1)
        XCTAssertEqual(vm.nodePolicy(for: "Hong Kong 01")?.directBypass.count, 1)

        // Verify all 4 MatchedLayer attributions against live Rust daemon:
        // Layer 1: anti_self_lockout
        await vm.testRule(target: "127.0.0.1")
        XCTAssertEqual(vm.lastRuleTestResult?.matchedLayer, .antiSelfLockout)

        // Layer 2: node_policy (direct_bypass & allow_only deny)
        await vm.testRule(target: "portal.intranet.corp")
        XCTAssertEqual(vm.lastRuleTestResult?.matchedLayer, .nodePolicy)
        XCTAssertEqual(vm.lastRuleTestResult?.resolvedOutbound, "direct")

        await vm.testRule(target: "unlisted.example.org")
        XCTAssertEqual(vm.lastRuleTestResult?.matchedLayer, .nodePolicy)
        XCTAssertEqual(vm.lastRuleTestResult?.resolvedOutbound, "direct")

        // `allow_only` permit on active node -> Layer 2 (`node_policy`) -> Hong Kong 01
        await vm.testRule(target: "app.allowed.example")
        XCTAssertEqual(vm.lastRuleTestResult?.matchedLayer, .nodePolicy)
        XCTAssertEqual(vm.lastRuleTestResult?.resolvedOutbound, "Hong Kong 01")

        // Layer 4: global_default when switching to a node without exclusive policy
        await vm.selectNode("United States 01")
        await vm.testRule(target: "app.allowed.example")
        XCTAssertEqual(vm.lastRuleTestResult?.matchedLayer, .globalDefault)
        XCTAssertEqual(vm.lastRuleTestResult?.resolvedOutbound, "United States 01")

        // 8. Dual-mode pairing roundtrip (`pair.create` -> `pair.inspect`) with L-014 zero URI leak
        await vm.createPairingCode(relayUrl: "https://relay.flx.example", ttlSecs: 180)
        let session = try XCTUnwrap(vm.activePairSession)
        let inspected = await vm.inspectAndJoinPairingUri(session.uri)
        XCTAssertEqual(inspected?.valid, true)
        XCTAssertNil(vm.lastEnvelope?.facts["uri"])

        // 9. Clean daemon shutdown
        daemon.stop()
        XCTAssertEqual(Darwin.kill(daemonPid, 0), -1)
        XCTAssertEqual(errno, ESRCH)
    }

    private func makeIsolatedDefaults() -> UserDefaults {
        let suite = "dev.flx.tests.wave16.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defaults.removePersistentDomain(forName: suite)
        return defaults
    }
}

private final class IdleStubTransport: FlxRpcTransport, @unchecked Sendable {
    func call(method: String, params: JSONValue, locale: String?) async -> ResponseEnvelope {
        ResponseEnvelope(
            ok: true, code: .ok, stepId: method, retryable: false,
            facts: .object([:]), activeLocale: "zh-Hans", direction: .ltr,
            messageKey: "ok", params: [:], message: "OK", nextAction: nil, diagnostic: nil
        )
    }
}

private final class AutoRefreshProbeTransport: FlxRpcTransport, @unchecked Sendable {
    private let lock = NSLock()
    private let dueUnixSecs: UInt64
    private let intervalSecs: UInt64
    private var _refreshCount = 0

    var refreshCount: Int { lock.withLock { _refreshCount } }

    init(dueUnixSecs: UInt64, intervalSecs: UInt64) {
        self.dueUnixSecs = dueUnixSecs; self.intervalSecs = intervalSecs
    }

    func call(method: String, params: JSONValue, locale: String?) async -> ResponseEnvelope {
        lock.withLock {
            switch method {
            case "sub.list":
                return ok(method, .object([
                    "state_version": .int(1), "count": .int(1),
                    "subscriptions": .array([subJson(updated: dueUnixSecs)])
                ]))
            case "sub.refresh":
                _refreshCount += 1
                return ok(method, .object([
                    "state_version": .int(2), "group": .string("MainPool"), "imported_count": .int(5),
                    "removed_count": .int(0), "skipped_count": .int(0), "total_nodes": .int(5),
                    "warnings": .array([]), "subscription": subJson(updated: 1_750_000_000)
                ]))
            default:
                return ok(method, .object([:]))
            }
        }
    }

    private func subJson(updated: UInt64) -> JSONValue {
        .object([
            "group": .string("MainPool"), "url_host": .string("sub.example.com"),
            "last_updated_unix_secs": .int(Int64(updated)), "node_count": .int(5),
            "auto_refresh_secs": .int(Int64(intervalSecs))
        ])
    }

    private func ok(_ method: String, _ facts: JSONValue) -> ResponseEnvelope {
        ResponseEnvelope(
            ok: true, code: .ok, stepId: method, retryable: false,
            facts: facts, activeLocale: "zh-Hans", direction: .ltr,
            messageKey: "ok", params: [:], message: "OK", nextAction: nil, diagnostic: nil
        )
    }
}
