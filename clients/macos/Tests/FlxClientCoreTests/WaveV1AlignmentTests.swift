// SPDX-License-Identifier: Apache-2.0

import Foundation
import XCTest
@testable import FlxClientCore

private actor V1AlignmentMockTransport: FlxRpcTransport {
    private(set) var calls: [(method: String, params: JSONValue)] = []
    var failSubFetch: Bool = false

    func setFailSubFetch(_ flag: Bool) { failSubFetch = flag }

    func call(method: String, params: JSONValue, locale: String?) async -> ResponseEnvelope {
        calls.append((method, params))
        if method == "sub.fetch" && failSubFetch {
            return ResponseEnvelope(
                ok: false, code: .internalError, stepId: method, retryable: true,
                facts: .object([:]), activeLocale: locale ?? "zh-Hans", direction: .ltr,
                messageKey: "err.sub_timeout", params: [:], message: "timeout",
                nextAction: nil, diagnostic: nil
            )
        }
        let facts: JSONValue
        switch method {
        case "ruleset.list":
            facts = .object([
                "rulesets": .array([
                    .object(["id": .string("rs-1"), "name": .string("AI 域名集"), "url": .string("https://rules.flx.dev/ai.mrs"), "rule_count": .int(128), "updated_at": .string("10分钟前")])
                ])
            ])
        case "backup.export":
            facts = .object(["exported": .bool(true), "path": params["path"] ?? .string("")])
        case "backup.import":
            facts = .object(["imported": .bool(true), "path": params["path"] ?? .string("")])
        case "sub.fetch":
            facts = .object(["imported_count": .int(3)])
        default:
            facts = .object([:])
        }
        return ResponseEnvelope(
            ok: true, code: .ok, stepId: method, retryable: false, facts: facts,
            activeLocale: locale ?? "zh-Hans", direction: .ltr, messageKey: "ok",
            params: [:], message: "ok", nextAction: nil, diagnostic: nil
        )
    }

    func lastCall(for method: String) -> JSONValue? {
        calls.last(where: { $0.method == method })?.params
    }
}

