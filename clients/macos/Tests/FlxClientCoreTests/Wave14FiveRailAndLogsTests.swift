// SPDX-License-Identifier: Apache-2.0

import Darwin
import Foundation
import XCTest
@testable import FlxClientCore

/// Wave 14C unit + live Rust daemon E2E tests covering:
/// - 5-pillar navigation (`Nodes / Rules / Mesh / AI / Logs`) + Settings & lazy hydration
/// - Per-node override policy persistence & runtime decoupling (`followGlobal` / `forceGlobal` / `ruleOnly`)
/// - Global subscription refresh (`sub.list` -> `sub.refresh`) without leaking URL tokens
/// - Strict log redaction (`LogSanitizer`) & Logs aggregation / filtering / copy / clear
/// - 100% 6-locale parity for Wave 14C keys including `sensitive_direct`
final class Wave14FiveRailAndLogsTests: XCTestCase {
    private func makeIsolatedDefaults() -> UserDefaults {
        let suite = "dev.flx.tests.wave14c.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defaults.removePersistentDomain(forName: suite)
        return defaults
    }

    func testFivePillarPagesAndSixLocaleKeyParity() {
        XCTAssertEqual(
            AppPage.allCases,
            [.home, .connect, .rules, .devices, .ai, .logs, .settings]
        )

        let wave14Keys = UiCopyCatalogWave14.allEnglishKeys
        XCTAssertGreaterThanOrEqual(wave14Keys.count, 42)
        for locale in ["en", "zh-Hans", "zh-Hant", "ja", "de", "ar"] {
            let missing = wave14Keys.filter { !UiCopyCatalog.hasDirectTranslation(key: $0, locale: locale) }
            XCTAssertTrue(missing.isEmpty, "Wave 14C locale \(locale) missing keys: \(missing.sorted())")
        }

        XCTAssertEqual(UiCopyCatalog.translate(key: "nav.home", chain: ["zh-Hans"]), "首页")
        XCTAssertEqual(UiCopyCatalog.translate(key: "connect.filter_fastest", chain: ["zh-Hans"]), "速度优先")
        XCTAssertEqual(UiCopyCatalog.translate(key: "connect.filter_fastest", chain: ["zh-Hant"]), "速度優先")
        XCTAssertEqual(UiCopyCatalog.translate(key: "connect.filter_fastest", chain: ["en"]), "Fastest")
        XCTAssertEqual(UiCopyCatalog.translate(key: "rules.pack.sensitive_direct", chain: ["zh-Hans"]), "网银政务直连")
        XCTAssertEqual(UiCopyCatalog.translate(key: "nav.rules", chain: ["zh-Hans"]), "规则")
        XCTAssertEqual(UiCopyCatalog.translate(key: "nav.logs", chain: ["zh-Hans"]), "日志")
    }

    func testLogSanitizerRedactsSubscriptionTokensProxyUrisAndPasswords() {
        let subUrl = "Fetching https://user:secretpass@sub.provider.example:8443/api/v1/sub?token=eyJhbGciOiJIUzI1NiJ9&flag=clash"
        let cleanedSub = LogSanitizer.sanitize(subUrl)
        XCTAssertFalse(cleanedSub.contains("secretpass"))
        XCTAssertFalse(cleanedSub.contains("eyJhbGciOiJIUzI1NiJ9"))
        XCTAssertFalse(cleanedSub.contains("token="))
        XCTAssertTrue(cleanedSub.contains("https://sub.provider.example:8443/[REDACTED]"))

        let proxySamples = [
            "vless://550e8400-e29b-41d4-a716-446655440000@us1.example.com:443?pbk=secretkey#US01",
            "trojan://superSecretPassword123@jp1.example.com:443#JP01",
            "hysteria2://myHy2Pass@hk1.example.com:443/?sni=hk1.example.com",
            "anytls://anytlsSecretPass@sg1.example.com:443",
            "ss://YWVzLTI1Ni1nY206cGFzc3dvcmQ=@de1.example.com:8388",
            "socks5://admin:hunter2@127.0.0.1:1080"
        ]
        for sample in proxySamples {
            let sanitized = LogSanitizer.sanitize("import \(sample)")
            XCTAssertFalse(sanitized.contains("superSecretPassword123"))
            XCTAssertFalse(sanitized.contains("myHy2Pass"))
            XCTAssertFalse(sanitized.contains("anytlsSecretPass"))
            XCTAssertFalse(sanitized.contains("hunter2"))
            XCTAssertFalse(sanitized.contains("550e8400"))
            XCTAssertTrue(sanitized.contains("://[REDACTED]"), "Expected redacted URI in: \(sanitized)")
        }

        let kvSecrets = "connect password=myPlainPass token=tok_live_987654321 Authorization: Bearer jwt_secret_token_999\nforged line"
        let cleanedKv = LogSanitizer.sanitize(kvSecrets)
        XCTAssertFalse(cleanedKv.contains("myPlainPass"))
        XCTAssertFalse(cleanedKv.contains("tok_live_987654321"))
        XCTAssertFalse(cleanedKv.contains("jwt_secret_token_999"))
        XCTAssertFalse(cleanedKv.contains("\n"))
        XCTAssertTrue(cleanedKv.contains("password=[REDACTED]"))
        XCTAssertTrue(cleanedKv.contains("token=[REDACTED]"))
    }

