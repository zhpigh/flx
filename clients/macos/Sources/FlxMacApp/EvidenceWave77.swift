// SPDX-License-Identifier: Apache-2.0

#if FLX_INCLUDE_EVIDENCE
import FlxClientCore
import Foundation

extension EvidenceScreenshotExporter {
    /// Renders all Wave 77 2x Retina QA screenshots:
    /// - `home-light-2x.png`, `home-dark-2x.png`, `nodes-light-2x.png`
    /// - Full 6-page suite (`page-01-home.png` .. `page-06-settings.png`)
    /// - Settings key subpages (`page-06a` .. `page-06d`)
    static func renderWave77(to outputDir: URL) throws {
        try FileManager.default.createDirectory(at: outputDir, withIntermediateDirectories: true)

        try renderMainWindow(filename: "home-light-2x.png", to: outputDir, theme: .light, locale: "zh-Hans", configure: EvidenceFixtures.configureHome)
        try renderMainWindow(filename: "home-dark-2x.png", to: outputDir, theme: .dark, locale: "zh-Hans", configure: EvidenceFixtures.configureHome)
        try renderMainWindow(filename: "nodes-light-2x.png", to: outputDir, theme: .light, locale: "zh-Hans", configure: configureWave77Nodes)

        try renderMainWindow(filename: "page-01-home.png", to: outputDir, theme: .light, locale: "zh-Hans", configure: EvidenceFixtures.configureHome)
        try renderMainWindow(filename: "page-02-nodes.png", to: outputDir, theme: .light, locale: "zh-Hans", configure: configureWave77Nodes)
        try renderMainWindow(filename: "page-03-rules.png", to: outputDir, theme: .light, locale: "zh-Hans", configure: EvidenceFixtures.configureRulesPage)
        try renderMainWindow(filename: "page-04-mesh.png", to: outputDir, theme: .light, locale: "zh-Hans", configure: configureWave77Mesh)
        try renderMainWindow(filename: "page-05-live-conns.png", to: outputDir, theme: .light, locale: "zh-Hans", configure: configureWave77LiveConns)

        try renderSettingsWindow(filename: "page-06-settings.png", to: outputDir, theme: .light, section: .general)
        try renderSettingsWindow(filename: "page-06a-settings-general.png", to: outputDir, theme: .light, section: .general)
        try renderSettingsWindow(filename: "page-06b-settings-ai.png", to: outputDir, theme: .light, section: .aiModels)
        try renderSettingsWindow(filename: "page-06c-settings-feedback.png", to: outputDir, theme: .light, section: .feedback)
        try renderSettingsWindow(filename: "page-06d-settings-advanced.png", to: outputDir, theme: .light, section: .advanced)
    }

    private static func configureWave77Nodes(_ vm: AppViewModel) {
        vm.activePage = .connect
        vm.subscriptions = [
            SubscriptionMetaView(
                group: "resourcemap.lol",
                urlHost: "resourcemap.lol",
                nodeCount: 5,
                uploadBytes: 1_200_000_000,
                downloadBytes: 5_120_000_000,
                totalBytes: 200 * 1024 * 1024 * 1024,
                expireUnixSecs: 1_804_032_000
            )
        ]
        vm.nodes = [
            OutboundNode(name: "www.v2nodes.com] ss-NL-1614", protocolName: "shadowsocks", server: "nl-1614.edge.internal", port: 443, group: "resourcemap.lol", lastRttMs: 42),
            OutboundNode(name: "[www.v2nodes.com] ss-NL-1564", protocolName: "shadowsocks", server: "nl-1564.edge.internal", port: 443, group: "resourcemap.lol", lastRttMs: 68),
            OutboundNode(name: "日本 东京 01", protocolName: "vless", server: "jp-01.edge.internal", port: 443, group: "resourcemap.lol", lastRttMs: 28),
            OutboundNode(name: "\u{1F3F3}\u{FE0F}[www.v2nodes.com] ss- #6", protocolName: "shadowsocks", server: "opt-6.edge.internal", port: 443, group: "resourcemap.lol"),
            OutboundNode(name: "英国 伦敦 02", protocolName: "hysteria2", server: "uk-02.edge.internal", port: 443, group: "resourcemap.lol"),
            OutboundNode(name: "Traffic Reset: 31 Days Left", protocolName: "vless", server: "127.0.0.53", port: 443, group: "resourcemap.lol", isInfoNode: true),
            OutboundNode(name: "direct", protocolName: "direct", server: "", port: 0)
        ]
        vm.latencyByNode = [
            "日本 东京 01": 28,
            "www.v2nodes.com] ss-NL-1614": 42,
            "[www.v2nodes.com] ss-NL-1564": 68
        ]
        vm.latencyFailedNodes = ["英国 伦敦 02"]
        vm.inspectedNodeName = nil
        vm.status = StatusSnapshot(
            stateVersion: 16,
            mode: .rule,
            selectedOutbound: "auto:fastest",
            theme: .light,
            effectiveTheme: .light,
            locale: "zh-Hans",
            activeLocale: "zh-Hans",
            fakeIp: true,
            sniffing: true,
            killSwitch: true,
            nodeCount: vm.nodes.count,
            activeLeases: 0,
            activeIsolatedProxies: 0,
            mixedListen: "127.0.0.1:50528",
            sysproxyEnabled: true,
            lastRttMs: 28
        )
    }

    private static func configureWave77Mesh(_ vm: AppViewModel) {
        EvidenceFixtures.configureDevicesAndPairModal(vm)
        vm.isPairSheetPresented = false
    }

    private static func configureWave77LiveConns(_ vm: AppViewModel) {
        EvidenceFixtures.configureHome(vm)
        vm.connectionPhase = .offline
        vm.liveConnState.isSheetPresented = true
        vm.liveConnState.activeCount = 4
        vm.liveConnState.closedHistoryCount = 12
        vm.liveConnState.statusBanner = nil
        vm.liveConnState.connections = [
            LiveConnRecord(id: "lc-1", network: "tcp", host: "api.github.com", port: 443, ruleType: "service_pack", rulePayload: "github", outbound: "日本 东京 01", state: .active, uploadBytes: 184 * 1024, downloadBytes: 4_820 * 1024, startedAtMs: 1_759_999_900_000, durationMs: 42_000),
            LiveConnRecord(id: "lc-2", network: "tcp", host: "generativelanguage.googleapis.com", port: 443, ruleType: "service_pack", rulePayload: "gemini", outbound: "美国 硅谷 01", state: .active, uploadBytes: 62 * 1024, downloadBytes: 1_940 * 1024, startedAtMs: 1_759_999_940_000, durationMs: 18_000),
            LiveConnRecord(id: "lc-3", network: "tcp", host: "cdn.jsdelivr.net", port: 443, ruleType: "default", rulePayload: "direct", outbound: "direct", state: .active, uploadBytes: 12 * 1024, downloadBytes: 860 * 1024, startedAtMs: 1_759_999_960_000, durationMs: 9_000),
            LiveConnRecord(id: "lc-4", network: "udp", host: "1.1.1.1", port: 443, ruleType: "rule", rulePayload: "dns", outbound: "香港 01 · 专线", state: .active, uploadBytes: 4 * 1024, downloadBytes: 18 * 1024, startedAtMs: 1_759_999_980_000, durationMs: 2_500)
        ]
        vm.connectionPhase = .connected
    }
}
#endif
