// SPDX-License-Identifier: Apache-2.0

#if FLX_INCLUDE_EVIDENCE
import AppKit
import FlxClientCore
import Foundation
import SwiftUI

/// Wave 31B offscreen 2x Retina evidence fixtures and exporter:
/// - Multi-circle switcher in left device header + isolated family devices + VPN Share (light & dark)
/// - Edit & Create custom outbound group modal over Nodes page (light & dark)
/// - Single default circle progressive disclosure (switcher completely hidden, light & dark)
/// - Dark expanded sidebar showcase (24pt matte-obsidian-bg white Youkun Logo + neutral charcoal sparkline)
@MainActor
enum EvidenceWave31Fixtures {
    static func configureMultiCircle(_ vm: AppViewModel) {
        vm.activePage = .devices
        vm.liquidProbeTarget = ""
        vm.liquidStatus = sampleLiquidStatus(pairedCount: 3)
        let personalPeers = samplePersonalPeers()
        let familyPeers = sampleFamilyPeers()
        vm.meshPeers = personalPeers
        vm.wave3031.outboundGroups = sampleOutboundGroups()
        vm.wave3031.circles = [
            CircleItemView(
                circleId: "personal",
                displayName: "我的设备",
                subnetCidr: "100.64.1.0/24",
                dnsSuffix: "personal.flx",
                vpnShareMode: .disabled,
                peerCount: personalPeers.count
            ),
            CircleItemView(
                circleId: "family",
                displayName: "家人圈",
                subnetCidr: "100.64.2.0/24",
                dnsSuffix: "family.flx",
                vpnShareMode: .exitOnly,
                vpnShareTargetGroupId: "ai-line",
                peerCount: familyPeers.count
            )
        ]
        vm.wave3031.circlePeersByCircleId = [
            "personal": personalPeers,
            "family": familyPeers
        ]
        vm.wave3031.selectedCircleId = "family"
        vm.wave3031.vpnShareNoticeCircleId = "family"
    }

    static func configureSingleCircleHidden(_ vm: AppViewModel) {
        vm.activePage = .devices
        vm.liquidProbeTarget = ""
        let personalPeers = samplePersonalPeers()
        vm.liquidStatus = sampleLiquidStatus(pairedCount: personalPeers.count)
        vm.meshPeers = personalPeers
        vm.wave3031.circles = [
            CircleItemView(
                circleId: "personal",
                displayName: "我的设备",
                subnetCidr: "100.64.1.0/24",
                dnsSuffix: "personal.flx",
                vpnShareMode: .disabled,
                peerCount: personalPeers.count
            )
        ]
        vm.wave3031.circlePeersByCircleId = ["personal": personalPeers]
        vm.wave3031.selectedCircleId = "personal"
    }

    static func configureOutboundGroupSheet(_ vm: AppViewModel) {
        vm.activePage = .connect
        let groups = sampleOutboundGroups()
        vm.wave3031.outboundGroups = groups
        vm.wave3031.editingGroup = groups.first
        vm.wave3031.isGroupSheetPresented = true
    }

    static func configureOutboundGroupCreateSheet(_ vm: AppViewModel) {
        vm.activePage = .connect
        vm.wave3031.outboundGroups = sampleOutboundGroups()
        vm.wave3031.editingGroup = nil
        vm.wave3031.draftGroupNodeIds = []
        vm.wave3031.isGroupSheetPresented = true
    }

    static func configureDarkHomeExpanded(_ vm: AppViewModel) {
        EvidenceFixtures.configureHome(vm)
        vm.wave3031.outboundGroups = sampleOutboundGroups()
    }

    private static func sampleLiquidStatus(pairedCount: Int) -> LiquidStatusSnapshot {
        LiquidStatusSnapshot(
            localNodeId: "macbook-pro",
            shareEgress: .auto,
            pairedNodesCount: pairedCount,
            verifiedEgressCount: pairedCount,
            activeEdgesCount: pairedCount,
            activeRouteCacheCount: 4,
            activePinsCount: 0,
            hysteresisHolds: 0,
            routeSwitches: 0,
            endStateTruth: .verified
        )
    }

    private static func samplePersonalPeers() -> [MeshPeerRecord] {
        [
            MeshPeerRecord(
                identity: PublicPeerIdentity(
                    nodeId: "peer-1",
                    pubkeyHex: "8d4f92c1",
                    pubkeyFingerprint: "fp:8d4f92c1",
                    hostname: "Mac Studio 客厅",
                    virtualIp: "100.64.1.11"
                ),
                endpoints: [],
                linkTruth: .directVerified,
                lastRttMs: 12
            ),
            MeshPeerRecord(
                identity: PublicPeerIdentity(
                    nodeId: "peer-2",
                    pubkeyHex: "5b7e3a90",
                    pubkeyFingerprint: "fp:5b7e3a90",
                    hostname: "iPhone 16 Pro",
                    virtualIp: "100.64.1.27"
                ),
                endpoints: [],
                linkTruth: .relayedVerified,
                lastRttMs: 28
            )
        ]
    }