    @MainActor
    func testNodeOverridePersistenceForceGlobalRestoreAndRuleOnlyProtection() async {
        let defaults = makeIsolatedDefaults()
        let transport = Wave14MockTransport()
        let vm = AppViewModel(
            transport: transport,
            themeController: ThemeController(defaults: defaults),
            localeStore: GlobalLocaleStore(defaults: defaults, preferredLanguages: ["zh-Hans"]),
            nodeOverrideDefaults: defaults
        )

        await vm.refreshIfChanged(force: true)
        XCTAssertEqual(vm.status?.selectedOutbound, "HK-01")
        XCTAssertEqual(vm.status?.mode, .rule)
        XCTAssertEqual(vm.globalPreferredMode, .rule)

        // 1. Configure US-01 as `forceGlobal` and JP-01 as `ruleOnly`
        await vm.setNodeOverridePolicy(.forceGlobal, for: "US-01")
        await vm.setNodeOverridePolicy(.ruleOnly, for: "JP-01")
        XCTAssertEqual(vm.overridePolicy(for: "US-01"), .forceGlobal)
        XCTAssertEqual(vm.overridePolicy(for: "JP-01"), .ruleOnly)

        // Verify local persistence across reload
        let reloadedStore = NodeOverrideStore(defaults: defaults)
        let persisted = reloadedStore.loadPolicies()
        XCTAssertEqual(persisted["US-01"], .forceGlobal)
        XCTAssertEqual(persisted["JP-01"], .ruleOnly)

        // 2. Selecting `forceGlobal` node switches daemon to `.global` while preserving `globalPreferredMode == .rule`
        await vm.selectNode("US-01")
        XCTAssertEqual(vm.status?.selectedOutbound, "US-01")
        XCTAssertEqual(vm.status?.mode, .global)
        XCTAssertTrue(vm.isModeOverriddenByNode)
        XCTAssertEqual(vm.globalPreferredMode, .rule)

        // 3. Selecting `ruleOnly` node must NOT change active default exit, but updates inspectedNodeName
        await vm.selectNode("JP-01")
        XCTAssertEqual(vm.status?.selectedOutbound, "US-01")
        XCTAssertEqual(vm.inspectedNodeName, "JP-01")
        XCTAssertEqual(vm.inspectedOutboundNode?.name, "JP-01")
        XCTAssertNotNil(vm.bannerMessage)
        XCTAssertFalse(vm.isBannerError)

        // 4. Switching back to `followGlobal` node (`HK-01`) restores daemon mode to `.rule` automatically
        await vm.selectNode("HK-01")
        XCTAssertEqual(vm.status?.selectedOutbound, "HK-01")
        XCTAssertEqual(vm.status?.mode, .rule)
        XCTAssertFalse(vm.isModeOverriddenByNode)

        // 5. Setting `ruleOnly` on currently active node (`HK-01`) fails over default exit to another eligible node
        await vm.setNodeOverridePolicy(.ruleOnly, for: "HK-01")
        XCTAssertEqual(vm.status?.selectedOutbound, "US-01")
        XCTAssertEqual(vm.inspectedNodeName, "HK-01")

        // 6. Removing a node cleans up its persisted override policy
        await vm.removeNode(name: "JP-01")
        XCTAssertEqual(vm.overridePolicy(for: "JP-01"), .followGlobal)
        XCTAssertNil(NodeOverrideStore(defaults: defaults).loadPolicies()["JP-01"])
    }

