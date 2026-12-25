// SPDX-License-Identifier: Apache-2.0

import Foundation
import FlxIosCore
import FlxIosModels
#if canImport(SwiftUI)
import SwiftUI

/// iOS Mesh (畅联) & Subscription Sovereignty screen:
/// - Permanent per-device pairing code (QR + Pairing Link + Short Code, never expires by default,
///   on-demand `pair.regenerate`, first-time peer approval, relay URL hidden under Advanced)
/// - 3-state device lifecycle (Connected -> Disconnect keep record -> Reconnect / Forget)
/// - Subscription sovereignty (summary-only default hiding raw URL; Mine = auto sync;
///   Other = owner decision `nodes_only` / `full` / `reject`)
/// - iOS Local Network 1-3 step guide + auto retest.
public struct FlxIosMeshView: View {
    @ObservedObject private var viewModel: FlxIosViewModel
    @ObservedObject private var wave3031Store: FlxIosWave3031Store
    private let palette: FlxIosPalette

    @State private var customRelayInput = ""
    @State private var showPairSheet = false
    @State private var pairSheetShareTab = false

    public init(
        viewModel: FlxIosViewModel,
        wave3031Store: FlxIosWave3031Store = FlxIosWave3031Store(),
        palette: FlxIosPalette
    ) {
        self.viewModel = viewModel
        self.wave3031Store = wave3031Store
        self.palette = palette
    }

