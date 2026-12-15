// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// Page 4 (`Mesh` / 畅联): 3-column master-detail workbench with Wave 18A sovereign lifecycle:
/// - Middle column: paired devices (connected + disconnected retained in list), hover `···` & `.contextMenu`
///   with Disconnect / Reconnect / Borrow Egress / Test Path and bottom-tucked Forget Device (zero exposed trash)
/// - Right stage: zero-noise Firewall Diagnostic banner (only when blocked), Pending Pairing Approval card,
///   selected device controls + Share Egress toggle + permanent Pairing sheet entry + Optimal Path probe card
struct DevicesView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore
    @Binding var middleColumnWidth: CGFloat

    @State private var selectedPeerId: String?
    @State private var isAddHovered: Bool = false
    @State private var hoveredPeerId: String?
    @State private var hoveredMenuPeerId: String?

    private var palette: FlxCraftPalette {
        FlxCraftPalette.resolve(themeController.resolvedTheme)
    }

    private var devices: [UnifiedMeshDevice] {
        viewModel.unifiedMeshDevices
    }

    private var selectedDevice: UnifiedMeshDevice? {
        if let id = selectedPeerId, let match = devices.first(where: { $0.id == id }) {
            return match
        }
        return devices.first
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
                        DevicesFirewallBannerCard(
                            viewModel: viewModel,
                            palette: palette,
                            localeStore: localeStore
                        )
                        DevicesPendingApprovalsCard(
                            viewModel: viewModel,
                            palette: palette,
                            localeStore: localeStore
                        )
                        DevicesSelectedDeviceCard(
                            viewModel: viewModel,
                            selectedDevice: selectedDevice,
                            shareEnabled: shareEnabled,
                            palette: palette,
                            localeStore: localeStore,
                            onOpenPair: openPairSheet
                        )
                        DevicesPathProbeCard(
                            viewModel: viewModel,
                            selectedPeer: selectedDevice?.meshRecord,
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
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
            if viewModel.firewallDiagnosis?.status == .blocked && !viewModel.isRecheckingFirewall {
                Task { _ = await viewModel.recheckFirewall() }
            }
        }
    }

    private var activeFeedbackMessage: String? {
        if let err = viewModel.liquidError, !err.isEmpty { return err }
        return nil
    }

    private func inlineFeedbackStrip(message: String) -> AnyView {
        AnyView(HStack(spacing: 8) {
            CraftStatusDot(color: palette.statusRed, size: 6)
            flxText(message, 12, .medium, palette.textPrimary)
                .lineLimit(1)
            Spacer(minLength: 6)
            Button { viewModel.liquidError = nil } label: {
                flxIcon("xmark", 10, .semibold, palette.textTertiary)
                    .frame(width: 20, height: 20)
            }
            .buttonStyle(.plain)
        }
        .padding(.horizontal, 14)
        .frame(height: 36)
        .craftElevatedCard(palette: palette, cornerRadius: 10))
    }

    // MARK: - Middle Paired Devices Column

    private var middleDeviceColumn: AnyView {
        AnyView(VStack(spacing: 0) {
            HStack(spacing: 6) {
                flxText(localeStore.ui("devices.paired_section"), 12.5, .medium, palette.textSecondary)

                flxText("·", 12.5, .medium, palette.textTertiary)

                flxText("\(devices.count)", 12.5, .semibold, devices.isEmpty ? palette.textTertiary : palette.statusGreen, .monospaced)

                Spacer()

                Button { openPairSheet(joinMode: false) } label: {
                    flxIcon("plus", 13.5, .medium, isAddHovered ? palette.textPrimary : palette.textSecondary)
                        .frame(width: 26, height: 26)
                        .craftBg(isAddHovered ? palette.rowHoverFill : .clear, radius: 6)
                }
                .buttonStyle(.plain)
                .help(localeStore.ui("devices.pair_btn"))
                .onHover { isAddHovered = $0 }
            }
            .padding(.top, 16)
            .padding(.horizontal, 14)
            .padding(.bottom, 12)

            ScrollView(.vertical, showsIndicators: false) {
                if devices.isEmpty {
                    VStack(spacing: 6) {
                        flxText(localeStore.ui("devices.empty_title"), 12.5, .medium, palette.textSecondary)
                        flxText(localeStore.ui("devices.empty_hint"), 11, .regular, palette.textTertiary)
                            .multilineTextAlignment(.center)
                    }
                    .frame(maxWidth: .infinity)
                    .padding(flxEdge(16, 40))
                } else {
                    LazyVStack(spacing: 3) {
                        ForEach(devices) { device in
                            deviceListRow(device, isSelected: selectedDevice?.id == device.id)
                        }
                    }
                    .padding(.horizontal, 8)
                }
            }
            .clipped()
        }
        .background(palette.listColumn))
    }

    private func deviceListRow(_ device: UnifiedMeshDevice, isSelected: Bool) -> AnyView {
        let latDisplay: NodeLatencyDisplay = device.lastRttMs.map { .measured(UInt64($0)) } ?? .untested
        let isHovered = hoveredPeerId == device.id
        let isMenuHovered = hoveredMenuPeerId == device.id
        return AnyView(HStack(alignment: .center, spacing: 6) {
            Button { selectedPeerId = device.id } label: {
                HStack(alignment: .center, spacing: 10) {
                    ZStack {
                        flxRR(7)
                            .fill(palette.cardSurface).frame(width: 28, height: 28)
                            .overlay { flxRR(7).strokeBorder(palette.cardBorder, lineWidth: 0.5) }
                        flxIcon(DevicesDisplayHelper.symbol(for: device.name), 13, .regular, device.isConnected ? palette.textSecondary : palette.textTertiary)
                    }
                    VStack(alignment: .leading, spacing: 2) {
                        flxText(device.name, 13, isSelected ? .semibold : .medium, device.isConnected ? palette.textPrimary : palette.textSecondary)
                            .lineLimit(1)
                        HStack(spacing: 4) {
                            CraftStatusDot(color: DevicesDisplayHelper.statusColor(device, palette: palette), size: 5.5)
                            flxText(DevicesDisplayHelper.subtitleLabel(device, localeStore: localeStore), 11, .regular, palette.textSecondary)
                                .lineLimit(1)
                        }
                    }
                    Spacer(minLength: 4)
                    if device.isConnected {
                        flxText(latencyText(for: latDisplay, localeStore: localeStore), 11.5, .regular, craftLatencyColor(for: latDisplay, palette: palette), .monospaced)
                            .ltrTechnicalField()
                    }
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)

            if isHovered || isMenuHovered {
                Menu { deviceMenuItems(for: device) } label: {
                    flxIcon("ellipsis", 11, .medium, isMenuHovered ? palette.textPrimary : palette.textSecondary)
                        .frame(width: 20, height: 20)
                        .craftBg(isMenuHovered ? palette.rowSelectedFill : .clear, radius: 5)
                }
                .menuStyle(.borderlessButton).menuIndicator(.hidden).fixedSize()
                .help(localeStore.ui("devices.actions_help"))
                .onHover { hovering in hoveredMenuPeerId = hovering ? device.id : (hoveredMenuPeerId == device.id ? nil : hoveredMenuPeerId) }
            }
        }
        .padding(.horizontal, 10).padding(.vertical, 8)
        .craftBg(isSelected ? palette.rowSelectedFill : (isHovered ? palette.rowHoverFill : .clear), radius: 8)
        .contentShape(flxRR(8))
        .onHover { hovering in hoveredPeerId = hovering ? device.id : (hoveredPeerId == device.id ? nil : hoveredPeerId) }
        .contextMenu { deviceMenuItems(for: device) })
    }

    @ViewBuilder
    private func deviceMenuItems(for device: UnifiedMeshDevice) -> some View {
        if device.isConnected {
            if let meshPeer = device.meshRecord {
                Button {
                    selectedPeerId = device.id
                    Task { await viewModel.pinTrafficViaPeer(meshPeer) }
                } label: {
                    Label(localeStore.ui("devices.ctx_borrow_egress"), systemImage: "arrow.triangle.branch")
                }
                .disabled(viewModel.isUpdatingLiquidPolicy)
            }

            Button {
                selectedPeerId = device.id
                let target = device.virtualIp.isEmpty ? device.name : device.virtualIp
                Task { await viewModel.resolveLiquidRoute(target: target) }
            } label: {
                Label(localeStore.ui("devices.ctx_probe_path"), systemImage: "speedometer")
            }
            .disabled(viewModel.isResolvingLiquidRoute)

            Button {
                Task { _ = await viewModel.disconnectTrustedPeer(peerId: device.id) }
            } label: {
                Label(localeStore.ui("devices.disconnect"), systemImage: "bolt.slash")
            }
            .disabled(viewModel.isMutatingPeerLifecycle)
        } else {
            Button {
                Task { _ = await viewModel.reconnectTrustedPeer(peerId: device.id) }
            } label: {
                Label(localeStore.ui("devices.reconnect"), systemImage: "arrow.triangle.2.circlepath")
            }
            .disabled(viewModel.isMutatingPeerLifecycle)
        }

        Button {
            Task { await viewModel.fetchDevicesCollections() }
        } label: {
            Label(localeStore.ui("devices.ctx_refresh"), systemImage: "arrow.clockwise")
        }

        Divider()

        Button(role: .destructive) {
            confirmForget(device)
        } label: {
            Label(localeStore.ui("devices.ctx_forget"), systemImage: "trash")
        }
        .disabled(viewModel.isMutatingPeerLifecycle)
    }

    private func confirmForget(_ device: UnifiedMeshDevice) {
        let ok = CraftConfirmDialog.confirmDestructive(
            title: localeStore.ui("devices.forget_confirm_title"),
            message: localeStore.ui("devices.forget_confirm_body", params: ["device": device.name]),
            confirmTitle: localeStore.ui("devices.forget_confirm_btn"),
            cancelTitle: localeStore.ui("add.cancel")
        )
        if ok {
            Task { _ = await viewModel.forgetTrustedPeer(peerId: device.id) }
        }
    }

    private func openPairSheet(joinMode: Bool) {
        viewModel.pairSheetInitialJoinMode = joinMode
        viewModel.lastPairInspectResult = nil
        viewModel.pairJoinError = nil
        viewModel.isPairSheetPresented = true
        if !joinMode { Task { await viewModel.createPairingCode() } }
    }
}
