// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Page 2: My Devices (自由畅联)
/// - Header with primary `Pair New Device` button opening clean QR modal
/// - Single plain toggle: allow other devices to browse through this Mac (`liquid.policy`)
/// - Clean paired device list (name, online dot, latency) or 1-sentence human onboarding guide
struct DevicesView: View {
    @Environment(\.flxIsStaticSnapshot) private var isStaticSnapshot
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var localeStore: GlobalLocaleStore
    let palette: FlxThemePalette

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            headerBar
            shareToggleCard

            if viewModel.meshPeers.isEmpty {
                emptyDevicesCard
            } else if isStaticSnapshot {
                devicesListCard
                Spacer(minLength: 0)
            } else {
                ScrollView {
                    devicesListCard
                }
            }
        }
        .padding(.horizontal, 20)
        .padding(.top, 18)
        .padding(.bottom, 16)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }

    private var headerBar: some View {
        HStack(spacing: 12) {
            Text(localeStore.ui("devices.title"))
                .font(.system(size: 20, weight: .semibold))
                .foregroundStyle(palette.textPrimary.swiftUIColor)

            Spacer()

            Button {
                viewModel.isPairSheetPresented = true
                Task { await viewModel.createPairingCode() }
            } label: {
                HStack(spacing: 6) {
                    Image(systemName: "qrcode")
                        .font(.system(size: 12.5, weight: .semibold))
                    Text(localeStore.ui("devices.pair_btn"))
                        .font(.system(size: 13, weight: .semibold))
                }
                .foregroundStyle(palette.accentContrast.swiftUIColor)
                .padding(.horizontal, 14)
                .frame(height: 34)
                .background(
                    RoundedRectangle(cornerRadius: 8)
                        .fill(palette.accent.swiftUIColor)
                )
            }
            .buttonStyle(.plain)
        }
    }

    private var shareToggleCard: some View {
        let isSharing = (viewModel.liquidStatus?.shareEgress ?? .auto) != .off
        return HStack(spacing: 14) {
            VStack(alignment: .leading, spacing: 3) {
                Text(localeStore.ui("devices.share_toggle"))
                    .font(.system(size: 13.5, weight: .medium))
                    .foregroundStyle(palette.textPrimary.swiftUIColor)
                Text(localeStore.ui("devices.share_hint"))
                    .font(.system(size: 12))
                    .foregroundStyle(palette.textMuted.swiftUIColor)
            }

            Spacer(minLength: 8)

            MacSwitchToggle(
                isOn: isSharing,
                palette: palette,
                isDisabled: viewModel.isUpdatingLiquidPolicy
            ) { next in
                Task { await viewModel.setShareEgressPolicy(next ? .auto : .off) }
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 13)
        .background(
            RoundedRectangle(cornerRadius: 12)
                .fill(palette.bgElevated.swiftUIColor)
        )
        .overlay(
            RoundedRectangle(cornerRadius: 12)
                .strokeBorder(palette.borderHairline.swiftUIColor, lineWidth: 1)
        )
    }

    private var devicesListCard: some View {
        VStack(spacing: 0) {
            ForEach(Array(viewModel.meshPeers.enumerated()), id: \.element.id) { idx, peer in
                deviceRow(peer)
                if idx < viewModel.meshPeers.count - 1 {
                    Rectangle()
                        .fill(palette.borderHairline.swiftUIColor)
                        .frame(height: 1)
                        .padding(.leading, 16)
                }
            }
        }
        .background(
            RoundedRectangle(cornerRadius: 12)
                .fill(palette.bgElevated.swiftUIColor)
        )
        .overlay(
            RoundedRectangle(cornerRadius: 12)
                .strokeBorder(palette.borderHairline.swiftUIColor, lineWidth: 1)
        )
    }

    private func deviceRow(_ peer: MeshPeerRecord) -> some View {
        HStack(spacing: 12) {
            Circle()
                .fill(peerStatusColor(peer.linkTruth))
                .frame(width: 8, height: 8)

            VStack(alignment: .leading, spacing: 2) {
                Text(peer.identity.hostname)
                    .font(.system(size: 13.5, weight: .medium))
                    .foregroundStyle(palette.textPrimary.swiftUIColor)
                    .lineLimit(1)
                Text(peerStatusLabel(peer.linkTruth))
                    .font(.system(size: 11.5))
                    .foregroundStyle(palette.textMuted.swiftUIColor)
            }

            Spacer()

            if let rtt = peer.lastRttMs {
                let display = NodeLatencyDisplay.measured(UInt64(rtt))
                Text("\(rtt) ms")
                    .font(.system(size: 12.5, weight: .medium, design: .monospaced))
                    .monospacedDigit()
                    .foregroundStyle(latencyColor(for: display, palette: palette))
                    .ltrTechnicalField()
            } else {
                Text("—")
                    .font(.system(size: 12.5, design: .monospaced))
                    .foregroundStyle(palette.textMuted.swiftUIColor)
            }
        }
        .padding(.horizontal, 16)
        .frame(height: 52)
    }

    private var emptyDevicesCard: some View {
        VStack(spacing: 14) {
            Spacer(minLength: 16)

            ZStack {
                Circle()
                    .fill(palette.bgSubtle.swiftUIColor)
                    .frame(width: 56, height: 56)
                Image(systemName: "laptopcomputer.and.iphone")
                    .font(.system(size: 22, weight: .regular))
                    .foregroundStyle(palette.accent.swiftUIColor)
            }

            Text(localeStore.ui("devices.empty_hint"))
                .font(.system(size: 13.5))
                .foregroundStyle(palette.textSecondary.swiftUIColor)
                .multilineTextAlignment(.center)
                .lineSpacing(3)
                .frame(maxWidth: 360)

            Spacer(minLength: 16)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(
            RoundedRectangle(cornerRadius: 12)
                .fill(palette.bgElevated.swiftUIColor)
        )
        .overlay(
            RoundedRectangle(cornerRadius: 12)
                .strokeBorder(palette.borderHairline.swiftUIColor, lineWidth: 1)
        )
    }

    private func peerStatusColor(_ truth: MeshLinkTruth) -> Color {
        if truth.isVerified {
            return palette.statusSuccess.swiftUIColor
        }
        if truth == .connecting || truth == .pendingVerify || truth == .degraded {
            return palette.statusAmber.swiftUIColor
        }
        return palette.textMuted.swiftUIColor.opacity(0.55)
    }

    private func peerStatusLabel(_ truth: MeshLinkTruth) -> String {
        if truth.isVerified {
            return localeStore.ui("devices.online")
        }
        if truth == .offline {
            return localeStore.ui("devices.offline")
        }
        return localeStore.ui("devices.connecting")
    }
}
