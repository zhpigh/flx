// SPDX-License-Identifier: Apache-2.0

import Foundation
import XCTest
@testable import FlxClientCore

final class SubscriptionGroupOrderingTests: XCTestCase {
    private func makeIsolatedDefaults() -> UserDefaults {
        let suite = "dev.flx.tests.sub-order.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defaults.removePersistentDomain(forName: suite)
        return defaults
    }

    @MainActor
    func testRefreshSubscriptionNeverJumpsGroupBelowManualOrOtherSubscriptions() async {
        let defaults = makeIsolatedDefaults()
        let transport = RefreshReorderMockTransport()
        let vm = AppViewModel(
            transport: transport,
            themeController: ThemeController(defaults: defaults),
            localeStore: GlobalLocaleStore(defaults: defaults, preferredLanguages: ["zh-Hans"]),
            toastAutoDismissSeconds: 0,
            nodeOverrideDefaults: defaults
        )
        vm.activePage = .connect
        await vm.refreshIfChanged(force: true)

        // Initial order: real subscriptions first, manual import always pinned last
        let before = vm.groupedUserNodes(defaultGroupTitle: vm.localeStore.ui("nodes.default_group"))
        XCTAssertEqual(before.map(\.rawGroup), ["resourcemap.lol", "eu-backup.net", ""])
        XCTAssertEqual(before.last?.title, "手动导入")
        XCTAssertEqual(
            defaults.stringArray(forKey: NodeOverrideStore.subscriptionGroupOrderKey),
            ["resourcemap.lol", "eu-backup.net"]
        )

        // Trigger sub.refresh on "resourcemap.lol": mock daemon deletes old nodes and appends
        // refreshed nodes at the tail AFTER manual nodes and AFTER eu-backup.net.
        await vm.refreshSingleSubscription(group: "resourcemap.lol")

        // Verify mock actually scrambled raw nodes array (manual first, refreshed sub last)
        XCTAssertEqual(vm.userNodes.first?.group, nil)
        XCTAssertEqual(vm.userNodes.last?.group, "resourcemap.lol")

        // Grouped display MUST have zero drift: resourcemap.lol stays #0, manual stays last!
        let after = vm.groupedUserNodes(defaultGroupTitle: vm.localeStore.ui("nodes.default_group"))
        XCTAssertEqual(after.map(\.rawGroup), ["resourcemap.lol", "eu-backup.net", ""])
        XCTAssertEqual(after[0].nodes.map(\.name), ["RM-HK-Refreshed"])
    }

    @MainActor
    func testDragReorderPersistsAcrossReloadAndSurvivesSubsequentRefresh() async {
        let defaults = makeIsolatedDefaults()
        let transport = RefreshReorderMockTransport()
        let vm = AppViewModel(
            transport: transport,
            themeController: ThemeController(defaults: defaults),
            localeStore: GlobalLocaleStore(defaults: defaults, preferredLanguages: ["zh-Hans"]),
            toastAutoDismissSeconds: 0,
            nodeOverrideDefaults: defaults
        )
        vm.activePage = .connect
        await vm.refreshIfChanged(force: true)

        // Drag "eu-backup.net" above "resourcemap.lol"
        XCTAssertTrue(vm.moveSubscriptionGroup("eu-backup.net", to: "resourcemap.lol"))
        XCTAssertEqual(
            defaults.stringArray(forKey: NodeOverrideStore.subscriptionGroupOrderKey),
            ["eu-backup.net", "resourcemap.lol"]
        )
        XCTAssertEqual(
            vm.groupedUserNodes(defaultGroupTitle: "手动导入").map(\.rawGroup),
            ["eu-backup.net", "resourcemap.lol", ""]
        )

        // Reject invalid drags involving manual group or identical target
        XCTAssertFalse(vm.moveSubscriptionGroup("", to: "resourcemap.lol"))
        XCTAssertFalse(vm.moveSubscriptionGroup("resourcemap.lol", to: ""))
        XCTAssertFalse(vm.moveSubscriptionGroup("eu-backup.net", to: "eu-backup.net"))

        // Fresh AppViewModel reading the same UserDefaults restores exact persisted order
        let reloaded = AppViewModel(
            transport: transport,
            themeController: ThemeController(defaults: defaults),
            localeStore: GlobalLocaleStore(defaults: defaults, preferredLanguages: ["zh-Hans"]),
            toastAutoDismissSeconds: 0,
            nodeOverrideDefaults: defaults
        )
        reloaded.activePage = .connect
        await reloaded.refreshIfChanged(force: true)

        XCTAssertEqual(reloaded.subscriptionGroupOrder, ["eu-backup.net", "resourcemap.lol"])
        XCTAssertEqual(
            reloaded.groupedUserNodes(defaultGroupTitle: "手动导入").map(\.rawGroup),
            ["eu-backup.net", "resourcemap.lol", ""]
        )

        // Refreshing the now-first group still preserves persisted custom drag order
        await reloaded.refreshSingleSubscription(group: "eu-backup.net")
        XCTAssertEqual(
            reloaded.groupedUserNodes(defaultGroupTitle: "手动导入").map(\.rawGroup),
            ["eu-backup.net", "resourcemap.lol", ""]
        )

        // Deleting a subscription prunes it from persisted order cleanly
        _ = await reloaded.removeSubscription(group: "eu-backup.net", removeNodes: true)
        XCTAssertEqual(
            defaults.stringArray(forKey: NodeOverrideStore.subscriptionGroupOrderKey),
            ["resourcemap.lol"]
        )
    }