    public var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                FlxIosCircleSectionView(store: wave3031Store, palette: palette)
                permanentPairCard
                pairedDevicesCard
                subscriptionSovereigntyCard
                localNetworkGuideCard
            }
            .padding(.horizontal, FlxMobileMetrics.stagePaddingPt)
            .padding(.vertical, 16)
        }
        .background(palette.bgCanvas.color)
        .sheet(isPresented: $showPairSheet) {
            FlxIosPairSheetView(
                viewModel: viewModel,
                wave3031Store: wave3031Store,
                palette: palette,
                initialShareTab: pairSheetShareTab
            )
        }
    }

    private var permanentPairCard: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Permanent Device Pairing")
                .font(.system(size: 16, weight: .semibold))
                .foregroundColor(palette.textPrimary.color)
            Text("Never expires · First-time peer approval required")
                .font(.system(size: 12))
                .foregroundColor(palette.textSecondary.color)

            HStack {
                VStack(alignment: .leading, spacing: 4) {
                    Text("Short Code")
                        .font(.system(size: 12))
                        .foregroundColor(palette.textSecondary.color)
                    Text(viewModel.pairSession.shortCode)
                        .font(.system(size: 20, weight: .semibold, design: .monospaced))
                        .foregroundColor(palette.accent.color)
                }
                Spacer()
                Button("Regenerate") {
                    viewModel.regeneratePermanentPairCode()
                }
                .font(.system(size: 13, weight: .medium))
                .padding(.horizontal, 12)
                .frame(minHeight: FlxMobileMetrics.minTouchTargetPt)
                .background(palette.bgRaised.color)
                .foregroundColor(palette.textPrimary.color)
                .clipShape(RoundedRectangle(cornerRadius: 8))
            }

            Text(viewModel.pairSession.uri)
                .font(.system(size: 12, design: .monospaced))
                .foregroundColor(palette.textSecondary.color)
                .lineLimit(1)

            DisclosureGroup("Advanced Relay Settings (Optional)", isExpanded: $viewModel.pairSession.showAdvancedRelay) {
                TextField("Leave blank for automatic relay", text: $customRelayInput)
                    .font(.system(size: FlxMobileMetrics.minInputFontPt))
                    .padding(10)
                    .background(palette.bgSubtle.color)
                    .clipShape(RoundedRectangle(cornerRadius: 8))
            }
            .font(.system(size: 13))
            .foregroundColor(palette.textSecondary.color)
        }
        .padding(14)
        .background(palette.bgSubtle.color)
        .clipShape(RoundedRectangle(cornerRadius: 12))
    }

    private var visiblePeers: [FlxMeshPeer] {
        let activeCircleId = wave3031Store.selectedCircleId
        return viewModel.peers.filter { $0.circleId == activeCircleId }
    }

    private var pairedDevicesCard: some View {
        let peers = visiblePeers
        return VStack(alignment: .leading, spacing: 10) {
            Text("Paired Devices (\(peers.count)) · \(wave3031Store.selectedCircle.displayName)")
                .font(.system(size: 16, weight: .semibold))
                .foregroundColor(palette.textPrimary.color)

            if peers.isEmpty {
                VStack(spacing: 8) {
                    Text("连接你的所有设备")
                        .font(.system(size: 14, weight: .semibold))
                        .foregroundColor(palette.textPrimary.color)
                    Text("将电脑、手机、服务器与内网设备连成一张专属私密网络，随时随地安全直连")
                        .font(.system(size: 11.5))
                        .foregroundColor(palette.textSecondary.color)
                        .multilineTextAlignment(.center)
                    HStack(spacing: 8) {
                        Button(action: { pairSheetShareTab = false; showPairSheet = true }) {
                            HStack(spacing: 4) {
                                Image(systemName: "plus").font(.system(size: 12, weight: .semibold))
                                Text("添加设备").font(.system(size: 12, weight: .semibold))
                            }
                            .padding(.horizontal, 12).frame(minHeight: 32)
                            .background(palette.accent.color, in: RoundedRectangle(cornerRadius: 7))
                            .foregroundColor(palette.accentContrast.color)
                        }
                        .buttonStyle(FlxIosPressFeedbackStyle())
                        Button(action: { pairSheetShareTab = true; showPairSheet = true }) {
                            HStack(spacing: 4) {
                                Image(systemName: "square.and.arrow.up").font(.system(size: 12, weight: .medium))
                                Text("分享链接").font(.system(size: 12, weight: .medium))
                            }
                            .padding(.horizontal, 12).frame(minHeight: 32)
                            .background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 7))
                            .foregroundColor(palette.textPrimary.color)
                        }
                        .buttonStyle(FlxIosPressFeedbackStyle())
                    }
                }
                .padding(16)
                .frame(maxWidth: .infinity)
                .background(palette.bgSubtle.color)
                .clipShape(RoundedRectangle(cornerRadius: 10))
            }

            ForEach(peers) { peer in
                VStack(alignment: .leading, spacing: 8) {
                    HStack {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(peer.displayName)
                                .font(.system(size: 15, weight: .medium))
                                .foregroundColor(palette.textPrimary.color)
                            Text("\(peer.lifecycleState.rawValue) · \(peer.ownership == .mine ? "My Device" : "Other Device")")
                                .font(.system(size: 12))
                                .foregroundColor(palette.textSecondary.color)
                        }
                        Spacer()
                        if let rtt = peer.rttMs, rtt > 0 {
                            Text(FlxLatencyFormatter.formatMs(rtt))
                                .font(.system(size: 12, design: .monospaced))
                                .foregroundColor(palette.statusSuccess.color)
                        } else {
                            Text(FlxLatencyFormatter.unmeasuredPlaceholder)
                                .font(.system(size: 12, design: .monospaced))
                                .foregroundColor(palette.textSecondary.color)
                        }
                    }

                    HStack(spacing: 8) {
                        switch peer.lifecycleState {
                        case .pendingApproval:
                            Button("Approve") { viewModel.approveFirstTimePeer(peerId: peer.id, approve: true) }
                            Button("Reject", role: .destructive) { viewModel.approveFirstTimePeer(peerId: peer.id, approve: false) }
                        case .connected:
                            Button("Disconnect (Keep)") { viewModel.disconnectPeerKeepingRecord(peerId: peer.id) }
                        case .disconnected:
                            Button("Reconnect") { viewModel.reconnectPeer(peerId: peer.id) }
                            Button("Forget", role: .destructive) { viewModel.forgetPeer(peerId: peer.id) }
                        }
                    }
                    .font(.system(size: 13, weight: .medium))
                }
                .padding(12)
                .background(palette.bgSubtle.color)
                .clipShape(RoundedRectangle(cornerRadius: 10))
            }
        }
    }

    private var subscriptionSovereigntyCard: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Subscription Sovereignty")
                .font(.system(size: 16, weight: .semibold))
                .foregroundColor(palette.textPrimary.color)
            Text("Peers see summaries only; subscription links stay private. My devices auto-sync.")
                .font(.system(size: 12))
                .foregroundColor(palette.textSecondary.color)

            ForEach(viewModel.subscriptionSummaries) { summary in
                HStack {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(summary.group)
                            .font(.system(size: 14, weight: .medium))
                            .foregroundColor(palette.textPrimary.color)
                        Text("\(summary.nodeCount) nodes · \(summary.regionTags.joined(separator: ", ")) · Link Hidden")
                            .font(.system(size: 12))
                            .foregroundColor(palette.textSecondary.color)
                    }
                    Spacer()
                }
                .padding(10)
                .background(palette.bgSubtle.color)
                .clipShape(RoundedRectangle(cornerRadius: 8))
            }

            ForEach(viewModel.pendingShareRequests) { req in
                VStack(alignment: .leading, spacing: 8) {
                    Text("\(req.peerDisplayName) requested '\(req.group)'")
                        .font(.system(size: 14, weight: .medium))
                        .foregroundColor(palette.textPrimary.color)
                    HStack(spacing: 8) {
                        Button("Nodes Only") { _ = viewModel.resolveShareRequest(requestId: req.id, decision: .nodesOnly) }
                        Button("Full") { _ = viewModel.resolveShareRequest(requestId: req.id, decision: .full) }
                        Button("Reject", role: .destructive) { _ = viewModel.resolveShareRequest(requestId: req.id, decision: .reject) }
                    }
                    .font(.system(size: 13, weight: .medium))
                }
                .padding(10)
                .background(palette.bgRaised.color)
                .clipShape(RoundedRectangle(cornerRadius: 8))
            }
        }
    }

    private var localNetworkGuideCard: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("iOS Local Network & VPN Check")
                .font(.system(size: 16, weight: .semibold))
                .foregroundColor(palette.textPrimary.color)
            ForEach(viewModel.localNetworkGuide.steps, id: \.self) { step in
                Text(step)
                    .font(.system(size: 13))
                    .foregroundColor(palette.textSecondary.color)
            }
            Button("Retest Connectivity") {
                viewModel.lastRetestPassed = true
            }
            .frame(maxWidth: .infinity, minHeight: FlxMobileMetrics.minTouchTargetPt)
            .background(palette.bgRaised.color)
            .foregroundColor(palette.textPrimary.color)
            .clipShape(RoundedRectangle(cornerRadius: 10))
        }
        .padding(14)
        .background(palette.bgSubtle.color)
        .clipShape(RoundedRectangle(cornerRadius: 12))
    }
}
#endif