    @MainActor
    func testFivePillarLazyHydrationSubscriptionRefreshAndLogsLifecycle() async {
        let defaults = makeIsolatedDefaults()
        var currentNow = Date(timeIntervalSince1970: 1_760_000_000)
        let transport = Wave14MockTransport()
        let vm = AppViewModel(
            transport: transport,
            themeController: ThemeController(defaults: defaults),
            localeStore: GlobalLocaleStore(defaults: defaults, preferredLanguages: ["zh-Hans"]),
            nowProvider: { currentNow },
            nodeOverrideDefaults: defaults
        )

        // Cold start on .connect defers rules.list and audit.list
        await vm.refreshIfChanged(force: true)
        XCTAssertEqual(transport.callCount("rules.list"), 0)
        XCTAssertEqual(transport.callCount("audit.list"), 0)

        // Navigating to .rules lazily hydrates rules.list once
        vm.activePage = .rules
        await vm.hydrateSecondaryIfVisible()
        XCTAssertEqual(transport.callCount("rules.list"), 1)
        await vm.hydrateSecondaryIfVisible()
        XCTAssertEqual(transport.callCount("rules.list"), 1)

        // Refreshing subscriptions calls sub.list -> sub.refresh and logs host-only summary
        await vm.refreshAllSubscriptions()
        XCTAssertEqual(transport.callCount("sub.list"), 1)
        XCTAssertEqual(transport.callCount("sub.refresh"), 1)
        XCTAssertFalse(vm.isBannerError)

        // Navigating to .logs lazily hydrates audit.list and merges runtime logs
        vm.activePage = .logs
        await vm.hydrateSecondaryIfVisible()
        XCTAssertEqual(transport.callCount("audit.list"), 1)

        vm.appendRuntimeLog(
            category: .warning,
            source: .system,
            summary: "probe https://sub.example.com/get?token=secret12345 failed"
        )
        let allLogs = vm.aggregatedLogs(filter: .all)
        XCTAssertGreaterThanOrEqual(allLogs.count, 2)
        XCTAssertFalse(allLogs.contains { $0.summary.contains("secret12345") })

        let warningsOnly = vm.aggregatedLogs(filter: .warning)
        XCTAssertEqual(warningsOnly.count, 1)
        XCTAssertTrue(warningsOnly[0].summary.contains("https://sub.example.com/[REDACTED]"))

        let copyText = vm.formattedLogsForCopy(filter: .warning)
        XCTAssertTrue(copyText.contains("[WARNING]"))
        XCTAssertFalse(copyText.contains("secret12345"))

        // Clear logs hides existing logs; only newer events after clear appear
        vm.clearLogs()
        XCTAssertTrue(vm.aggregatedLogs(filter: .all).isEmpty)

        currentNow = currentNow.addingTimeInterval(2.0)
        vm.appendRuntimeLog(category: .rule, source: .rule, summary: "rule saved after clear")
        let afterClear = vm.aggregatedLogs(filter: .all)
        XCTAssertEqual(afterClear.count, 1)
        XCTAssertEqual(afterClear[0].category, .rule)
    }

    @MainActor
    func testLiveRustDaemonWave14SensitiveDirectAndSubListE2E() async throws {
        let env = ProcessInfo.processInfo.environment
        guard let binPath = env["FLX_LIVE_DAEMON_BIN"] ?? env["FLX_DAEMON_BIN"],
              !binPath.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            throw XCTSkip("Set FLX_LIVE_DAEMON_BIN to run Wave 14C real Rust UDS E2E")
        }

        let runtimeDir = try EmbeddedDaemonManager.makeIsolatedTempDirectory(prefix: "flx-w14c")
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

        let defaults = makeIsolatedDefaults()
        let client = daemon.makeRpcClient(defaultLocale: "zh-Hans", timeoutSeconds: 8.0)
        let vm = AppViewModel(
            transport: client,
            themeController: ThemeController(defaults: defaults),
            localeStore: GlobalLocaleStore(defaults: defaults, preferredLanguages: ["zh-Hans"]),
            nodeOverrideDefaults: defaults
        )

        await vm.refreshIfChanged(force: true)
        await vm.refreshRules()
        XCTAssertTrue(vm.servicePacks.contains { $0.id == "sensitive_direct" })

        let saved = await vm.upsertRule(
            id: "rule-e2e-sensitive",
            condition: .servicePack(id: "sensitive_direct"),
            outbound: "direct"
        )
        XCTAssertTrue(saved)