    private static func sampleFamilyPeers() -> [MeshPeerRecord] {
        [
            MeshPeerRecord(
                identity: PublicPeerIdentity(
                    nodeId: "fam-1",
                    pubkeyHex: "3c9a71e4",
                    pubkeyFingerprint: "fp:3c9a71e4",
                    hostname: "妈妈的 iPad Air",
                    virtualIp: "100.64.2.14"
                ),
                endpoints: [],
                linkTruth: .directVerified,
                lastRttMs: 16
            ),
            MeshPeerRecord(
                identity: PublicPeerIdentity(
                    nodeId: "fam-2",
                    pubkeyHex: "7e2b60d8",
                    pubkeyFingerprint: "fp:7e2b60d8",
                    hostname: "爸爸的 MacBook Air",
                    virtualIp: "100.64.2.19"
                ),
                endpoints: [],
                linkTruth: .relayedVerified,
                lastRttMs: 34
            ),
            MeshPeerRecord(
                identity: PublicPeerIdentity(
                    nodeId: "fam-3",
                    pubkeyHex: "91d4f0a2",
                    pubkeyFingerprint: "fp:91d4f0a2",
                    hostname: "客厅 Apple TV",
                    virtualIp: "100.64.2.25"
                ),
                endpoints: [],
                linkTruth: .directVerified,
                lastRttMs: 9
            )
        ]
    }

    private static func sampleOutboundGroups() -> [OutboundGroupView] {
        [
            OutboundGroupView(
                groupId: "ai-line",
                name: "AI 专线",
                enabled: true,
                nodeIds: ["美国 硅谷 01", "日本 东京 01"],
                strategy: .fastest,
                outagePolicy: .strictHold
            ),
            OutboundGroupView(
                groupId: "jp-media",
                name: "日韩媒体",
                enabled: true,
                nodeIds: ["日本 东京 01", "香港 01 · 专线"],
                strategy: .failover,
                outagePolicy: .strictHold
            )
        ]
    }
}

extension EvidenceScreenshotExporter {
    /// Clears auto-assigned first-responder focus/selection rings and ensures every `NSTextField`
    /// paints with a completely transparent background so zero opaque text-layer boxes appear.
    static func clearTextFieldChromeAndFocus(in window: NSWindow) {
        window.makeFirstResponder(nil)
        if let root = window.contentView?.superview ?? window.contentView {
            stripTextFieldBackgrounds(in: root)
        }
    }

    private static func stripTextFieldBackgrounds(in view: NSView) {
        if let tf = view as? NSTextField {
            tf.drawsBackground = false
            tf.backgroundColor = .clear
            tf.isBezeled = false
            tf.focusRingType = .none
        }
        for child in view.subviews {
            stripTextFieldBackgrounds(in: child)
        }
    }

    static func renderWave31(to outputDir: URL) throws {
        try FileManager.default.createDirectory(at: outputDir, withIntermediateDirectories: true)
        try renderMainWindow(
            filename: "w31-01-light-multi-circle.png",
            to: outputDir,
            theme: .light,
            locale: "zh-Hans",
            configure: EvidenceWave31Fixtures.configureMultiCircle
        )
        try renderMainWindow(
            filename: "w31-02-dark-multi-circle.png",
            to: outputDir,
            theme: .dark,
            locale: "zh-Hans",
            configure: EvidenceWave31Fixtures.configureMultiCircle
        )
        try renderMainWindow(
            filename: "w31-03-light-outbound-group-sheet.png",
            to: outputDir,
            theme: .light,
            locale: "zh-Hans",
            configure: EvidenceWave31Fixtures.configureOutboundGroupSheet
        )
        try renderMainWindow(
            filename: "w31-04-dark-outbound-group-sheet.png",
            to: outputDir,
            theme: .dark,
            locale: "zh-Hans",
            configure: EvidenceWave31Fixtures.configureOutboundGroupSheet
        )
        try renderMainWindow(
            filename: "w31-05-light-single-circle-hidden.png",
            to: outputDir,
            theme: .light,
            locale: "zh-Hans",
            configure: EvidenceWave31Fixtures.configureSingleCircleHidden
        )
        try renderMainWindow(
            filename: "w31-06-dark-single-circle-hidden.png",
            to: outputDir,
            theme: .dark,
            locale: "zh-Hans",
            configure: EvidenceWave31Fixtures.configureSingleCircleHidden
        )
        try renderMainWindow(
            filename: "w31-07-dark-home-expanded.png",
            to: outputDir,
            theme: .dark,
            locale: "zh-Hans",
            configure: EvidenceWave31Fixtures.configureDarkHomeExpanded
        )
        try renderMainWindow(
            filename: "w31-08-light-outbound-group-create.png",
            to: outputDir,
            theme: .light,
            locale: "zh-Hans",
            configure: EvidenceWave31Fixtures.configureOutboundGroupCreateSheet
        )
    }