final class WaveV1AlignmentTests: XCTestCase {
    private func makeDefaults() -> UserDefaults {
        let suite = "dev.flx.tests.v1align.\(UUID().uuidString)"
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

    // 1. V1 Release Scope default + 3 primary nav items + 6 pushed Settings tabs
    @MainActor
    func testV1ReleaseScopeNavigationAndPushedSettings() {
        let vm = AppViewModel(transport: V1AlignmentMockTransport(), nodeOverrideDefaults: makeDefaults())
        XCTAssertEqual(vm.releaseScope, .v1)
        XCTAssertFalse(vm.releaseScope.showsBuiltinAi)
        XCTAssertFalse(vm.releaseScope.showsLiveConnections)
        XCTAssertFalse(vm.releaseScope.showsV2Devices)

        XCTAssertEqual(AppPage.sidebarPrimaryPages, [.home, .connect, .devices])
        XCTAssertEqual(vm.visibleSettingsSections, [.general, .openAccess, .permissions, .activityLog, .advanced, .about])
        XCTAssertEqual(vm.visibleSettingsSections.count, 6)

        // Pushing Settings keeps activePage untouched; requesting V2 .aiModels maps cleanly to .openAccess
        vm.openSettings(section: .aiModels)
        XCTAssertTrue(vm.v1State.isSettingsPushed)
        XCTAssertEqual(vm.activeSettingsSection, .openAccess)
        XCTAssertEqual(vm.activePage, .home)

        vm.closePushedSettings()
        XCTAssertFalse(vm.v1State.isSettingsPushed)
        XCTAssertFalse(vm.icebergState.isSettingsWindowPresented)

        // Unlocking V2 scope restores full V2 sections without code deletion
        vm.releaseScope = .v2
        XCTAssertTrue(vm.releaseScope.showsBuiltinAi)
        XCTAssertTrue(vm.releaseScope.showsLiveConnections)
        XCTAssertEqual(vm.visibleSettingsSections, SettingsSection.allCases)
    }

    // 2. Home Traffic Takeover (`系统代理 | 虚拟网卡`), first-run TUN permission banner & Overview/Topology toggle
    @MainActor
    func testHomeTakeoverModeTunPermissionBannerAndTopologyToggle() async {
        let transport = V1AlignmentMockTransport()
        let defaults = makeDefaults()
        let pc = FlxPermissionCenter(probe: { _ in .notEnabled }, defaults: defaults, openURL: { _ in true })
        pc.preflight()
        let vm = AppViewModel(transport: transport, nodeOverrideDefaults: defaults, permissionCenter: pc)
        vm.connectionPhase = .connected
        vm.isSysProxyEnabled = true
        vm.v1State.trafficTakeover = .virtualNic

        XCTAssertTrue(vm.shouldShowTunPermissionBanner, "Virtual NIC with missing permission must show first-run inline hairline banner")

        // Clicking 一键授权 grants & dismisses banner
        vm.grantVirtualNicPermissionFromBanner()
        XCTAssertFalse(vm.shouldShowTunPermissionBanner)
        XCTAssertTrue(pc.isAcknowledged(.networkTakeover))

        // Switching to 系统代理 fires config.set capture.tun_enabled=false
        await vm.setTrafficTakeoverMode(.systemProxy)
        XCTAssertEqual(vm.v1State.trafficTakeover, .systemProxy)
        let setParams = await transport.lastCall(for: "config.set")
        XCTAssertNotNil(setParams)

        // Toggle Home display mode Overview <-> Topology
        XCTAssertEqual(vm.v1State.homeDisplayMode, .overview)
        vm.v1State.homeDisplayMode = .topology
        XCTAssertEqual(vm.v1State.homeDisplayMode, .topology)
    }

    // 3. Proxy -> Nodes (dialer_proxy) + Subscriptions (fetch_via & user_agent + error retry)
    @MainActor
    func testProxyNodeDialerProxyAndSubFetchOptionsWithErrorRetry() async {
        let transport = V1AlignmentMockTransport()
        let vm = AppViewModel(transport: transport, nodeOverrideDefaults: makeDefaults())

        // Add/Edit Node modal with dialer_proxy
        vm.openNodeEditModal(editing: nil)
        XCTAssertTrue(vm.v1State.isNodeModalPresented)
        vm.v1State.nodeEditDraft.name = "日本落地 01"
        vm.v1State.nodeEditDraft.protocolName = "VLESS"
        vm.v1State.nodeEditDraft.server = "jp-exit.flx.dev"
        vm.v1State.nodeEditDraft.port = "443"
        vm.v1State.nodeEditDraft.dialerProxy = "香港中转 01"
        let nodeSaved = await vm.saveNodeEditModal()
        XCTAssertTrue(nodeSaved)
        XCTAssertFalse(vm.v1State.isNodeModalPresented)
        let nodeParams = await transport.lastCall(for: "nodes.upsert")
        XCTAssertEqual(nodeParams?["dialer_proxy"]?.stringValue, "香港中转 01")
        XCTAssertEqual(nodeParams?["protocol"]?.stringValue, "vless")

        // Subscription error -> inline retry state -> retry succeeds with fetch_via & user_agent
        await transport.setFailSubFetch(true)
        vm.openSubEditModal(editing: nil)
        vm.v1State.subEditDraft.name = "主力订阅"
        vm.v1State.subEditDraft.url = "https://sub.flx.dev/api/v1"
        vm.v1State.subEditDraft.fetchVia = .proxy
        vm.v1State.subEditDraft.userAgent = .clash
        let failedSave = await vm.saveSubEditModal()
        XCTAssertFalse(failedSave)
        XCTAssertNotNil(vm.v1State.subSyncErrorByGroup["主力订阅"])

        await transport.setFailSubFetch(false)
        let okSave = await vm.saveSubEditModal()
        XCTAssertTrue(okSave)
        XCTAssertNil(vm.v1State.subSyncErrorByGroup["主力订阅"])
        let subParams = await transport.lastCall(for: "sub.fetch")
        XCTAssertEqual(subParams?["fetch_via"]?.stringValue, "proxy")
        XCTAssertEqual(subParams?["user_agent"]?.stringValue, "clash")
    }

    // 4. Proxy -> Rules: Instant Domain Match Preview + Remote Rule-Sets CRUD + GeoSite Update
    @MainActor
    func testRulesInstantDomainMatchPreviewAndRuleSetsCrud() async {
        let transport = V1AlignmentMockTransport()
        let vm = AppViewModel(transport: transport, nodeOverrideDefaults: makeDefaults())
        vm.userRules = [
            UserRuleView(id: "r1", enabled: true, conditionType: "domain_suffix", conditionValue: "claude.ai", outbound: "JP-01", note: "AI 服务")
        ]

        // Non-domain text produces nil
        XCTAssertNil(vm.instantRuleMatchPreview(for: "hello"))
        // Domain query immediately matches rule
        let hit = vm.instantRuleMatchPreview(for: "api.claude.ai")
        XCTAssertNotNil(hit)
        XCTAssertEqual(hit?.matchedRuleName, "AI 服务")
        XCTAssertEqual(hit?.action, "proxy")
        XCTAssertFalse(hit?.isFallback ?? true)

        // Unmatched IPv4 hits fallback
        let ipHit = vm.instantRuleMatchPreview(for: "1.1.1.1")
        XCTAssertNotNil(ipHit)
        XCTAssertTrue(ipHit?.isFallback ?? false)

        // Remote Rule-Sets CRUD RPCs
        await vm.refreshRemoteRuleSets()
        XCTAssertEqual(vm.v1State.remoteRuleSets.count, 1)

        let added = await vm.upsertRemoteRuleSet(name: "公司内网", url: "https://rules.flx.dev/corp.mrs")
        XCTAssertTrue(added)
        XCTAssertEqual(vm.v1State.remoteRuleSets.count, 2)
        let upsertParams = await transport.lastCall(for: "ruleset.upsert")
        XCTAssertEqual(upsertParams?["name"]?.stringValue, "公司内网")

        if let firstId = vm.v1State.remoteRuleSets.first?.id {
            await vm.refreshRemoteRuleSet(id: firstId)
            let refParams = await transport.lastCall(for: "ruleset.refresh")
            XCTAssertEqual(refParams?["id"]?.stringValue, firstId)

            await vm.removeRemoteRuleSet(id: firstId)
            let rmParams = await transport.lastCall(for: "ruleset.remove")
            XCTAssertEqual(rmParams?["id"]?.stringValue, firstId)
            XCTAssertEqual(vm.v1State.remoteRuleSets.count, 1)
        }

        await vm.triggerGeoSiteUpdate()
        let geoParams = await transport.lastCall(for: "rules.geosite_update")
        XCTAssertNotNil(geoParams)
    }

    // 5. Mesh Self + Peer Device Edit (`allow_exit_node`, `subnet_routes`, `shields_up`)
    @MainActor
    func testMeshSelfAndPeerDeviceEditCallsDeviceUpdateAndSubnetSet() async {
        let transport = V1AlignmentMockTransport()
        let vm = AppViewModel(transport: transport, nodeOverrideDefaults: makeDefaults())

        vm.openMeshDeviceEditModal(selfDevice: true)
        XCTAssertTrue(vm.v1State.isDeviceEditSheetPresented)
        XCTAssertTrue(vm.v1State.deviceEditDraft.isSelf)
        vm.v1State.deviceEditDraft.name = "Studio Mac"
        vm.v1State.deviceEditDraft.allowExitNode = true
        vm.v1State.deviceEditDraft.subnetEnabled = true
        vm.v1State.deviceEditDraft.subnetRoutes = "192.168.1.0/24, 10.0.0.0/24"
        vm.v1State.deviceEditDraft.shieldsUp = true

        let saved = await vm.saveMeshDeviceEditModal()
        XCTAssertTrue(saved)
        XCTAssertFalse(vm.v1State.isDeviceEditSheetPresented)
        XCTAssertEqual(vm.v1State.selfDeviceName, "Studio Mac")
        XCTAssertTrue(vm.v1State.selfAllowExitNode)
        XCTAssertTrue(vm.v1State.selfShieldsUp)

        let devParams = await transport.lastCall(for: "mesh.device_update")
        XCTAssertEqual(devParams?["shields_up"]?.boolValue, true)
        XCTAssertEqual(devParams?["allow_exit_node"]?.boolValue, true)
        let subnetParams = await transport.lastCall(for: "mesh.subnet_set")
        XCTAssertEqual(subnetParams?["share_local_subnet"]?.boolValue, true)
    }

    // 6. Settings Open Access (exact 62 capabilities + ACL/config RPCs) & Advanced (Backup/Relay/Reset)
    @MainActor
    func testOpenAccess62CapabilitiesAndAdvancedBackupRelayRpcs() async {
        XCTAssertEqual(OpenAccessCatalog.capabilities.count, 62, "Open Access catalog must expose all 62 V1 capabilities")
        XCTAssertEqual(Set(OpenAccessCatalog.capabilities.map(\.id)).count, 62, "All 62 capability IDs must be unique")

        let transport = V1AlignmentMockTransport()
        let vm = AppViewModel(transport: transport, nodeOverrideDefaults: makeDefaults())

        vm.v1State.httpEnabled = true
        vm.v1State.httpPort = "19888"
        vm.v1State.httpLanCircles = ["personal"]
        vm.v1State.globalPerm = .readOnly
        await vm.syncOpenAccessConfig()
        let oaParams = await transport.lastCall(for: "open_access.set")
        XCTAssertEqual(oaParams?["http_enabled"]?.boolValue, true)
        XCTAssertEqual(oaParams?["http_port"]?.uint64Value, 19888)
        XCTAssertEqual(oaParams?["global_policy"]?.stringValue, "read_only")

        await vm.toggleOpenAccessCapability(id: "flx_sysproxy_set", enabled: true)
        let aclParams = await transport.lastCall(for: "open_access.acl_set")
        XCTAssertEqual(aclParams?["capability"]?.stringValue, "flx_sysproxy_set")
        XCTAssertEqual(aclParams?["enabled"]?.boolValue, true)

        await vm.saveCustomRelayServer("derp.flx.dev:443")
        let relayParams = await transport.lastCall(for: "mesh.relay_set")
        XCTAssertEqual(relayParams?["url"]?.stringValue, "derp.flx.dev:443")

        let exported = await vm.exportEncryptedBackup(to: "/tmp/test.flxbackup", passphrase: "secret")
        XCTAssertTrue(exported)
        let expParams = await transport.lastCall(for: "backup.export")
        XCTAssertEqual(expParams?["path"]?.stringValue, "/tmp/test.flxbackup")

        let imported = await vm.importEncryptedBackup(from: "/tmp/test.flxbackup", passphrase: "secret")
        XCTAssertTrue(imported)
        let impParams = await transport.lastCall(for: "backup.import")
        XCTAssertEqual(impParams?["path"]?.stringValue, "/tmp/test.flxbackup")
    }

    // 7. Static visual & pixel-fidelity audit: ZERO shadows on cards/switches/segmented controls, exact V1 tokens, zero-tab Feedback, Menubar V1
    func testV1VisualFidelityZeroShadowsAndViewStructureAudit() throws {
        let root = macosRoot()
        let paletteSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/FlxThemePalette+SwiftUI.swift"), encoding: .utf8)
        XCTAssertFalse(paletteSrc.contains(".shadow("), "FlxThemePalette+SwiftUI.swift must have ZERO card shadows")
        let componentsSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/CraftComponents.swift"), encoding: .utf8)
        XCTAssertTrue(componentsSrc.contains("1.0 / max(displayScale, 1.0)"), "Hairlines must scale to exact 1 physical pixel (1pt on 1x, 0.5pt on 2x Retina)")
        XCTAssertTrue(componentsSrc.contains("flxHairlineOpticalScale(") && componentsSrc.contains("displayScale < 1.5 ? 0.415 : 0.80"), "Hairlines must apply ultra-delicate optical-thinning alpha (0.415 on 1x, 0.80 on 2x)")
        XCTAssertTrue(componentsSrc.contains(".clipShape(shape)") && componentsSrc.contains(".strokeBorder(border, lineWidth: lw)"), "Surfaces must clipShape BEFORE strokeBorder overlay")
        let resizerSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/FlxSidebarResizer.swift"), encoding: .utf8)
        XCTAssertTrue(resizerSrc.contains("@Environment(\\.displayScale)") && resizerSrc.contains("flxHairlineOpticalScale(displayScale)"), "Sidebar resizer must use displayScale physical 1px + optical-thinning alpha")
        let actionIconsSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/FlxActionIcons.swift"), encoding: .utf8)
        XCTAssertFalse(actionIconsSrc.contains("st(1.8)") || actionIconsSrc.contains("st(2.0)"), "Vector action icons must stay refined (<= 1.5pt stroke)")
        let proxyWsSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/ProxyWorkspaceView.swift"), encoding: .utf8)
        XCTAssertFalse(proxyWsSrc.contains("rectangle.expand.vertical"), "Rules top-right capsule must strictly be 2-icon [probe | more] matching flx-design.html")
        XCTAssertTrue(proxyWsSrc.contains("primaryPlusButton(help: L(\"新增订阅或节点\")"), "Nodes top-right + button must directly open Add Subscription/Node modal")
        let ruleRowSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/V1ProxyRuleRowView.swift"), encoding: .utf8)
        XCTAssertTrue(ruleRowSrc.contains("V1WrapChipLayout"), "Expanded rule chips must wrap multi-line")

        let controlsSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/CraftControls.swift"), encoding: .utf8)
        XCTAssertFalse(controlsSrc.contains(".shadow("), "CraftControls.swift must have ZERO shadows on switches, segmented controls, and buttons")

        let menuSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/MenuBarPopoverView.swift"), encoding: .utf8)
        XCTAssertTrue(menuSrc.contains("接管方式"))
        XCTAssertTrue(menuSrc.contains("系统代理"))
        XCTAssertTrue(menuSrc.contains("虚拟网卡"))
        XCTAssertFalse(menuSrc.contains("totalActiveAiGovernanceCount"), "V1 Menubar must hide AI governance banner")
        XCTAssertFalse(menuSrc.contains("LiveConnections"), "V1 Menubar must hide Live Connections")

        let fbSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/FeedbackSheetView.swift"), encoding: .utf8)
        XCTAssertTrue(fbSrc.contains("说说遇到的问题，或任何建议与想法…"))
        XCTAssertTrue(fbSrc.contains("添加截图"))
        XCTAssertTrue(fbSrc.contains("联系方式（选填）"))
        XCTAssertTrue(fbSrc.contains("附带基础运行信息"))
        XCTAssertTrue(fbSrc.contains("交流群"))
        XCTAssertFalse(fbSrc.contains("FeedbackKind.allCases"), "Zero-tab Feedback modal must have zero category tabs")

        let homeHeroSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/HomeHeroControlCard.swift"), encoding: .utf8)
        XCTAssertTrue(homeHeroSrc.contains("接管经过系统代理的应用流量"))
        XCTAssertTrue(homeHeroSrc.contains("接管全部包括不遵循系统代理的应用流量"))
        XCTAssertTrue(homeHeroSrc.contains("代理模式"))
        XCTAssertTrue(homeHeroSrc.contains("出口范围"))
        XCTAssertTrue(homeHeroSrc.contains("节点策略"))
        XCTAssertTrue(homeHeroSrc.contains("当前出口节点"))
    }

    // 8. P0 500-node Proxy tab O(N) perf regression guard (< 50ms total for routable filter, grouping, labels, and search)
    @MainActor
    func testProxyNodes500NodesGroupingAndHumanizedLabelUnder50ms() {
        let vm = AppViewModel(transport: V1AlignmentMockTransport(), nodeOverrideDefaults: makeDefaults())
        let regions = ["香港", "新加坡", "日本 东京", "美国 硅谷", "台湾 台北", "英国 伦敦", "德国 法兰克福"]
        let protos = ["vless", "hysteria2", "anytls", "trojan", "wireguard"]
        var generated: [OutboundNode] = []
        generated.reserveCapacity(505)
        for i in 0..<500 {
            let grp = "主力订阅 \((i % 4) + 1)"
            let reg = regions[i % regions.count]
            let proto = protos[i % protos.count]
            generated.append(OutboundNode(
                name: "\(reg) \(String(format: "%03d", i + 1)) · 专线",
                protocolName: proto,
                server: "edge-\(i).flx.internal",
                port: 443,
                group: grp,
                lastRttMs: UInt64(18 + (i % 180))
            ))
        }
        generated.append(OutboundNode(name: "Traffic Reset: 29 Days Left", protocolName: "vless", server: "127.0.0.53", port: 443, group: "主力订阅 1", isInfoNode: true))
        generated.append(OutboundNode(name: "剩余流量：120 GB / 200 GB", protocolName: "vless", server: "127.0.0.1", port: 443, group: "主力订阅 2"))
        generated.append(OutboundNode(name: "direct", protocolName: "direct", server: "", port: 0))
        vm.nodes = generated

        let t0 = DispatchTime.now().uptimeNanoseconds
        let routable = vm.routableUserNodes
        XCTAssertEqual(routable.count, 500)
        _ = vm.effectiveDefaultExitNode
        var grouped: [String: [OutboundNode]] = [:]
        var matchedCount = 0
        for node in routable {
            grouped[node.group ?? "", default: []].append(node)
            let label = vm.humanizedNodeLabel(node)
            if label.lowercased().contains("新加坡") { matchedCount += 1 }
        }
        // Second pass (simulating SwiftUI body re-evaluation) must hit O(1) cache cleanly
        for node in routable {
            _ = vm.humanizedNodeLabel(node)
        }
        let elapsedMs = Double(DispatchTime.now().uptimeNanoseconds - t0) / 1_000_000.0
        XCTAssertEqual(grouped.count, 4)
        XCTAssertGreaterThan(matchedCount, 60)
        XCTAssertLessThan(elapsedMs, 50.0, "500-node routable filter + grouping + humanizedNodeLabel took \(elapsedMs) ms (>= 50ms)")

        // Verify cache invalidates immediately when nodes mutate
        vm.nodes.append(OutboundNode(name: "韩国 首尔 501", protocolName: "vless", server: "kr-501.flx.internal", port: 443, group: "主力订阅 1", lastRttMs: 35))
        XCTAssertEqual(vm.routableUserNodes.count, 501)
    }
}
