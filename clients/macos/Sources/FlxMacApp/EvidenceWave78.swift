// SPDX-License-Identifier: Apache-2.0

#if FLX_INCLUDE_EVIDENCE
import AppKit
import FlxClientCore
import Foundation
import SwiftUI

extension EvidenceScreenshotExporter {
    /// Renders all Wave 78 P0 2x Retina QA screenshots and runs a real live-window
    /// hot-language-switch benchmark (`zh-CN` -> `en` -> `ja` -> `zh-CN`), writing a
    /// machine-readable timing report to `<outputDir>/hot-switch-report.json`.
    static func renderWave78(to outputDir: URL) throws {
        try FileManager.default.createDirectory(at: outputDir, withIntermediateDirectories: true)

        // 1. Live single-window hot-switch test: zh-CN -> en -> ja -> zh-CN
        try renderLiveHotSwitchSequence(to: outputDir)

        // 2. AI & Models (Light & Dark) — 3-block locked blueprint with ready engines + empty state
        try renderSettingsWindow(
            filename: "ai-light.png",
            to: outputDir,
            theme: .light,
            locale: "zh-CN",
            section: .aiModels,
            configure: configureWave78ReadyBrains
        )
        try renderSettingsWindow(
            filename: "ai-dark.png",
            to: outputDir,
            theme: .dark,
            locale: "zh-CN",
            section: .aiModels,
            configure: configureWave78ReadyBrains
        )
        try renderSettingsWindow(
            filename: "ai-empty-light.png",
            to: outputDir,
            theme: .light,
            locale: "zh-CN",
            section: .aiModels
        )

        // 3. Simplified Settings -> General (zh-CN), Advanced (Light) & RTL Arabic General (Light)
        try renderSettingsWindow(
            filename: "settings-general-zh.png",
            to: outputDir,
            theme: .light,
            locale: "zh-CN",
            section: .general
        )
        try renderSettingsWindow(
            filename: "advanced-light.png",
            to: outputDir,
            theme: .light,
            locale: "zh-CN",
            section: .advanced
        )
        try renderSettingsWindow(
            filename: "settings-ar-rtl.png",
            to: outputDir,
            theme: .light,
            locale: "ar",
            section: .general
        )

        // 4. Live Connections (zero red-dot OK bug, humanized rule labels)
        try renderMainWindow(
            filename: "live-conns-light.png",
            to: outputDir,
            theme: .light,
            locale: "zh-CN",
            configure: configureWave78LiveConns
        )

        // 5. Nodes page (0px Splitter flush seam) & Mesh zero-device centered empty state & Rules clean initial state
        try renderMainWindow(
            filename: "nodes-splitter-light.png",
            to: outputDir,
            theme: .light,
            locale: "zh-CN",
            configure: configureWave78Nodes
        )
        try renderMainWindow(
            filename: "mesh-empty-light.png",
            to: outputDir,
            theme: .light,
            locale: "zh-CN",
            configure: configureWave78EmptyMesh
        )
        try renderMainWindow(
            filename: "rules-clean-light.png",
            to: outputDir,
            theme: .light,
            locale: "zh-CN",
            configure: EvidenceFixtures.configureRulesPage
        )
    }

    private static func renderLiveHotSwitchSequence(to outputDir: URL) throws {
        try autoreleasepool {
            let (vm, tc, ls) = EvidenceFixtures.makeBaseViewModel(theme: .light, locale: "zh-CN")
            EvidenceFixtures.configureHome(vm)
            vm.nodes = [
                OutboundNode(name: "www.v2nodes.com] ss-JP-01", protocolName: "vless", server: "jp-01.edge.internal", port: 443, group: "resourcemap.lol", lastRttMs: 28),
                OutboundNode(name: "www.v2nodes.com] ss-NL-1614", protocolName: "ss", server: "nl-1614.edge.internal", port: 443, group: "resourcemap.lol", lastRttMs: 42),
                OutboundNode(name: "direct", protocolName: "direct", server: "", port: 0)
            ]
            vm.latencyByNode = ["www.v2nodes.com] ss-JP-01": 28, "www.v2nodes.com] ss-NL-1614": 42]
            vm.meshPeers = []

            let targetAppearance = tc.resolvedTheme.nsAppearance
            let palette = FlxCraftPalette.resolve(tc.resolvedTheme)
            NSApp.appearance = targetAppearance

            let rootView = MainControlWindow(
                viewModel: vm,
                themeController: tc,
                localeStore: ls,
                autoStartPolling: false,
                attachWindowZeroFouc: false
            )
            .environment(\.controlActiveState, .key)
            .frame(width: 920, height: 620)

            let controller = NSHostingController(rootView: rootView)
            let window = ActiveOffscreenWindow(contentViewController: controller)
            window.styleMask = [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView]
            window.titlebarAppearsTransparent = true
            window.titleVisibility = .hidden
            window.appearance = targetAppearance
            window.backgroundColor = palette.stageNSColor
            window.isReleasedWhenClosed = false
            window.setContentSize(NSSize(width: 920, height: 620))
            window.setFrameOrigin(NSPoint(x: -16_000, y: -16_000))
            window.orderBack(nil)

            pumpRunLoop(seconds: 0.25)

            var transitions: [[String: Any]] = []
            let steps: [(code: String, file: String?)] = [
                ("zh-CN", "lang-zh.png"),
                ("en", "lang-en.png"),
                ("ja", "lang-ja.png"),
                ("zh-CN", nil)
            ]

            for step in steps {
                let t0 = DispatchTime.now().uptimeNanoseconds
                ls.setPreference(step.code)
                window.title = ls.ui("nav.home")
                window.layoutIfNeeded()
                let elapsedMs = Double(DispatchTime.now().uptimeNanoseconds - t0) / 1_000_000.0
                pumpRunLoop(seconds: 0.12)
                window.layoutIfNeeded()
                window.displayIfNeeded()

                transitions.append([
                    "target_code": step.code,
                    "canonical_code": ls.canonicalLanguageCode,
                    "active_code": ls.activeCanonicalLanguageCode,
                    "switch_ms": (elapsedMs * 1000.0).rounded() / 1000.0,
                    "nav_home": ls.ui("nav.home"),
                    "mode_title": ls.ui("home.mode_card_title"),
                    "system_label": ls.canonicalSelectorOptions.first?.label ?? ""
                ])

                if let filename = step.file,
                   let captureTarget = window.contentView?.superview ?? window.contentView {
                    let base = try captureViewAt2x(captureTarget, appearance: targetAppearance)
                    let flat = try flattenWindowCorners(base, isDark: false)
                    try EvidencePngEncoder.writeIndexedPNG(cgImage: flat, to: outputDir.appendingPathComponent(filename))
                }
            }

            window.orderOut(nil)
            window.close()

            let report: [String: Any] = ["transitions": transitions]
            if let jsonData = try? JSONSerialization.data(withJSONObject: report, options: [.prettyPrinted, .sortedKeys]) {
                try jsonData.write(to: outputDir.appendingPathComponent("hot-switch-report.json"))
            }
        }
    }