        await vm.refreshAllSubscriptions()
        XCTAssertFalse(vm.isBannerError)
        XCTAssertTrue(vm.subscriptions.isEmpty)

        daemon.stop()
    }
}

private final class Wave14MockTransport: FlxRpcTransport, @unchecked Sendable {
    private let lock = NSLock()
    private var counts: [String: Int] = [:]
    private var version: UInt64 = 1
    private var mode: RoutingMode = .rule
    private var selected = "HK-01"
    private var nodes = ["HK-01", "US-01", "JP-01"]

    func callCount(_ method: String) -> Int {
        lock.lock()
        defer { lock.unlock() }
        return counts[method, default: 0]
    }

    func call(method: String, params: JSONValue, locale: String?) async -> ResponseEnvelope {
        lock.lock()
        defer { lock.unlock() }
        counts[method, default: 0] += 1

        switch method {
        case "status":
            return ok(method, .object([
                "state_version": .int(Int64(version)),
                "mode": .string(mode.rawValue),
                "selected_outbound": .string(selected),
                "theme": .string("system"),
                "effective_theme": .string("light"),
                "locale": .string("zh-Hans"),
                "active_locale": .string("zh-Hans"),
                "fake_ip": .bool(true),
                "sniffing": .bool(true),
                "kill_switch": .bool(true),
                "node_count": .int(Int64(nodes.count)),
                "active_leases": .int(0),
                "active_isolated_proxies": .int(0),
                "sysproxy_enabled": .bool(true)
            ]))
        case "nodes.list":
            return ok(method, .object([
                "nodes": .array(nodes.map { name in
                    .object([
                        "name": .string(name),
                        "protocol": .string("anytls"),
                        "server": .string("edge.flx.example"),
                        "port": .int(443),
                        "group": .string("Asia"),
                        "last_rtt_ms": .int(24)
                    ])
                })
            ]))
        case "node.select":
            if let next = params["outbound"]?.stringValue, nodes.contains(next) {
                selected = next
                version += 1
            }
            return ok(method, .object(["state_version": .int(Int64(version)), "committed": .bool(true)]))
        case "mode.set":
            if let raw = params["mode"]?.stringValue, let next = RoutingMode(rawValue: raw) {
                mode = next
                version += 1
            }
            return ok(method, .object(["state_version": .int(Int64(version)), "committed": .bool(true)]))
        case "nodes.remove":
            if let name = params["name"]?.stringValue {
                nodes.removeAll { $0 == name }
                version += 1
            }
            return ok(method, .object(["state_version": .int(Int64(version)), "removed": .bool(true)]))
        case "rules.list":
            return ok(method, .object([
                "state_version": .int(Int64(version)),
                "rules": .array([]),
                "service_packs": .array([]),
                "region_groups": .array([])
            ]))
        case "sub.list":
            return ok(method, .object([
                "state_version": .int(Int64(version)),
                "count": .int(1),
                "subscriptions": .array([
                    .object([
                        "group": .string("Asia"),
                        "url_host": .string("sub.flx.example"),
                        "node_count": .int(Int64(nodes.count)),
                        "last_updated_unix_secs": .int(1_760_000_000),
                        "auto_refresh_secs": .int(0)
                    ])
                ])
            ]))
        case "sub.refresh":
            version += 1
            return ok(method, .object([
                "group": .string(params["group"]?.stringValue ?? "Asia"),
                "imported_count": .int(Int64(nodes.count)),
                "removed_count": .int(0),
                "skipped_count": .int(0),
                "total_nodes": .int(Int64(nodes.count)),
                "warnings": .array([]),
                "state_version": .int(Int64(version))
            ]))
        case "audit.list":
            return ok(method, .object([
                "state_version": .int(Int64(version)),
                "entries": .array([
                    .object([
                        "seq": .int(1),
                        "state_version": .int(1),
                        "timestamp_ms": .int(1_759_999_999_000),
                        "stage": .string("mode.set"),
                        "code": .string("OK"),
                        "elapsed_ms": .int(2),
                        "actor_id": .string("human:macos"),
                        "reason": .string("initial rule mode"),
                        "message_key": .string("ok"),
                        "params": .object([:])
                    ])
                ])
            ]))
        default:
            return ok(method, .object([:]))
        }
    }

    private func ok(_ method: String, _ facts: JSONValue) -> ResponseEnvelope {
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