    static func renderWave67(to outputDir: URL) throws {
        try FileManager.default.createDirectory(at: outputDir, withIntermediateDirectories: true)
        try renderMainWindow(
            filename: "home-light-2x.png",
            to: outputDir,
            theme: .light,
            locale: "zh-Hans",
            configure: EvidenceFixtures.configureHome
        )
        try renderMainWindow(
            filename: "home-dark-2x.png",
            to: outputDir,
            theme: .dark,
            locale: "zh-Hans",
            configure: EvidenceFixtures.configureHome
        )
    }

    static func renderSettingsWindow(
        filename: String,
        to outputDir: URL,
        theme: ThemePreference,
        locale: String = "zh-Hans",
        section: SettingsSection,
        configure: (AppViewModel) -> Void = { _ in }
    ) throws {
        try autoreleasepool {
            let (vm, tc, ls) = EvidenceFixtures.makeBaseViewModel(theme: theme, locale: locale)
            vm.status = StatusSnapshot(
                stateVersion: 14, mode: .rule, selectedOutbound: "auto:fastest",
                theme: theme, effectiveTheme: tc.resolvedTheme, locale: locale, activeLocale: ls.activeLocale,
                fakeIp: true, sniffing: true, killSwitch: true, nodeCount: vm.nodes.count,
                activeLeases: 0, activeIsolatedProxies: 0, mixedListen: "127.0.0.1:50528",
                sysproxyEnabled: true, lastRttMs: 28
            )
            vm.selectSettingsSection(section)
            configure(vm)

            let targetAppearance = tc.resolvedTheme.nsAppearance
            let palette = FlxCraftPalette.resolve(tc.resolvedTheme)
            NSApp.appearance = targetAppearance

            let rootView = SettingsWindowContent(
                viewModel: vm,
                themeController: tc,
                localeStore: ls,
                attachWindowZeroFouc: false
            )
            .environment(\.controlActiveState, .key)
            .frame(width: 780, height: 560)

            let controller = NSHostingController(rootView: rootView)
            let window = ActiveOffscreenWindow(contentViewController: controller)
            window.styleMask = [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView]
            window.titlebarAppearsTransparent = true
            window.titleVisibility = .hidden
            window.title = ls.ui("settings.title")
            window.appearance = targetAppearance
            window.backgroundColor = palette.stageNSColor
            window.isReleasedWhenClosed = false
            window.setContentSize(NSSize(width: 780, height: 560))
            window.setFrameOrigin(NSPoint(x: -16_000, y: -16_000))
            window.orderBack(nil)

            pumpRunLoop(seconds: 0.30)
            clearTextFieldChromeAndFocus(in: window)
            window.layoutIfNeeded()
            window.displayIfNeeded()

            guard let captureTarget = window.contentView?.superview ?? window.contentView else {
                window.close()
                throw makeError(1, "Missing Settings NSWindow view hierarchy for \(filename)")
            }
            let baseImage = try captureViewAt2x(captureTarget, appearance: targetAppearance)
            let finalImage = try flattenWindowCorners(baseImage, isDark: tc.resolvedTheme == .dark)
            window.orderOut(nil)
            window.close()
            try EvidencePngEncoder.writeIndexedPNG(cgImage: finalImage, to: outputDir.appendingPathComponent(filename))
        }
    }

    static func renderWave68(to outputDir: URL) throws {
        try FileManager.default.createDirectory(at: outputDir, withIntermediateDirectories: true)
        try renderMainWindow(filename: "home-light-2x.png", to: outputDir, theme: .light, locale: "zh-Hans", configure: EvidenceFixtures.configureHome)
        try renderSettingsWindow(filename: "settings-general-light-2x.png", to: outputDir, theme: .light, section: .general)
        try renderSettingsWindow(filename: "settings-general-dark-2x.png", to: outputDir, theme: .dark, section: .general)
        try renderSettingsWindow(filename: "settings-feedback-light-2x.png", to: outputDir, theme: .light, section: .feedback)
        try renderSettingsWindow(filename: "settings-advanced-light-2x.png", to: outputDir, theme: .light, section: .advanced)
        try renderSettingsWindow(filename: "settings-ai-light-2x.png", to: outputDir, theme: .light, section: .aiModels)
    }

    static func renderWave69(to outputDir: URL) throws {
        try FileManager.default.createDirectory(at: outputDir, withIntermediateDirectories: true)
        try renderMainWindow(filename: "home-light-2x.png", to: outputDir, theme: .light, locale: "zh-Hans", configure: EvidenceFixtures.configureHome)
        try renderMainWindow(filename: "home-dark-2x.png", to: outputDir, theme: .dark, locale: "zh-Hans", configure: EvidenceFixtures.configureHome)
        try renderSettingsWindow(filename: "settings-general-light-2x.png", to: outputDir, theme: .light, section: .general)
        try renderSettingsWindow(filename: "settings-general-dark-2x.png", to: outputDir, theme: .dark, section: .general)
        try renderSettingsWindow(filename: "settings-feedback-dark-2x.png", to: outputDir, theme: .dark, section: .feedback)
        try renderSettingsWindow(filename: "settings-advanced-dark-2x.png", to: outputDir, theme: .dark, section: .advanced)
    }
}
#endif
