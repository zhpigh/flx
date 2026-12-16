// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// Gentle, zero-noise macOS firewall diagnostic banner shown at the top of `DevicesView`
/// ONLY when `firewall.diagnose` reports `.blocked` (or briefly green after recheck passes).
struct DevicesFirewallBannerCard: View {
    @ObservedObject var viewModel: AppViewModel
    let palette: FlxCraftPalette
    @ObservedObject var localeStore: GlobalLocaleStore

    var body: AnyView {
        if viewModel.showFirewallClearedBanner {
            return AnyView(
                HStack(spacing: 8) {
                    CraftStatusDot(color: palette.statusGreen, size: 6.5)
                    flxText(localeStore.ui("fw.cleared_title"), 12.5, .medium, palette.statusGreen)
                    Spacer(minLength: 4)
                }
                .padding(flxEdge(14, 11))
                .craftElevatedCard(palette: palette, cornerRadius: 12)
            )
        }

        guard let diag = viewModel.firewallDiagnosis, diag.status == .blocked else {
            return AnyView(EmptyView())
        }

        return AnyView(
            VStack(alignment: .leading, spacing: 10) {
                HStack(alignment: .center, spacing: 8) {
                    CraftStatusDot(color: palette.statusAmber, size: 6.5)
                    flxText(localeStore.ui("fw.blocked_title"), 13, .semibold, palette.textPrimary)
                    Spacer(minLength: 8)
                }

                if !diag.summary.isEmpty {
                    flxText(diag.summary, 11.5, .regular, palette.textSecondary)
                        .fixedSize(horizontal: false, vertical: true)
                }

                if !diag.guidanceSteps.isEmpty {
                    VStack(alignment: .leading, spacing: 4) {
                        ForEach(diag.guidanceSteps) { step in
                            HStack(alignment: .top, spacing: 6) {
                                flxText("\(step.step).", 11, .semibold, palette.textTertiary, .monospaced)
                                    .frame(width: 14, alignment: .trailing)
                                    .ltrTechnicalField()
                                flxText(step.text, 11.5, .regular, palette.textSecondary)
                                    .fixedSize(horizontal: false, vertical: true)
                            }
                        }
                    }
                }

                HStack(spacing: 8) {
                    if let rawLink = diag.settingsDeepLink, let url = URL(string: rawLink) {
                        CraftBorderedButton(
                            title: localeStore.ui("fw.open_settings"),
                            systemImage: "gearshape",
                            height: 28,
                            horizontalPadding: 10,
                            palette: palette
                        ) {
                            NSWorkspace.shared.open(url)
                        }
                    }

                    CraftBorderedButton(
                        title: localeStore.ui(viewModel.isRecheckingFirewall ? "fw.rechecking" : "fw.recheck"),
                        systemImage: "arrow.clockwise",
                        height: 28,
                        horizontalPadding: 10,
                        palette: palette,
                        disabled: viewModel.isRecheckingFirewall
                    ) {
                        Task { _ = await viewModel.recheckFirewall() }
                    }
                    Spacer()
                }
            }
            .padding(14)
            .craftElevatedCard(palette: palette, cornerRadius: 12)
        )
    }
}

/// First-time pairing approval card shown on `DevicesView` when incoming requests await human consent.
struct DevicesPendingApprovalsCard: View {
    @ObservedObject var viewModel: AppViewModel
    let palette: FlxCraftPalette
    @ObservedObject var localeStore: GlobalLocaleStore

