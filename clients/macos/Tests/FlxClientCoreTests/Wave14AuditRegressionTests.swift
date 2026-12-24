// SPDX-License-Identifier: Apache-2.0

import Foundation
import XCTest
@testable import FlxClientCore

/// Wave 14C P1 audit regression tests:
/// - P1-1: `LogSanitizer` redacts `flx://pair?...`, `wire_auth=...`, and JSON/quoted secrets
/// - P1-2: `NodeOverridePolicy` restores `globalPreferredMode` on active-node deletion,
///   external/`sub.refresh` outbound change, and `mode.set` failure (never polluting UserDefaults);
///   `setMasterSwitch(true)` and `selectFirstUserNodeIfDirect()` strictly skip `.ruleOnly` nodes.
final class Wave14AuditRegressionTests: XCTestCase {
    private func makeIsolatedDefaults() -> UserDefaults {
        let suite = "dev.flx.tests.w14c.audit.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defaults.removePersistentDomain(forName: suite)
        return defaults
    }

    func testLogSanitizerRedactsPairUriWireAuthAndQuotedJsonSecrets() {
        let pairLine = "pair created: flx://pair?relay=https%3A%2F%2Frelay.flx.example&token=PAIR_TOK_SECRET_99&pub=deadbeefcafebabe&exp=1760000300 done"
        let cleanedPair = LogSanitizer.sanitize(pairLine)
        XCTAssertTrue(cleanedPair.contains("flx://pair?[REDACTED]"), "Got: \(cleanedPair)")
        XCTAssertFalse(cleanedPair.contains("PAIR_TOK_SECRET_99"))
        XCTAssertFalse(cleanedPair.contains("deadbeefcafebabe"))
        XCTAssertFalse(cleanedPair.contains("relay.flx.example"))

        let wireAuth = LogSanitizer.sanitize("handshake wire_auth=wa_super_secret_42 status=ok")
        XCTAssertTrue(wireAuth.contains("wire_auth=[REDACTED]"), "Got: \(wireAuth)")
        XCTAssertFalse(wireAuth.contains("wa_super_secret_42"))

        let jsonLine = #"payload {"password":"my\"SecretPass","token": "tok_json_88", "secret": "s3cr3tVal", "wire_auth":"wa_json_77", "ok": true}"#
        let cleanedJson = LogSanitizer.sanitize(jsonLine)
        XCTAssertFalse(cleanedJson.contains("SecretPass"), "Got: \(cleanedJson)")
        XCTAssertFalse(cleanedJson.contains("tok_json_88"), "Got: \(cleanedJson)")
        XCTAssertFalse(cleanedJson.contains("s3cr3tVal"), "Got: \(cleanedJson)")
        XCTAssertFalse(cleanedJson.contains("wa_json_77"), "Got: \(cleanedJson)")
        XCTAssertTrue(cleanedJson.contains(#""password":"[REDACTED]""#), "Got: \(cleanedJson)")
        XCTAssertTrue(cleanedJson.contains(#""token": "[REDACTED]""#), "Got: \(cleanedJson)")
        XCTAssertTrue(cleanedJson.contains(#""secret": "[REDACTED]""#), "Got: \(cleanedJson)")
        XCTAssertTrue(cleanedJson.contains(#""wire_auth":"[REDACTED]""#), "Got: \(cleanedJson)")
    }

    @MainActor
    func testDeletingActiveForceGlobalNodeAndExternalOutboundChangeRestoreGlobalMode() async {
        let defaults = makeIsolatedDefaults()
        let transport = AuditP1MockTransport()
        let vm = AppViewModel(
            transport: transport,
            themeController: ThemeController(defaults: defaults),
            localeStore: GlobalLocaleStore(defaults: defaults, preferredLanguages: ["zh-Hans"]),
            nodeOverrideDefaults: defaults
        )

        await vm.refreshIfChanged(force: true)
        await vm.setNodeOverridePolicy(.forceGlobal, for: "US-01")
        await vm.selectNode("US-01")
        XCTAssertEqual(vm.status?.mode, .global)
        XCTAssertTrue(vm.isModeOverriddenByNode)
        XCTAssertEqual(vm.globalPreferredMode, .rule)
        XCTAssertEqual(NodeOverrideStore(defaults: defaults).loadGlobalPreferredMode(), .rule)

        // 1. Delete currently active `forceGlobal` node -> restores daemon to `.rule`, clears override, never pollutes UserDefaults
        await vm.removeNode(name: "US-01")
        XCTAssertEqual(vm.status?.mode, .rule)
        XCTAssertFalse(vm.isModeOverriddenByNode)
        XCTAssertEqual(vm.globalPreferredMode, .rule)
        XCTAssertEqual(NodeOverrideStore(defaults: defaults).loadGlobalPreferredMode(), .rule)

        // 2. Re-enter `forceGlobal` on SG-01, then simulate external / `sub.refresh` change to HK-01
        await vm.setNodeOverridePolicy(.forceGlobal, for: "SG-01")
        await vm.selectNode("SG-01")
        XCTAssertEqual(vm.status?.mode, .global)
        XCTAssertTrue(vm.isModeOverriddenByNode)

        transport.simulateExternalOutboundSwitch(to: "HK-01")
        await vm.refreshIfChanged()
        XCTAssertEqual(vm.status?.selectedOutbound, "HK-01")
        XCTAssertEqual(vm.status?.mode, .rule)
        XCTAssertFalse(vm.isModeOverriddenByNode)
        XCTAssertEqual(vm.globalPreferredMode, .rule)
        XCTAssertEqual(NodeOverrideStore(defaults: defaults).loadGlobalPreferredMode(), .rule)
    }

    @MainActor
    func testSetModeFailureNeverPollutesGlobalPreferredModeInUserDefaults() async {
        let defaults = makeIsolatedDefaults()
        let transport = AuditP1MockTransport()
        let vm = AppViewModel(
            transport: transport,
            themeController: ThemeController(defaults: defaults),
            localeStore: GlobalLocaleStore(defaults: defaults, preferredLanguages: ["zh-Hans"]),
            nodeOverrideDefaults: defaults
        )

        await vm.refreshIfChanged(force: true)
        await vm.setNodeOverridePolicy(.forceGlobal, for: "US-01")
        await vm.selectNode("US-01")
        XCTAssertEqual(vm.status?.mode, .global)
        XCTAssertTrue(vm.isModeOverriddenByNode)

        // Simulate `mode.set` failure when switching back to `.followGlobal` node `HK-01`
        transport.setFailModeSet(true)
        await vm.selectNode("HK-01")
        XCTAssertEqual(vm.status?.selectedOutbound, "HK-01")
        XCTAssertEqual(vm.status?.mode, .global)
        XCTAssertTrue(vm.isModeOverriddenByNode)
        XCTAssertEqual(vm.globalPreferredMode, .rule)
        XCTAssertEqual(NodeOverrideStore(defaults: defaults).loadGlobalPreferredMode(), .rule)

        // Once daemon recovers, next poll reconciles back to `.rule` automatically
        transport.setFailModeSet(false)
        transport.bumpVersion()
        await vm.refreshIfChanged()
        XCTAssertEqual(vm.status?.mode, .rule)
        XCTAssertFalse(vm.isModeOverriddenByNode)
        XCTAssertEqual(vm.globalPreferredMode, .rule)
        XCTAssertEqual(NodeOverrideStore(defaults: defaults).loadGlobalPreferredMode(), .rule)
    }

    @MainActor
    func testMasterSwitchAndAutoSelectAfterImportSkipRuleOnlyNodes() async {
        let defaults = makeIsolatedDefaults()
        let transport = AuditP1MockTransport(initialSelected: "direct", initialNodes: ["RuleOnly-01", "HK-01"])
        let vm = AppViewModel(
            transport: transport,
            themeController: ThemeController(defaults: defaults),
            localeStore: GlobalLocaleStore(defaults: defaults, preferredLanguages: ["zh-Hans"]),
            nodeOverrideDefaults: defaults
        )

        await vm.refreshIfChanged(force: true)
        await vm.setNodeOverridePolicy(.ruleOnly, for: "RuleOnly-01")
        XCTAssertEqual(vm.status?.selectedOutbound, "direct")

        // 1. setMasterSwitch(true) must skip `RuleOnly-01` and pick `HK-01`
        await vm.setMasterSwitch(true)
        XCTAssertEqual(vm.status?.selectedOutbound, "HK-01")
        XCTAssertNotEqual(vm.status?.selectedOutbound, "RuleOnly-01")

        // 2. When on `direct` and only `RuleOnly-01` exists, importing a node skips `RuleOnly-01` and picks eligible node
        transport.simulateExternalOutboundSwitch(to: "direct")
        await vm.refreshIfChanged(force: true)
        await vm.submitAddInput("vless://test@example.com:443#Imported")
        XCTAssertEqual(vm.status?.selectedOutbound, "HK-01")
        XCTAssertNotEqual(vm.status?.selectedOutbound, "RuleOnly-01")
    }
}

private final class AuditP1MockTransport: FlxRpcTransport, @unchecked Sendable {
    private let lock = NSLock()
    private var version: UInt64 = 1
    private var mode: RoutingMode = .rule
    private var selected: String
    private var nodes: [String]
    private var sysproxyEnabled = false
    private var failModeSet = false

    init(initialSelected: String = "HK-01", initialNodes: [String] = ["HK-01", "US-01", "SG-01"]) {
        self.selected = initialSelected
        self.nodes = initialNodes
    }

    func setFailModeSet(_ fail: Bool) {
        lock.lock(); defer { lock.unlock() }
        failModeSet = fail
    }

    func bumpVersion() {
        lock.lock(); defer { lock.unlock() }
        version += 1
    }

    func simulateExternalOutboundSwitch(to next: String) {
        lock.lock(); defer { lock.unlock() }
        selected = next
        version += 1
    }

    func call(method: String, params: JSONValue, locale: String?) async -> ResponseEnvelope {
        lock.withLock {
            dispatchSync(method: method, params: params)
        }
    }

    private func dispatchSync(method: String, params: JSONValue) -> ResponseEnvelope {
        switch method {
        case "status":
            return ok(method, .object([
                "state_version": .int(Int64(version)), "mode": .string(mode.rawValue),
                "selected_outbound": .string(selected), "theme": .string("system"),
                "effective_theme": .string("light"), "locale": .string("zh-Hans"),
                "active_locale": .string("zh-Hans"), "fake_ip": .bool(true),
                "sniffing": .bool(true), "kill_switch": .bool(true),
                "node_count": .int(Int64(nodes.count)), "active_leases": .int(0),
                "active_isolated_proxies": .int(0), "sysproxy_enabled": .bool(sysproxyEnabled)
            ]))
        case "nodes.list":
            return ok(method, .object([
                "nodes": .array(nodes.map { name in
                    .object(["name": .string(name), "protocol": .string("anytls"), "server": .string("e.flx.example"), "port": .int(443), "group": .string("Asia")])
                })
            ]))
        case "node.select":
            if let next = params["outbound"]?.stringValue, nodes.contains(next) || next == "direct" {
                selected = next; version += 1
            }
            return ok(method, .object(["state_version": .int(Int64(version)), "committed": .bool(true)]))
        case "mode.set":
            if failModeSet {
                return ResponseEnvelope(ok: false, code: .internalError, stepId: method, retryable: true, facts: .object([:]), activeLocale: "zh-Hans", direction: .ltr, messageKey: "err.internal", params: [:], message: "mode.set failed", nextAction: nil, diagnostic: "simulated")
            }
            if let raw = params["mode"]?.stringValue, let next = RoutingMode(rawValue: raw) {
                mode = next; version += 1
            }
            return ok(method, .object(["state_version": .int(Int64(version)), "committed": .bool(true)]))
        case "nodes.remove":
            if let name = params["name"]?.stringValue {
                nodes.removeAll { $0 == name }
                if selected == name { selected = nodes.first ?? "direct" }
                version += 1
            }
            return ok(method, .object(["state_version": .int(Int64(version)), "removed": .bool(true)]))
        case "sysproxy.apply":
            sysproxyEnabled = params["enable"]?.boolValue ?? false
            version += 1
            return ok(method, .object(["state_version": .int(Int64(version)), "sysproxy_enabled": .bool(sysproxyEnabled), "active_services": .array([]), "snapshot_exists": .bool(true), "dry_run": .bool(true)]))
        case "nodes.import":
            version += 1
            return ok(method, .object(["state_version": .int(Int64(version)), "format": .string("uri"), "imported": .int(1), "names": .array([.string("Imported")]), "rules_imported": .int(0), "proxy_groups_imported": .int(0), "legacy_warnings": .array([])]))
        default:
            return ok(method, .object([:]))
        }
    }

    private func ok(_ method: String, _ facts: JSONValue) -> ResponseEnvelope {
        ResponseEnvelope(ok: true, code: .ok, stepId: method, retryable: false, facts: facts, activeLocale: "zh-Hans", direction: .ltr, messageKey: "ok", params: [:], message: "OK", nextAction: nil, diagnostic: nil)
    }
}
