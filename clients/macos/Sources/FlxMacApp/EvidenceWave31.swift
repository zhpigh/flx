// SPDX-License-Identifier: Apache-2.0

#if FLX_INCLUDE_EVIDENCE
import FlxClientCore
import Foundation

/// Wave 31B offscreen 2x Retina evidence fixtures and exporter:
/// - Multi-circle switcher expanded + circle isolation hint + per-circle VPN Share (light & dark)
/// - Create / Edit custom outbound group modal over Nodes page (light & dark)
/// - Single default circle progressive disclosure (switcher completely hidden, light & dark)
/// - Dark expanded sidebar showcase (24pt matte-obsidian-bg white Youkun Logo + neutral charcoal sparkline)
@MainActor
enum EvidenceWave31Fixtures {
    static func configureMultiCircle(_ vm: AppViewModel) {
        vm.activePage = .devices
        vm.liquidStatus = sampleLiquidStatus()
        vm.meshPeers = samplePeers()
        vm.wave3031.outboundGroups = sampleOutboundGroups()
        vm.wave3031.circles = [
            CircleItemView(
                circleId: "personal",
                displayName: "我的设备",
                subnetCidr: "100.64.1.0/24",
                dnsSuffix: "personal.flx",
                vpnShareMode: .disabled,
                peerCount: 2
            ),
            CircleItemView(
                circleId: "family",
                displayName: "家人圈",
                subnetCidr: "100.64.2.0/24",
                dnsSuffix: "family.flx",
                vpnShareMode: .exitOnly,
                vpnShareTargetGroupId: "ai-line",
                peerCount: 2
            )
        ]
        vm.wave3031.selectedCircleId = "family"
        vm.wave3031.vpnShareNoticeCircleId = "family"
    }

    static func configureSingleCircleHidden(_ vm: AppViewModel) {
        vm.activePage = .devices
        vm.liquidStatus = sampleLiquidStatus()
        vm.meshPeers = samplePeers()
        vm.wave3031.circles = [
            CircleItemView(
                circleId: "personal",
                displayName: "我的设备",
                subnetCidr: "100.64.1.0/24",
                dnsSuffix: "personal.flx",
                vpnShareMode: .disabled,
                peerCount: 2
            )
        ]
        vm.wave3031.selectedCircleId = "personal"
    }

    static func configureOutboundGroupSheet(_ vm: AppViewModel) {
        vm.activePage = .connect
        let groups = sampleOutboundGroups()
        vm.wave3031.outboundGroups = groups
        vm.wave3031.editingGroup = groups.first
        vm.wave3031.isGroupSheetPresented = true
    }

    static func configureDarkHomeExpanded(_ vm: AppViewModel) {
        EvidenceFixtures.configureHome(vm)
        vm.wave3031.outboundGroups = sampleOutboundGroups()
        vm.wave3031.activeExits = ActiveExitSummaryView(
            activeGroupCount: 2,
            borrowedCircleCount: 1,
            ephemeralPoolActive: false,
            capsuleVisible: true,
            activeGroups: [
                ActiveExitGroupItem(
                    groupId: "ai-line",
                    name: "AI 专线",
                    strategy: .fastest,
                    outagePolicy: .strictHold,
                    poolSize: 2,
                    healthyCount: 2
                ),
                ActiveExitGroupItem(
                    groupId: "jp-media",
                    name: "日韩媒体",
                    strategy: .failover,
                    outagePolicy: .strictHold,
                    poolSize: 2,
                    healthyCount: 2
                )
            ],
            borrowedCircles: [
                BorrowedCircleItem(
                    circleId: "family",
                    displayName: "家人圈",
                    shareMode: "exit_only",
                    targetGroupId: "ai-line",
                    exposesSubscriptionSecrets: false
                )
            ]
        )
    }

    private static func sampleLiquidStatus() -> LiquidStatusSnapshot {
        LiquidStatusSnapshot(
            localNodeId: "macbook-pro",
            shareEgress: .auto,
            pairedNodesCount: 2,
            verifiedEgressCount: 2,
            activeEdgesCount: 2,
            activeRouteCacheCount: 4,
            activePinsCount: 0,
            hysteresisHolds: 0,
            routeSwitches: 0,
            endStateTruth: .verified
        )
    }

    private static func samplePeers() -> [MeshPeerRecord] {
        [
            MeshPeerRecord(
                identity: PublicPeerIdentity(
                    nodeId: "peer-1",
                    pubkeyHex: "8d4f92c1",
                    pubkeyFingerprint: "fp:8d4f92c1",
                    hostname: "Mac Studio 客厅",
                    virtualIp: "100.64.18.11"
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
                    virtualIp: "100.64.18.27"
                ),
                endpoints: [],
                linkTruth: .relayedVerified,
                lastRttMs: 28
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
    }
}
#endif