    func testManualImportCopyAndNewContextMenuKeysAcrossAllSixLocales() {
        let locales = ["en", "zh-Hans", "zh-Hant", "ja", "de", "ar"]
        let newKeys = [
            "nodes.default_group",
            "nodes.ctx_test_group",
            "nodes.ctx_add_node",
            "nodes.ctx_set_default",
            "nodes.ctx_inspect",
            "nodes.group_actions_help",
            "subs.delete_menu",
            "subs.clear_manual_menu"
        ]
        for locale in locales {
            for key in newKeys {
                XCTAssertTrue(
                    UiCopyCatalog.hasDirectTranslation(key: key, locale: locale),
                    "Missing key '\(key)' in locale '\(locale)'"
                )
            }
        }
        XCTAssertEqual(UiCopyCatalog.translate(key: "nodes.default_group", chain: ["zh-Hans"]), "手动导入")
        XCTAssertEqual(UiCopyCatalog.translate(key: "nodes.default_group", chain: ["zh-Hant"]), "手動匯入")
        XCTAssertFalse(
            UiCopyCatalog.translate(key: "subs.clear_manual", chain: ["zh-Hans"]).contains("自建")
        )
    }
}

private final class RefreshReorderMockTransport: FlxRpcTransport, @unchecked Sendable {
    private let lock = NSLock()
    private var stateVersion: UInt64 = 1
    private var nodes: [OutboundNode] = [
        OutboundNode(name: "RM-HK-01", protocolName: "vless", server: "hk.rm.example", port: 443, group: "resourcemap.lol"),
        OutboundNode(name: "EU-DE-01", protocolName: "vless", server: "de.eu.example", port: 443, group: "eu-backup.net"),
        OutboundNode(name: "Manual-JP-01", protocolName: "hysteria2", server: "jp.manual.example", port: 443, group: nil),
        OutboundNode(name: "direct", protocolName: "direct", server: "", port: 0)
    ]
    private var subs: [SubscriptionMetaView] = [
        SubscriptionMetaView(group: "resourcemap.lol", urlHost: "resourcemap.lol", nodeCount: 1),
        SubscriptionMetaView(group: "eu-backup.net", urlHost: "eu-backup.net", nodeCount: 1)
    ]

    func call(method: String, params: JSONValue, locale: String?) async -> ResponseEnvelope {
        lock.withLock { handle(method: method, params: params) }
    }

    private func handle(method: String, params: JSONValue) -> ResponseEnvelope {
        switch method {
        case "status":
            let snap = StatusSnapshot(
                stateVersion: stateVersion, mode: .rule, selectedOutbound: "RM-HK-01",
                theme: .system, effectiveTheme: .light, locale: "zh-Hans", activeLocale: "zh-Hans",
                fakeIp: true, sniffing: true, killSwitch: true, nodeCount: nodes.count,
                activeLeases: 0, activeIsolatedProxies: 0, sysproxyEnabled: true
            )
            return ok(method, encode(snap))
        case "nodes.list":
            return ok(method, .object(["nodes": encode(nodes)]))
        case "sub.list":
            return ok(method, .object([
                "state_version": .int(Int64(stateVersion)),
                "count": .int(Int64(subs.count)),
                "subscriptions": encode(subs)
            ]))
        case "sub.refresh":
            let group = params["group"]?.stringValue ?? ""
            // Simulate daemon delete + append-at-end behavior, placing manual nodes first!
            let manualNodes = nodes.filter { !$0.isBuiltin && ($0.group ?? "").isEmpty }
            let otherSubNodes = nodes.filter { !$0.isBuiltin && !($0.group ?? "").isEmpty && $0.group != group }
            let builtins = nodes.filter(\.isBuiltin)
            let refreshedName = group == "resourcemap.lol" ? "RM-HK-Refreshed" : "EU-DE-Refreshed"
            let refreshed = OutboundNode(
                name: refreshedName,
                protocolName: "vless",
                server: "new.example",
                port: 443,
                group: group
            )
            nodes = manualNodes + otherSubNodes + [refreshed] + builtins
            stateVersion += 1
            let meta = subs.first { $0.group == group }
            return ok(method, .object([
                "group": .string(group),
                "imported_count": .int(1),
                "removed_count": .int(1),
                "skipped_count": .int(0),
                "total_nodes": .int(Int64(nodes.count)),
                "warnings": .array([]),
                "subscription": meta.map(encode) ?? .null,
                "state_version": .int(Int64(stateVersion))
            ]))
        case "sub.remove":
            let group = params["group"]?.stringValue ?? ""
            nodes.removeAll { !$0.isBuiltin && ($0.group ?? "") == group }
            subs.removeAll { $0.group == group }
            stateVersion += 1
            return ok(method, .object([
                "group": .string(group),
                "remove_nodes": .bool(true),
                "removed_subscription": .bool(!group.isEmpty),
                "removed_nodes_count": .int(1),
                "remaining_nodes_count": .int(Int64(nodes.count)),
                "selected_outbound": .string("direct"),
                "switched_outbound": .bool(false),
                "state_version": .int(Int64(stateVersion))
            ]))
        default:
            return ok(method, .object([:]))
        }
    }

    private func ok(_ method: String, _ facts: JSONValue) -> ResponseEnvelope {
        ResponseEnvelope(
            ok: true, code: .ok, stepId: method, retryable: false, facts: facts,
            activeLocale: "zh-Hans", direction: .ltr, messageKey: "status.connected",
            params: [:], message: "OK", nextAction: nil, diagnostic: nil
        )
    }

    private func encode<T: Encodable>(_ value: T) -> JSONValue {
        guard let data = try? JSONEncoder().encode(value),
              let json = try? JSONDecoder().decode(JSONValue.self, from: data) else {
            return .null
        }
        return json
    }
}