    var body: AnyView {
        guard !viewModel.pendingPairRequests.isEmpty else {
            return AnyView(EmptyView())
        }
        return AnyView(
            VStack(alignment: .leading, spacing: 10) {
                HStack(spacing: 6) {
                    CraftStatusDot(color: palette.statusAmber, size: 6)
                    flxText(localeStore.ui("devices.pending_title"), 13, .semibold, palette.textPrimary)
                    flxText("\(viewModel.pendingPairRequests.count)", 11, .semibold, palette.statusAmber, .monospaced)
                        .padding(.horizontal, 6)
                        .frame(height: 18)
                        .craftCapsuleBg(palette.badgeFill)
                        .ltrTechnicalField()
                    Spacer()
                }

                VStack(spacing: 0) {
                    ForEach(Array(viewModel.pendingPairRequests.enumerated()), id: \.element.id) { idx, req in
                        if idx > 0 {
                            Rectangle().fill(palette.hairline).frame(height: 0.5)
                        }
                        HStack(alignment: .center, spacing: 10) {
                            VStack(alignment: .leading, spacing: 2) {
                                flxText(req.deviceName, 13, .medium, palette.textPrimary)
                                    .lineLimit(1)
                                flxText(String(req.pubkeyFingerprint.prefix(20)), 10.5, .regular, palette.textTertiary, .monospaced)
                                    .lineLimit(1)
                                    .ltrTechnicalField()
                            }
                            Spacer(minLength: 8)
                            CraftBorderedButton(
                                title: localeStore.ui("devices.reject"),
                                height: 26,
                                horizontalPadding: 10,
                                palette: palette,
                                disabled: viewModel.isMutatingPeerLifecycle
                            ) {
                                Task { await viewModel.rejectPairRequest(req) }
                            }
                            CraftPrimaryButton(
                                title: localeStore.ui("devices.approve_trust"),
                                height: 26,
                                horizontalPadding: 10,
                                fontSize: 11.5,
                                palette: palette,
                                disabled: viewModel.isMutatingPeerLifecycle
                            ) {
                                Task { _ = await viewModel.approvePairRequest(req) }
                            }
                        }
                        .padding(.vertical, 8)
                    }
                }
            }
            .padding(14)
            .craftElevatedCard(palette: palette, cornerRadius: 12)
        )
    }
}

/// Right-stage selected device card & Share Egress toggle for `DevicesView`.
struct DevicesSelectedDeviceCard: View {
    @ObservedObject var viewModel: AppViewModel
    let selectedDevice: UnifiedMeshDevice?
    let shareEnabled: Bool
    let palette: FlxCraftPalette
    @ObservedObject var localeStore: GlobalLocaleStore
    let onOpenPair: (Bool) -> Void

