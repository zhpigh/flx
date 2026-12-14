// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Page 2 (`Mesh` / 畅联): 3-column master-detail workbench matching mgo's Device view:
/// - Middle `240 pt` column: paired devices list + `+` pair action
/// - Right stage: selected device & Share Egress switch card + Free-Flow Optimal Path probe card
struct DevicesView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore
    @Binding var middleColumnWidth: CGFloat

    @State private var selectedPeerId: String?
    @State private var isAddHovered: Bool = false

    private var palette: FlxCraftPalette {
        FlxCraftPalette.resolve(themeController.resolvedTheme)
    }

    private var selectedPeer: MeshPeerRecord? {
        if let id = selectedPeerId, let match = viewModel.meshPeers.first(where: { $0.id == id }) {
            return match
        }
        return viewModel.meshPeers.first
    }

    private var shareEnabled: Bool {
        (viewModel.liquidStatus?.shareEgress ?? .auto) != .off
    }

    var body: some View {
        GeometryReader { geo in
            let metrics = ConnectLayoutMetrics.solve(
                detailWidth: Double(geo.size.width),
                requestedMiddleWidth: Double(middleColumnWidth),
                inspectorRequested: false
            )

            HStack(spacing: 0) {
                middleDeviceColumn
                    .frame(width: CGFloat(metrics.effectiveMiddleWidth))
                    .frame(maxHeight: .infinity)
                    .clipped()

                CraftResizableSplitDivider(
                    width: $middleColumnWidth,
                    minWidth: 220,
                    maxWidth: CGFloat(metrics.maxMiddleWidth),
                    palette: palette
                )

                ScrollView(.vertical, showsIndicators: false) {
                    VStack(alignment: .leading, spacing: 14) {
                        if let feedback = activeFeedbackMessage {
                            inlineFeedbackStrip(message: feedback)
                        }
                        topDeviceAndShareCard
                        DevicesPathProbeCard(
                            viewModel: viewModel,
                            selectedPeer: selectedPeer,
                            palette: palette,
                            localeStore: localeStore
                        )
                    }
                    .padding(20)
                }
                .clipped()
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(palette.stage)
            }
        }
    }

    private var activeFeedbackMessage: String? {
        if let err = viewModel.liquidError, !err.isEmpty { return err }
        if let msg = viewModel.bannerMessage, !msg.isEmpty { return msg }
        return nil
    }

    private func inlineFeedbackStrip(message: String) -> some View {
        HStack(spacing: 8) {
            CraftStatusDot(color: palette.statusRed, size: 6)
            Text(message)
                .font(.system(size: 12, weight: .medium))
                .foregroundStyle(palette.textPrimary)
                .lineLimit(1)
            Spacer(minLength: 6)
            Button {
                viewModel.liquidError = nil
                viewModel.bannerMessage = nil
                viewModel.isBannerError = false
            } label: {
                Image(systemName: "xmark")
                    .font(.system(size: 10, weight: .semibold))
                    .foregroundStyle(palette.textTertiary)
                    .frame(width: 20, height: 20)
            }
            .buttonStyle(.plain)
        }
        .padding(.horizontal, 14)
        .frame(height: 36)
        .craftElevatedCard(palette: palette, cornerRadius: 10)
    }

    // MARK: - Middle Paired Devices Column (240pt, mgo style)

    private var middleDeviceColumn: some View {
        VStack(spacing: 0) {
            HStack(spacing: 6) {
                Text(localeStore.ui("devices.paired_section"))
                    .font(.system(size: 12.5, weight: .medium))
                    .foregroundStyle(palette.textSecondary)

                Text("·")
                    .font(.system(size: 12.5, weight: .medium))
                    .foregroundStyle(palette.textTertiary)

                Text("\(viewModel.meshPeers.count)")
                    .font(.system(size: 12.5, weight: .semibold, design: .monospaced))
                    .foregroundStyle(viewModel.meshPeers.isEmpty ? palette.textTertiary : palette.statusGreen)

                Spacer()

                Button(action: openPairSheet) {
                    Image(systemName: "plus")
                        .font(.system(size: 13.5, weight: .medium))
                        .foregroundStyle(isAddHovered ? palette.textPrimary : palette.textSecondary)
                        .frame(width: 26, height: 26)
                        .background(
                            isAddHovered ? palette.rowHoverFill : .clear,
                            in: RoundedRectangle(cornerRadius: 6, style: .continuous)
                        )
                }
                .buttonStyle(.plain)
                .help(localeStore.ui("devices.pair_btn"))
                .onHover { isAddHovered = $0 }
            }
            .padding(.top, 16)
            .padding(.horizontal, 14)
            .padding(.bottom, 12)

            ScrollView(.vertical, showsIndicators: false) {
                if viewModel.meshPeers.isEmpty {
                    VStack(spacing: 6) {
                        Text(localeStore.ui("devices.empty_title"))
                            .font(.system(size: 12.5, weight: .medium))
                            .foregroundStyle(palette.textSecondary)
                        Text(localeStore.ui("devices.empty_hint"))
                            .font(.system(size: 11))
                            .foregroundStyle(palette.textTertiary)
                            .multilineTextAlignment(.center)
                    }
                    .frame(maxWidth: .infinity)
                    .padding(.horizontal, 16)
                    .padding(.vertical, 40)
                } else {
                    LazyVStack(spacing: 3) {
                        ForEach(viewModel.meshPeers) { peer in
                            deviceListRow(peer, isSelected: selectedPeer?.id == peer.id)
                        }
                    }
                    .padding(.horizontal, 8)
                }
            }
            .clipped()
        }
        .background(palette.listColumn)
    }

    private func deviceListRow(_ peer: MeshPeerRecord, isSelected: Bool) -> some View {
        let latDisplay: NodeLatencyDisplay = peer.lastRttMs.map { .measured(UInt64($0)) } ?? .untested
        return Button {
            selectedPeerId = peer.id
        } label: {
            HStack(alignment: .center, spacing: 10) {
                ZStack {
                    RoundedRectangle(cornerRadius: 7, style: .continuous)
                        .fill(palette.cardSurface)
                        .frame(width: 28, height: 28)
                        .overlay {
                            RoundedRectangle(cornerRadius: 7, style: .continuous)
                                .strokeBorder(palette.cardBorder, lineWidth: 0.5)
                        }
                    Image(systemName: deviceSymbol(for: peer.identity.hostname))
                        .font(.system(size: 13))
                        .foregroundStyle(palette.textSecondary)
                }

                VStack(alignment: .leading, spacing: 2) {
                    Text(peer.identity.hostname)
                        .font(.system(size: 13, weight: isSelected ? .semibold : .medium))
                        .foregroundStyle(palette.textPrimary)
                        .lineLimit(1)

                    HStack(spacing: 4) {
                        CraftStatusDot(color: peerStatusColor(peer.linkTruth), size: 5.5)
                        Text(peerStatusLabel(peer.linkTruth))
                            .font(.system(size: 11))
                            .foregroundStyle(palette.textSecondary)
                    }
                }

                Spacer(minLength: 4)

                Text(latencyText(for: latDisplay, localeStore: localeStore))
                    .font(.system(size: 11.5, design: .monospaced))
                    .foregroundStyle(craftLatencyColor(for: latDisplay, palette: palette))
                    .ltrTechnicalField()
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 8)
            .background(
                isSelected ? palette.rowSelectedFill : .clear,
                in: RoundedRectangle(cornerRadius: 8, style: .continuous)
            )
            .contentShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
        }
        .buttonStyle(.plain)
    }

    // MARK: - Right Stage Card 1: Selected Device & Share Egress

    private var topDeviceAndShareCard: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(alignment: .center, spacing: 10) {
                if let peer = selectedPeer {
                    let latDisplay: NodeLatencyDisplay = peer.lastRttMs.map { .measured(UInt64($0)) } ?? .untested
                    VStack(alignment: .leading, spacing: 4) {
                        HStack(spacing: 8) {
                            Text(peer.identity.hostname)
                                .font(.system(size: 20, weight: .semibold))
                                .tracking(-0.35)
                                .foregroundStyle(palette.textPrimary)
                            CraftStatusDot(color: peerStatusColor(peer.linkTruth), size: 6)
                        }

                        HStack(spacing: 8) {
                            Text(peerStatusLabel(peer.linkTruth))
                            Text("·").foregroundStyle(palette.textTertiary)
                            Text(latencyText(for: latDisplay, localeStore: localeStore))
                                .font(.system(size: 12, design: .monospaced))
                                .foregroundStyle(craftLatencyColor(for: latDisplay, palette: palette))
                                .ltrTechnicalField()
                        }
                        .font(.system(size: 12))
                        .foregroundStyle(palette.textSecondary)
                    }
                } else {
                    VStack(alignment: .leading, spacing: 4) {
                        Text(localeStore.ui("devices.title"))
                            .font(.system(size: 19, weight: .semibold))
                            .tracking(-0.3)
                            .foregroundStyle(palette.textPrimary)
                        Text(localeStore.ui("devices.empty_hint"))
                            .font(.system(size: 12))
                            .foregroundStyle(palette.textSecondary)
                    }
                }

                Spacer(minLength: 8)

                CraftBorderedButton(
                    title: localeStore.ui("devices.pair_btn"),
                    systemImage: "qrcode",
                    palette: palette,
                    action: openPairSheet
                )
            }

            Rectangle()
                .fill(palette.hairline)
                .frame(height: 0.5)

            HStack(alignment: .center, spacing: 12) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(localeStore.ui("devices.share_toggle"))
                        .font(.system(size: 13, weight: .medium))
                        .foregroundStyle(palette.textPrimary)
                    Text(localeStore.ui("devices.share_hint"))
                        .font(.system(size: 11.5))
                        .foregroundStyle(palette.textSecondary)
                }

                Spacer(minLength: 8)

                CraftToggleSwitch(
                    isOn: shareEnabled,
                    activeColor: palette.accent,
                    palette: palette,
                    disabled: viewModel.isUpdatingLiquidPolicy
                ) { next in
                    Task { await viewModel.setShareEgressPolicy(next ? .auto : .off) }
                }
                .help(localeStore.ui("help.share_egress"))
            }
        }
        .padding(16)
        .craftElevatedCard(palette: palette, cornerRadius: 12)
    }

    private func openPairSheet() {
        viewModel.isPairSheetPresented = true
        Task { await viewModel.createPairingCode() }
    }

    private func deviceSymbol(for hostname: String) -> String {
        let lower = hostname.lowercased()
        if lower.contains("iphone") || lower.contains("phone") { return "iphone" }
        if lower.contains("ipad") || lower.contains("tablet") { return "ipad" }
        if lower.contains("studio") || lower.contains("imac") || lower.contains("desktop") { return "desktopcomputer" }
        if lower.contains("router") { return "wifi.router" }
        return "laptopcomputer"
    }

    private func peerStatusColor(_ truth: MeshLinkTruth) -> Color {
        if truth.isVerified { return palette.statusGreen }
        if truth == .connecting || truth == .pendingVerify || truth == .degraded { return palette.statusAmber }
        return palette.textTertiary
    }

    private func peerStatusLabel(_ truth: MeshLinkTruth) -> String {
        if truth.isVerified { return localeStore.ui("devices.online") }
        if truth == .offline { return localeStore.ui("devices.offline") }
        return localeStore.ui("devices.connecting")
    }
}
