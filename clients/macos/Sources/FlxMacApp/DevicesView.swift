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
    @State private var isNewCircleHovered: Bool = false
    @State private var isCircleMenuHovered: Bool = false
    @State private var hoveredPeerId: String?
    @State private var hoveredMenuPeerId: String?

    private var palette: FlxCraftPalette {
        FlxCraftPalette.resolve(themeController.resolvedTheme)
    }

    private var devices: [UnifiedMeshDevice] {
        viewModel.activeCircleMeshDevices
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

    var body: AnyView {
        flxErase {
        GeometryReader { geo in
            let metrics = ConnectLayoutMetrics.solve(
                detailWidth: Double(geo.size.width),
                requestedMiddleWidth: Double(middleColumnWidth),
                inspectorRequested: false
            )

            FlxHStack(spacing: 0) {
                middleDeviceColumn
                    .flxFrame(width: CGFloat(metrics.effectiveMiddleWidth))
                    .flxFlexFrame(maxHeight: .infinity)
                    .flxClip()

                CraftResizableSplitDivider(
                    width: $middleColumnWidth,
                    minWidth: 220,
                    maxWidth: CGFloat(metrics.maxMiddleWidth),
                    palette: palette
                )

                FlxScroll(.vertical, showsIndicators: false) {
                    FlxVStack(alignment: .leading, spacing: 14) {
                        Wave31CircleViews.circleHeaderBar(
                            viewModel: viewModel,
                            palette: palette,
                            localeStore: localeStore
                        )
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
                        if viewModel.shouldShowCircleSwitcher || viewModel.activeSelectedCircle?.isVpnShareEnabled == true {
                            Wave31CircleViews.circleVpnShareCard(
                                viewModel: viewModel,
                                palette: palette,
                                localeStore: localeStore
                            )
                        }
                        DevicesPathProbeCard(
                            viewModel: viewModel,
                            selectedPeer: selectedDevice?.meshRecord,
                            palette: palette,
                            localeStore: localeStore
                        )
                    }
                    .flxPad(20)
                }
                .flxClip()
                .flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity)
                .flxFillBg(palette.stage)
            }
        }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
            if viewModel.firewallDiagnosis?.status == .blocked && !viewModel.isRecheckingFirewall {
                Task { _ = await viewModel.recheckFirewall() }
            }
        }
    }
    }

    private var activeFeedbackMessage: String? {
        if let err = viewModel.liquidError, !err.isEmpty { return err }
        return nil
    }

    private func inlineFeedbackStrip(message: String) -> AnyView {
        FlxHStack(spacing: 8) {
            CraftStatusDot(color: palette.statusRed, size: 6)
            flxText(message, 12, .medium, palette.textPrimary)
                .flxLineLimit(1)
            Spacer(minLength: 6)
            FlxBtn { viewModel.liquidError = nil } label: {
                flxIcon("xmark", 10, .semibold, palette.textTertiary)
                    .flxFrame(width: 20, height: 20)
            }
        }
        .flxPad(.horizontal, 14)
        .flxFrame(height: 36)
        .craftElevatedCard(palette: palette, cornerRadius: 10)
    }

    // MARK: - Middle Paired Devices Column

    private var middleDeviceColumn: AnyView {
        AnyView(FlxVStack(spacing: 0) {
            FlxHStack(spacing: 6) {
                if viewModel.shouldShowCircleSwitcher {
                    circleDropdownSwitcher
                } else {
                    flxText(localeStore.ui("devices.paired_section"), 12.5, .medium, palette.textSecondary)
                }

                flxText("·", 12.5, .medium, palette.textTertiary)

                flxText("\(devices.count)", 12.5, .semibold, devices.isEmpty ? palette.textTertiary : palette.neutralMeta, .monospaced)

                Spacer()

                FlxBtn { viewModel.wave3031.isNewCircleSheetPresented = true } label: {
                    flxIcon("person.2.badge.plus", 12.5, .medium, isNewCircleHovered ? palette.textPrimary : palette.textSecondary)
                        .flxFrame(width: 26, height: 26)
                        .craftBg(isNewCircleHovered ? palette.rowHoverFill : .clear, radius: 6)
                }
                .flxHelp(localeStore.ui("w31.new_circle"))
                .flxHover { isNewCircleHovered = $0 }

                FlxBtn { openPairSheet(joinMode: false) } label: {
                    flxIcon("plus", 13.5, .medium, isAddHovered ? palette.textPrimary : palette.textSecondary)
                        .flxFrame(width: 26, height: 26)
                        .craftBg(isAddHovered ? palette.rowHoverFill : .clear, radius: 6)
                }
                .flxHelp(localeStore.ui("devices.pair_btn"))
                .flxHover { isAddHovered = $0 }
            }
            .flxPad(.top, 16)
            .flxPad(.horizontal, 14)
            .flxPad(.bottom, 12)

            FlxScroll(.vertical, showsIndicators: false) {
                if devices.isEmpty {
                    FlxVStack(spacing: 6) {
                        flxText(localeStore.ui("devices.empty_title"), 12.5, .medium, palette.textSecondary)
                        flxText(localeStore.ui("devices.empty_hint"), 11, .regular, palette.textTertiary)
                            .flxTextAlign(.center)
                    }
                    .flxFlexFrame(maxWidth: .infinity)
                    .flxPad(flxEdge(16, 40))
                } else {
                    flxLazyVList(spacing: 3, devices.map { device in
                        deviceListRow(device, isSelected: selectedDevice?.id == device.id)
                    })
                    .flxPad(.horizontal, 8)
                }
            }
            .flxClip()
        }
        .background(palette.listColumn))
    }

    private var circleDropdownSwitcher: AnyView {
        let active = viewModel.activeSelectedCircle
        let activeTitle = (active?.isPersonal ?? true)
            ? localeStore.ui("w31.circle_personal")
            : (active?.displayName ?? localeStore.ui("w31.circle_personal"))
        let selectedId = active?.circleId ?? "personal"

        return FlxHStack(spacing: 4) {
            flxText(activeTitle, 12.5, .semibold, palette.textPrimary)
                .flxLineLimit(1)
            flxIcon("chevron.down", 9.5, .semibold, palette.textSecondary)
        }
        .flxPad(.horizontal, 8)
        .flxFrame(height: 24)
        .craftBoxSurface(
            fill: isCircleMenuHovered ? palette.rowHoverFill : palette.inputFill,
            border: palette.cardBorder,
            radius: 7,
            lineWidth: 0.5
        )
        .overlay {
            Menu {
                ForEach(viewModel.wave3031.circles) { circle in
                    Button {
                        viewModel.wave3031.selectedCircleId = circle.circleId
                        selectedPeerId = nil
                    } label: {
                        let title = circle.isPersonal ? localeStore.ui("w31.circle_personal") : circle.displayName
                        if circle.circleId == selectedId {
                            Label(title, systemImage: "checkmark")
                        } else {
                            Text(title)
                        }
                    }
                }
                Divider()
                Button {
                    viewModel.wave3031.isNewCircleSheetPresented = true
                } label: {
                    Label(localeStore.ui("w31.new_circle"), systemImage: "plus")
                }
            } label: {
                Color.clear
            }
            .menuStyle(.borderlessButton)
            .menuIndicator(.hidden)
            .flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .flxShapeRR(7)
        .flxHover { isCircleMenuHovered = $0 }
    }

    private func deviceListRow(_ device: UnifiedMeshDevice, isSelected: Bool) -> AnyView {
        let latDisplay: NodeLatencyDisplay = device.lastRttMs.map { .measured(UInt64($0)) } ?? .untested
        let isHovered = hoveredPeerId == device.id
        let isMenuHovered = hoveredMenuPeerId == device.id
        return FlxHStack(alignment: .center, spacing: 6) {
            FlxBtn { selectedPeerId = device.id } label: {
                FlxHStack(alignment: .center, spacing: 10) {
                    FlxZStack {
                        flxRR(7)
                            .fill(palette.cardSurface).flxFrame(width: 28, height: 28)
                            .overlay { flxRR(7).strokeBorder(palette.cardBorder, lineWidth: 0.5) }
                        flxIcon(DevicesDisplayHelper.symbol(for: device.name), 13, .regular, device.isConnected ? palette.textSecondary : palette.textTertiary)
                    }
                    FlxVStack(alignment: .leading, spacing: 2) {
                        flxText(device.name, 13, isSelected ? .semibold : .medium, device.isConnected ? palette.textPrimary : palette.textSecondary)
                            .flxLineLimit(1)
                        FlxHStack(spacing: 4) {
                            CraftStatusDot(color: DevicesDisplayHelper.statusColor(device, palette: palette), size: 5.5)
                            flxText(DevicesDisplayHelper.subtitleLabel(device, localeStore: localeStore), 11, .regular, palette.textSecondary)
                                .flxLineLimit(1)
                        }
                    }
                    Spacer(minLength: 4)
                    if device.isConnected {
                        flxText(latencyText(for: latDisplay, localeStore: localeStore), 11.5, .regular, craftLatencyColor(for: latDisplay, palette: palette), .monospaced)
                            .ltrTechnicalField()
                    }
                }
                .flxShapeRect()
            }

            if isHovered || isMenuHovered {
                Menu { deviceMenuItems(for: device) } label: {
                    flxIcon("ellipsis", 11, .medium, isMenuHovered ? palette.textPrimary : palette.textSecondary)
                        .flxFrame(width: 20, height: 20)
                        .craftBg(isMenuHovered ? palette.rowSelectedFill : .clear, radius: 5)
                }
                .flxBorderlessMenu(hiddenIndicator: true).flxFixed(horizontal: true, vertical: true)
                .flxHelp(localeStore.ui("devices.actions_help"))
                .flxHover { hovering in hoveredMenuPeerId = hovering ? device.id : (hoveredMenuPeerId == device.id ? nil : hoveredMenuPeerId) }
            }
        }
        .flxPad(.horizontal, 10).flxPad(.vertical, 8)
        .craftBg(isSelected ? palette.rowSelectedFill : (isHovered ? palette.rowHoverFill : .clear), radius: 8)
        .flxShapeRR(8)
        .flxHover { hovering in hoveredPeerId = hovering ? device.id : (hoveredPeerId == device.id ? nil : hoveredPeerId) }
        .contextMenu { deviceMenuItems(for: device) }
        .flxAny()
    }

    @inline(never)
    private func deviceMenuItems(for device: UnifiedMeshDevice) -> AnyView {
        AnyView(Group {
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
        })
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
        viewModel.requestLocalNetworkActionFromUI {
            viewModel.pairSheetInitialJoinMode = joinMode
            viewModel.lastPairInspectResult = nil
            viewModel.pairJoinError = nil
            viewModel.isPairSheetPresented = true
            if !joinMode { Task { await viewModel.createPairingCode() } }
        }
    }
}