    var body: AnyView {
        AnyView(VStack(alignment: .leading, spacing: 14) {
            ViewThatFits(in: .horizontal) {
                HStack(alignment: .center, spacing: 10) {
                    deviceHeaderInfo
                    Spacer(minLength: 8)
                    deviceActionButtons
                }
                VStack(alignment: .leading, spacing: 10) {
                    deviceHeaderInfo
                    deviceActionButtons
                }
            }

            Rectangle().fill(palette.hairline).frame(height: 0.5)

            HStack(alignment: .center, spacing: 12) {
                VStack(alignment: .leading, spacing: 2) {
                    flxText(localeStore.ui("devices.share_toggle"), 13, .medium, palette.textPrimary)
                    flxText(localeStore.ui("devices.share_hint"), 11.5, .regular, palette.textSecondary)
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
        .craftElevatedCard(palette: palette, cornerRadius: 12))
    }

    private var deviceHeaderInfo: AnyView {
        if let device = selectedDevice {
            let latDisplay: NodeLatencyDisplay = device.lastRttMs.map { .measured(UInt64($0)) } ?? .untested
            return AnyView(VStack(alignment: .leading, spacing: 4) {
                HStack(spacing: 8) {
                    flxText(device.name, 20, .semibold, palette.textPrimary)
                        .tracking(-0.35)
                        .lineLimit(1)
                        .fixedSize(horizontal: true, vertical: false)
                    CraftStatusDot(color: DevicesDisplayHelper.statusColor(device, palette: palette), size: 6)
                }

                HStack(spacing: 7) {
                    Text(DevicesDisplayHelper.statusLabel(device, localeStore: localeStore))
                        .lineLimit(1)
                        .fixedSize(horizontal: true, vertical: false)
                    Text("·").foregroundColor(palette.textTertiary)
                    if device.isConnected {
                        Text(DevicesDisplayHelper.pathLabel(device.linkTruth, localeStore: localeStore))
                            .lineLimit(1)
                            .fixedSize(horizontal: true, vertical: false)
                        Text("·").foregroundColor(palette.textTertiary)
                        flxText(latencyText(for: latDisplay, localeStore: localeStore), 12, .regular, craftLatencyColor(for: latDisplay, palette: palette), .monospaced)
                            .lineLimit(1)
                            .fixedSize(horizontal: true, vertical: false)
                            .ltrTechnicalField()
                    } else {
                        Text(localeStore.ui("devices.trust_retained"))
                            .lineLimit(1)
                            .fixedSize(horizontal: true, vertical: false)
                    }
                }
                .font(flxFont(12))
                .foregroundColor(palette.textSecondary)
                .fixedSize(horizontal: true, vertical: false)
            })
        }
        return AnyView(VStack(alignment: .leading, spacing: 4) {
            flxText(localeStore.ui("devices.title"), 19, .semibold, palette.textPrimary)
                .tracking(-0.3)
                .lineLimit(1)
                .fixedSize(horizontal: true, vertical: false)
            flxText(localeStore.ui("devices.empty_hint"), 12, .regular, palette.textSecondary)
                .lineLimit(1)
        })
    }

    private var deviceActionButtons: AnyView {
        AnyView(HStack(spacing: 6) {
            if let device = selectedDevice {
                if device.isConnected {
                    CraftBorderedButton(
                        title: localeStore.ui("devices.disconnect"),
                        systemImage: "bolt.slash",
                        palette: palette,
                        disabled: viewModel.isMutatingPeerLifecycle
                    ) {
                        Task { _ = await viewModel.disconnectTrustedPeer(peerId: device.id) }
                    }
                } else {
                    CraftPrimaryButton(
                        title: localeStore.ui("devices.reconnect"),
                        systemImage: "arrow.triangle.2.circlepath",
                        height: 28,
                        horizontalPadding: 11,
                        fontSize: 12,
                        palette: palette,
                        disabled: viewModel.isMutatingPeerLifecycle
                    ) {
                        Task { _ = await viewModel.reconnectTrustedPeer(peerId: device.id) }
                    }
                }
            }

            CraftBorderedButton(
                title: localeStore.ui("devices.enter_code_btn"),
                systemImage: "keyboard",
                palette: palette
            ) { onOpenPair(true) }

            CraftBorderedButton(
                title: localeStore.ui("devices.pair_btn"),
                systemImage: "qrcode",
                palette: palette
            ) { onOpenPair(false) }
        }
        .fixedSize(horizontal: true, vertical: false))
    }
}

enum DevicesDisplayHelper {
    static func symbol(for hostname: String) -> String {
        let lower = hostname.lowercased()
        if lower.contains("iphone") || lower.contains("phone") { return "iphone" }
        if lower.contains("ipad") || lower.contains("tablet") { return "ipad" }
        if lower.contains("studio") || lower.contains("imac") || lower.contains("desktop") { return "desktopcomputer" }
        if lower.contains("router") { return "wifi.router" }
        return "laptopcomputer"
    }

    static func statusColor(_ device: UnifiedMeshDevice, palette: FlxCraftPalette) -> Color {
        guard device.isConnected else { return palette.textTertiary }
        if device.linkTruth.isVerified { return palette.statusGreen }
        if device.linkTruth == .connecting || device.linkTruth == .pendingVerify || device.linkTruth == .degraded {
            return palette.statusAmber
        }
        return palette.textTertiary
    }

    @MainActor
    static func statusLabel(_ device: UnifiedMeshDevice, localeStore: GlobalLocaleStore) -> String {
        guard device.isConnected else { return localeStore.ui("devices.disconnected") }
        if device.linkTruth.isVerified { return localeStore.ui("devices.online") }
        if device.linkTruth == .offline { return localeStore.ui("devices.offline") }
        return localeStore.ui("devices.connecting")
    }

    @MainActor
    static func subtitleLabel(_ device: UnifiedMeshDevice, localeStore: GlobalLocaleStore) -> String {
        guard device.isConnected else { return localeStore.ui("devices.disconnected") }
        return pathLabel(device.linkTruth, localeStore: localeStore)
    }

    @MainActor
    static func pathLabel(_ truth: MeshLinkTruth, localeStore: GlobalLocaleStore) -> String {
        switch truth {
        case .directVerified: return localeStore.ui("devices.path_direct")
        case .relayedVerified: return localeStore.ui("devices.path_relayed")
        case .degraded: return localeStore.ui("devices.path_degraded")
        case .offline: return localeStore.ui("devices.offline")
        case .connecting, .pendingVerify: return localeStore.ui("devices.path_pending")
        }
    }
}