    private static func configureWave78ReadyBrains(_ vm: AppViewModel) {
        vm.brainState.config = SovereignBrainConfig(
            primaryEndpointId: "local-claude",
            endpoints: [
                BrainEndpointEntry(
                    id: "local-claude",
                    displayName: "Claude CLI",
                    kind: .localTool,
                    provider: "claudecode",
                    brandIconId: "claudecode",
                    installed: true,
                    loggedIn: true
                ),
                BrainEndpointEntry(
                    id: "local-codex",
                    displayName: "Codex",
                    kind: .localTool,
                    provider: "codex",
                    brandIconId: "codex",
                    installed: true,
                    loggedIn: true
                ),
                BrainEndpointEntry(
                    id: "local-gemini",
                    displayName: "Gemini CLI",
                    kind: .localTool,
                    provider: "geminicli",
                    brandIconId: "geminicli",
                    installed: true,
                    loggedIn: true
                ),
                BrainEndpointEntry(
                    id: "local-ollama",
                    displayName: "Ollama",
                    kind: .localTool,
                    provider: "ollama",
                    brandIconId: "ollama",
                    models: [
                        BrainModelEntry(id: "qwen2.5:14b", displayName: "Qwen 2.5 14B", capabilities: ["chat", "local"]),
                        BrainModelEntry(id: "llama3.3:8b", displayName: "Llama 3.3 8B", capabilities: ["chat", "local"]),
                        BrainModelEntry(id: "deepseek-r1:8b", displayName: "DeepSeek R1 8B", capabilities: ["chat", "local"])
                    ],
                    capabilities: ["local"],
                    installed: true,
                    loggedIn: true
                )
            ]
        )
        vm.brainState.addModelExpanded = false
        vm.brainState.exposeJsonExpanded = false
        vm.brainState.notifyChange()
    }

    private static func configureWave78LiveConns(_ vm: AppViewModel) {
        EvidenceFixtures.configureHome(vm)
        vm.connectionPhase = .connected
        vm.liveConnState.isSheetPresented = true
        vm.liveConnState.activeCount = 4
        vm.liveConnState.closedHistoryCount = 12
        vm.liveConnState.statusBanner = nil
        vm.liveConnState.isStatusBannerError = false
        vm.liveConnState.connections = [
            LiveConnRecord(id: "lc-1", network: "tcp", host: "api.github.com", port: 443, ruleType: "service_pack", rulePayload: "github", outbound: "日本 东京 01", state: .active, uploadBytes: 184 * 1024, downloadBytes: 4_820 * 1024, startedAtMs: 1_759_999_900_000, durationMs: 42_000),
            LiveConnRecord(id: "lc-2", network: "tcp", host: "generativelanguage.googleapis.com", port: 443, ruleType: "service_pack", rulePayload: "gemini", outbound: "美国 硅谷 01", state: .active, uploadBytes: 62 * 1024, downloadBytes: 1_940 * 1024, startedAtMs: 1_759_999_940_000, durationMs: 18_000),
            LiveConnRecord(id: "lc-3", network: "tcp", host: "cdn.jsdelivr.net", port: 443, ruleType: "default", rulePayload: "direct", outbound: "direct", state: .active, uploadBytes: 12 * 1024, downloadBytes: 860 * 1024, startedAtMs: 1_759_999_960_000, durationMs: 9_000),
            LiveConnRecord(id: "lc-4", network: "udp", host: "1.1.1.1", port: 443, ruleType: "rule", rulePayload: "dns", outbound: "香港 01 · 专线", state: .active, uploadBytes: 4 * 1024, downloadBytes: 18 * 1024, startedAtMs: 1_759_999_980_000, durationMs: 2_500)
        ]
    }

    private static func configureWave78Nodes(_ vm: AppViewModel) {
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
    }

    private static func configureWave78EmptyMesh(_ vm: AppViewModel) {
        vm.activePage = .devices
        vm.meshPeers = []
        vm.trustedPeers = []
        vm.pendingPairRequests = []
        vm.isPairSheetPresented = false
        vm.firewallDiagnosis = nil
    }
}
#endif
