// SPDX-License-Identifier: Apache-2.0

#if FLX_INCLUDE_EVIDENCE
import FlxClientCore
import Foundation

extension EvidenceScreenshotExporter {
    /// Renders all Wave 3 V1 2x Retina Dark & Light QA screenshots across every major V1 screen:
    /// Home (Overview + Topology), Proxy (Nodes + Rules + Rule DB modal), Mesh (Device edit modal),
    /// Feedback (Zero-Tab modal), Settings (all 6 V1 tabs), and Menubar popover.
    static func renderV1(to outputDir: URL) throws {
        try FileManager.default.createDirectory(at: outputDir, withIntermediateDirectories: true)

        for (tag, theme) in [("dark", ThemePreference.dark), ("light", ThemePreference.light)] {
            try renderMainWindow(filename: "v1-01-home-overview-\(tag).png", to: outputDir, theme: theme, locale: "zh-Hans") { vm in
                EvidenceFixtures.configureHome(vm)
                vm.v1State.homeDisplayMode = .overview
                vm.v1State.trafficTakeover = .virtualNic
            }
            try renderMainWindow(filename: "v1-02-home-topology-\(tag).png", to: outputDir, theme: theme, locale: "zh-Hans") { vm in
                EvidenceFixtures.configureHome(vm)
                vm.v1State.homeDisplayMode = .topology
            }
            try renderMainWindow(filename: "v1-03-proxy-nodes-\(tag).png", to: outputDir, theme: theme, locale: "zh-Hans") { vm in
                EvidenceFixtures.configureLightConnect(vm)
                vm.activePage = .connect
                vm.v1State.proxySubTab = .subs
            }
            try renderMainWindow(filename: "v1-04-proxy-rules-\(tag).png", to: outputDir, theme: theme, locale: "zh-Hans") { vm in
                EvidenceFixtures.configureRulesPage(vm)
                vm.activePage = .connect
                vm.v1State.proxySubTab = .rules
                vm.v1State.ruleSearchQuery = ""
                vm.v1State.expandedRuleIds = ["rule-gemini"]
            }
            try renderMainWindow(filename: "v1-04b-proxy-rules-preview-\(tag).png", to: outputDir, theme: theme, locale: "zh-Hans") { vm in
                EvidenceFixtures.configureRulesPage(vm)
                vm.activePage = .connect
                vm.v1State.proxySubTab = .rules
                vm.v1State.ruleSearchQuery = "api.openai.com"
            }
            try renderMainWindow(filename: "v1-05-proxy-ruledb-modal-\(tag).png", to: outputDir, theme: theme, locale: "zh-Hans") { vm in
                EvidenceFixtures.configureRulesPage(vm)
                vm.activePage = .connect
                vm.v1State.proxySubTab = .rules
                vm.v1State.remoteRuleSets = [
                    RemoteRuleSetItem(id: "rs_1", name: "AI 常用域名", url: "https://rules.flx.dev/ai.mrs", format: "mrs", ruleCount: 184, updatedLabel: "10 分钟前"),
                    RemoteRuleSetItem(id: "rs_2", name: "广告拦截精简集", url: "https://rules.flx.dev/ads.yaml", format: "yaml", ruleCount: 4120, updatedLabel: "1 小时前")
                ]
                vm.v1State.isRuleDbSheetPresented = true
            }
            try renderMainWindow(filename: "v1-06a-mesh-list-\(tag).png", to: outputDir, theme: theme, locale: "zh-Hans") { vm in
                EvidenceFixtures.configureDevicesAndPairModal(vm)
                vm.isPairSheetPresented = false
            }
            try renderMainWindow(filename: "v1-06-mesh-device-modal-\(tag).png", to: outputDir, theme: theme, locale: "zh-Hans") { vm in
                EvidenceFixtures.configureDevicesAndPairModal(vm)
                vm.isPairSheetPresented = false
                vm.openMeshDeviceEditModal(selfDevice: true)
            }
            try renderMainWindow(filename: "v1-07-feedback-modal-\(tag).png", to: outputDir, theme: theme, locale: "zh-Hans") { vm in
                EvidenceFixtures.configureHome(vm)
                vm.wave3031.isFeedbackSheetPresented = true
            }
            let tabs: [(String, SettingsSection)] = [
                ("08a-settings-general", .general),
                ("08b-settings-open-access", .openAccess),
                ("08c-settings-permissions", .permissions),
                ("08d-settings-audit-logs", .activityLog),
                ("08e-settings-advanced", .advanced),
                ("08f-settings-about", .about)
            ]
            for (slug, section) in tabs {
                try renderMainWindow(filename: "v1-\(slug)-\(tag).png", to: outputDir, theme: theme, locale: "zh-Hans") { vm in
                    EvidenceFixtures.configureHome(vm)
                    vm.v1State.isSettingsPushed = true
                    vm.selectSettingsSection(section)
                    if section == .openAccess {
                        vm.v1State.httpEnabled = true
                        vm.v1State.httpLanCircles = ["personal"]
                    }
                    if section == .permissions {
                        vm.permissionCenter.updateProbe { kind in
                            switch kind {
                            case .networkTakeover, .localNetworkMesh, .launchAtLogin: return .enabled
                            case .camera, .notifications: return .notEnabled
                            }
                        }
                        vm.permissionCenter.preflight()
                    }
                }
            }
            try renderMainWindow(filename: "v1-08d-settings-audit-logs-populated-\(tag).png", to: outputDir, theme: theme, locale: "zh-Hans") { vm in
                EvidenceFixtures.configureHome(vm)
                vm.v1State.isSettingsPushed = true
                vm.selectSettingsSection(.activityLog)
                let baseTs: UInt64 = 1_766_592_000_000
                vm.icebergState.auditEntries = [
                    IcebergAuditEntry(
                        ts: baseTs + 3_420_000, id: "aud-1", app: "flx",
                        actorKind: .human, actorDetail: "本机操作", kind: "config", action: "mode.set",
                        summary: "切换代理分流模式为「规则分流」", risk: .R0, approval: "human",
                        before: .string("global"), after: .string("rule"),
                        status: .ok, latencyMs: 1.8, reversible: true, traceId: "tr-1", restoreTo: nil
                    ),
                    IcebergAuditEntry(
                        ts: baseTs + 2_180_000, id: "aud-2", app: "flx",
                        actorKind: .ai, actorDetail: "Claude Desktop (MCP)", kind: "ruleset", action: "ruleset.refresh",
                        summary: "刷新远程规则集「AI 常用域名」（184 条规则）", risk: .R1, approval: "policy",
                        before: .int(176), after: .int(184),
                        status: .ok, latencyMs: 42.0, reversible: true, traceId: "tr-2", restoreTo: nil
                    ),
                    IcebergAuditEntry(
                        ts: baseTs + 1_050_000, id: "aud-3", app: "flx",
                        actorKind: .system, actorDetail: "系统守护", kind: "tunnel", action: "utun.verify",
                        summary: "虚拟网卡路由变更通过防断网自检", risk: .R2, approval: "guard",
                        before: .string("system_proxy"), after: .string("virtual_nic"),
                        status: .ok, latencyMs: 14.5, reversible: false, traceId: "tr-3", restoreTo: nil
                    ),
                    IcebergAuditEntry(
                        ts: baseTs + 320_000, id: "aud-4", app: "flx",
                        actorKind: .ai, actorDetail: "Cursor (MCP)", kind: "config", action: "inbound.mixed_port",
                        summary: "修改本机监听端口为 8080 未确认，已自动回滚", risk: .R2, approval: "deadman_timeout",
                        before: .int(7890), after: .int(8080),
                        status: .rolledBack, latencyMs: 15_000.0, reversible: false, traceId: "tr-4", restoreTo: "aud-1"
                    )
                ]
            }
            try renderMenuBarPopover(filename: "v1-09-menubar-\(tag).png", to: outputDir, theme: theme)
            let nearbySamples: [DiscoveredNearbyDevice] = [
                DiscoveredNearbyDevice(nodeId: "n-1", deviceName: "PDYM20", osType: "android", pubkeyHex: "aa", pubkeyFingerprint: "sha256:9a12", sourceIp: "192.168.1.42", listenPort: 41642, trusted: true, discoverySource: "lan_multicast", sasCode: "482 917"),
                DiscoveredNearbyDevice(nodeId: "n-2", deviceName: "Mac mini Studio", osType: "macos", pubkeyHex: "bb", pubkeyFingerprint: "sha256:4c88", sourceIp: "192.168.1.18", listenPort: 41642, trusted: false, discoverySource: "lan_multicast", sasCode: "731 045")
            ]
            try renderMainWindow(filename: "v1-10-pair-add-\(tag).png", to: outputDir, theme: theme, locale: "zh-Hans") { vm in
                EvidenceFixtures.configureDevicesAndPairModal(vm)
                vm.pairSheetInitialJoinMode = true
                vm.v1State.nearbyState.nearbyDevices = nearbySamples
                vm.isPairSheetPresented = true
            }
            try renderMainWindow(filename: "v1-11-pair-share-\(tag).png", to: outputDir, theme: theme, locale: "zh-Hans") { vm in
                EvidenceFixtures.configureDevicesAndPairModal(vm)
                vm.pairSheetInitialJoinMode = false
                vm.v1State.nearbyState.nearbyDevices = nearbySamples
                vm.isPairSheetPresented = true
            }
        }
    }
}
#endif
