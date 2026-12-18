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
        AnyView(GeometryReader { geo in devicesBody(detailWidth: geo.size.width) }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
            if viewModel.firewallDiagnosis?.status == .blocked && !viewModel.isRecheckingFirewall {
                flxTask { _ = await viewModel.recheckFirewall() }
            }
        })
    }

    @inline(never)
    private func devicesBody(detailWidth: CGFloat) -> AnyView {
        let metrics = ConnectLayoutMetrics.solve(detailWidth: Double(detailWidth), requestedMiddleWidth: Double(middleColumnWidth), inspectorRequested: false)
        var stageCards: [AnyView] = [Wave31CircleViews.circleHeaderBar(viewModel: viewModel, palette: palette, localeStore: localeStore)]
        if let feedback = activeFeedbackMessage { stageCards.append(inlineFeedbackStrip(message: feedback)) }
        stageCards.append(DevicesFirewallBannerCard(viewModel: viewModel, palette: palette, localeStore: localeStore))
        stageCards.append(DevicesPendingApprovalsCard(viewModel: viewModel, palette: palette, localeStore: localeStore))
        stageCards.append(DevicesSelectedDeviceCard(viewModel: viewModel, selectedDevice: selectedDevice, shareEnabled: shareEnabled, palette: palette, localeStore: localeStore, onOpenPair: openPairSheet))
        if viewModel.shouldShowCircleSwitcher || viewModel.activeSelectedCircle?.isVpnShareEnabled == true {
            stageCards.append(Wave31CircleViews.circleVpnShareCard(viewModel: viewModel, palette: palette, localeStore: localeStore))
        }
        stageCards.append(DevicesPathProbeCard(viewModel: viewModel, selectedPeer: selectedDevice?.meshRecord, palette: palette, localeStore: localeStore))
        return flxHList(spacing: 0, [
            middleDeviceColumn.flxFrame(width: CGFloat(metrics.effectiveMiddleWidth)).flxFlexFrame(maxHeight: .infinity).flxClip(),
            CraftResizableSplitDivider(width: $middleColumnWidth, minWidth: 220, maxWidth: CGFloat(metrics.maxMiddleWidth), palette: palette).flxAny(),
            flxScroll(.vertical, indicators: false, flxVList(alignment: .leading, spacing: 14, stageCards).flxPad(20))
                .flxClip().flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity).flxFillBg(palette.stage)
        ])
    }

    private var activeFeedbackMessage: String? {
        (viewModel.liquidError?.isEmpty == false) ? viewModel.liquidError : nil
    }

    private func inlineFeedbackStrip(message: String) -> AnyView {
        flxHList(spacing: 8, [
            CraftStatusDot(color: palette.statusRed, size: 6),
            flxText(message, 12, .medium, palette.textPrimary).flxLineLimit(1),
            flxSpacer(6),
            _flxPlainBtn(flxIcon("xmark", 10, .semibold, palette.textTertiary).flxFrame(width: 20, height: 20)) { viewModel.liquidError = nil }
        ]).flxPad(.horizontal, 14).flxFrame(height: 36).craftElevatedCard(palette: palette, cornerRadius: 10)
    }

    private var middleDeviceColumn: AnyView {
        let listContent: AnyView = devices.isEmpty
            ? flxVList(spacing: 10, [
                flxText(localeStore.ui("devices.empty_title"), 12.5, .medium, palette.textSecondary),
                flxText(localeStore.ui("devices.empty_hint"), 11, .regular, palette.textTertiary).flxTextAlign(.center),
                CraftPrimaryButton(
                    title: localeStore.ui("devices.pair_my_device_cta"),
                    systemImage: "qrcode",
                    height: 28,
                    horizontalPadding: 12,
                    fontSize: 11.5,
                    palette: palette
                ) {
                    openPairSheet(joinMode: false)
                }
            ]).flxFlexFrame(maxWidth: .infinity).flxPad(flxEdge(16, 36))
            : flxLazyVList(spacing: 3, devices.map { deviceListRow($0, isSelected: selectedDevice?.id == $0.id) }).flxPad(.horizontal, 8)
        return flxVList(spacing: 0, [
            flxHList(spacing: 6, [
                viewModel.shouldShowCircleSwitcher ? circleDropdownSwitcher : flxText(localeStore.ui("devices.paired_section"), 12.5, .medium, palette.textSecondary),
                flxText("·", 12.5, .medium, palette.textTertiary),
                flxText("\(devices.count)", 12.5, .semibold, devices.isEmpty ? palette.textTertiary : palette.neutralMeta, .monospaced),
                flxSpacer(),
                _flxPlainBtn(flxIcon("person.2.badge.plus", 12.5, .medium, isNewCircleHovered ? palette.textPrimary : palette.textSecondary).flxFrame(width: 26, height: 26).craftBg(isNewCircleHovered ? palette.rowHoverFill : .clear, radius: 6)) {
                    viewModel.wave3031.isNewCircleSheetPresented = true
                }.flxHelp(localeStore.ui("w31.new_circle")).flxHover { isNewCircleHovered = $0 },
                _flxPlainBtn(flxIcon("plus", 13.5, .medium, isAddHovered ? palette.textPrimary : palette.textSecondary).flxFrame(width: 26, height: 26).craftBg(isAddHovered ? palette.rowHoverFill : .clear, radius: 6)) {
                    openPairSheet(joinMode: false)
                }.flxHelp(localeStore.ui("devices.pair_btn")).flxHover { isAddHovered = $0 }
            ]).flxPad(.top, 16).flxPad(.horizontal, 14).flxPad(.bottom, 12),
            flxScroll(.vertical, indicators: false, listContent).flxClip()
        ]).flxFillBg(palette.listColumn)
    }

    private var circleDropdownSwitcher: AnyView {
        let active = viewModel.activeSelectedCircle
        let activeTitle = (active?.isPersonal ?? true) ? localeStore.ui("w31.circle_personal") : (active?.displayName ?? localeStore.ui("w31.circle_personal"))
        let selectedId = active?.circleId ?? "personal"
        return flxHList(spacing: 4, [
            flxText(activeTitle, 12.5, .semibold, palette.textPrimary).flxLineLimit(1),
            flxIcon("chevron.down", 9.5, .semibold, palette.textSecondary)
        ]).flxPad(.horizontal, 8).flxFrame(height: 24)
        .craftBoxSurface(fill: isCircleMenuHovered ? palette.rowHoverFill : palette.inputFill, border: palette.cardBorder, radius: 7, lineWidth: 0.5)
        .overlay {
            Menu {
                ForEach(viewModel.wave3031.circles) { circle in
                    Button { viewModel.wave3031.selectedCircleId = circle.circleId; selectedPeerId = nil } label: {
                        let title = circle.isPersonal ? localeStore.ui("w31.circle_personal") : circle.displayName
                        if circle.circleId == selectedId { Label(title, systemImage: "checkmark") } else { Text(title) }
                    }
                }
                Divider()
                Button { viewModel.wave3031.isNewCircleSheetPresented = true } label: { Label(localeStore.ui("w31.new_circle"), systemImage: "plus") }
            } label: { Color.clear }.menuStyle(.borderlessButton).menuIndicator(.hidden).flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity)
        }.flxShapeRR(7).flxHover { isCircleMenuHovered = $0 }
    }

    private func deviceListRow(_ device: UnifiedMeshDevice, isSelected: Bool) -> AnyView {
        let latDisplay: NodeLatencyDisplay = device.lastRttMs.map { .measured(UInt64($0)) } ?? .untested
        let isHovered = hoveredPeerId == device.id
        let isMenuHovered = hoveredMenuPeerId == device.id
        var inner: [AnyView] = [
            flxZList([
                flxRR(7).fill(palette.cardSurface).flxFrame(width: 28, height: 28).overlay { flxRR(7).strokeBorder(palette.cardBorder, lineWidth: 0.5) }.flxAny(),
                flxIcon(DevicesDisplayHelper.symbol(for: device.name), 13, .regular, device.isConnected ? palette.textSecondary : palette.textTertiary)
            ]),
            flxVList(alignment: .leading, spacing: 2, [
                flxText(device.name, 13, isSelected ? .semibold : .medium, device.isConnected ? palette.textPrimary : palette.textSecondary).flxLineLimit(1),
                flxHList(spacing: 4, [
                    CraftStatusDot(color: DevicesDisplayHelper.statusColor(device, palette: palette), size: 5.5),
                    flxText(DevicesDisplayHelper.subtitleLabel(device, localeStore: localeStore), 11, .regular, palette.textSecondary).flxLineLimit(1)
                ])
            ]),
            flxSpacer(4)
        ]
        if device.isConnected {
            inner.append(flxText(latencyText(for: latDisplay, localeStore: localeStore), 11.5, .regular, craftLatencyColor(for: latDisplay, palette: palette), .monospaced).ltrTechnicalField())
        }
        var outer: [AnyView] = [_flxPlainBtn(flxHList(alignment: .center, spacing: 10, inner).flxShapeRect()) { selectedPeerId = device.id }]
        if isHovered || isMenuHovered {
            outer.append(Menu { deviceMenuItems(for: device) } label: {
                flxIcon("ellipsis", 11, .medium, isMenuHovered ? palette.textPrimary : palette.textSecondary).flxFrame(width: 20, height: 20).craftBg(isMenuHovered ? palette.rowSelectedFill : .clear, radius: 5)
            }.flxBorderlessMenu(hiddenIndicator: true).flxFixed(horizontal: true, vertical: true)
            .flxHelp(localeStore.ui("devices.actions_help")).flxHover { hoveredMenuPeerId = $0 ? device.id : (hoveredMenuPeerId == device.id ? nil : hoveredMenuPeerId) })
        }
        return flxHList(alignment: .center, spacing: 6, outer)
            .flxPad(.horizontal, 10).flxPad(.vertical, 8)
            .craftBg(isSelected ? palette.rowSelectedFill : (isHovered ? palette.rowHoverFill : .clear), radius: 8).flxShapeRR(8)
            .flxHover { hoveredPeerId = $0 ? device.id : (hoveredPeerId == device.id ? nil : hoveredPeerId) }
            .contextMenu { deviceMenuItems(for: device) }.flxAny()
    }

    @inline(never)
    private func deviceMenuItems(for device: UnifiedMeshDevice) -> AnyView {
        AnyView(Group {
            if device.isConnected {
                if let meshPeer = device.meshRecord {
                    Button {
                        selectedPeerId = device.id
                        flxTask { await viewModel.pinTrafficViaPeer(meshPeer) }
                    } label: {
                        Label(localeStore.ui("devices.ctx_borrow_egress"), systemImage: "arrow.triangle.branch")
                    }
                    .disabled(viewModel.isUpdatingLiquidPolicy)
                }
                Button {
                    selectedPeerId = device.id
                    let target = device.virtualIp.isEmpty ? device.name : device.virtualIp
                    flxTask { await viewModel.resolveLiquidRoute(target: target) }
                } label: {
                    Label(localeStore.ui("devices.ctx_probe_path"), systemImage: "speedometer")
                }
                .disabled(viewModel.isResolvingLiquidRoute)
                Button {
                    flxTask { _ = await viewModel.disconnectTrustedPeer(peerId: device.id) }
                } label: {
                    Label(localeStore.ui("devices.disconnect"), systemImage: "bolt.slash")
                }
                .disabled(viewModel.isMutatingPeerLifecycle)
            } else {
                Button {
                    flxTask { _ = await viewModel.reconnectTrustedPeer(peerId: device.id) }
                } label: {
                    Label(localeStore.ui("devices.reconnect"), systemImage: "arrow.triangle.2.circlepath")
                }
                .disabled(viewModel.isMutatingPeerLifecycle)
            }
            Button {
                flxTask { await viewModel.fetchDevicesCollections() }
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
            flxTask { _ = await viewModel.forgetTrustedPeer(peerId: device.id) }
        }
    }

    private func openPairSheet(joinMode: Bool) {
        viewModel.requestLocalNetworkActionFromUI {
            viewModel.pairSheetInitialJoinMode = joinMode
            viewModel.lastPairInspectResult = nil
            viewModel.pairJoinError = nil
            viewModel.isPairSheetPresented = true
            if !joinMode { flxTask { await viewModel.createPairingCode() } }
        }
    }
}
