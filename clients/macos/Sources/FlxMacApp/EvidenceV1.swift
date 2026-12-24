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
                vm.v1State.ruleSearchQuery = "api.claude.ai"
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
                }
            }
            try renderMenuBarPopover(filename: "v1-09-menubar-\(tag).png", to: outputDir, theme: theme)
        }
    }
}
#endif
