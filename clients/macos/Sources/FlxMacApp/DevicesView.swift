// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// Page 4 (`Mesh` / 畅联): Centered single-focus empty state when 0 devices are paired,
/// upgrading cleanly to a 2-column master-detail workbench with 0px splitter once devices exist.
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
        if devices.isEmpty && viewModel.pendingPairRequests.isEmpty {
            return DevicesZeroEmptyStateView(
                viewModel: viewModel,
                palette: palette,
                localeStore: localeStore,
                onOpenPair: openPairSheet
            )
        }
        let metrics = ConnectLayoutMetrics.solve(detailWidth: Double(detailWidth), requestedMiddleWidth: Double(middleColumnWidth), inspectorRequested: false)
        var stageCards: [AnyView] = [Wave31CircleViews.circleHeaderBar(viewModel: viewModel, palette: palette, localeStore: localeStore)]
        if let feedback = activeFeedbackMessage { stageCards.append(inlineFeedbackStrip(message: feedback)) }
        stageCards.append(DevicesFirewallBannerCard(viewModel: viewModel, palette: palette, localeStore: localeStore))
        stageCards.append(DevicesPendingApprovalsCard(viewModel: viewModel, palette: palette, localeStore: localeStore))
        stageCards.append(DevicesSelectedDeviceCard(viewModel: viewModel, selectedDevice: selectedDevice, shareEnabled: shareEnabled, palette: palette, localeStore: localeStore, onOpenPair: openPairSheet))
        if viewModel.shouldShowCircleSwitcher || viewModel.activeSelectedCircle?.isVpnShareEnabled == true {
            stageCards.append(Wave31CircleViews.circleVpnShareCard(viewModel: viewModel, palette: palette, localeStore: localeStore))
        }
        return flxHList(spacing: 0, [
            middleDeviceColumn.flxFrame(width: CGFloat(metrics.effectiveMiddleWidth)).flxFlexFrame(maxHeight: .infinity).flxClip(),
            CraftResizableSplitDivider(width: $middleColumnWidth, minWidth: 220, maxWidth: CGFloat(metrics.maxMiddleWidth), palette: palette).flxAny(),
            flxScroll(.vertical, indicators: false, flxVL(14, stageCards).flxPad(20))
                .flxClip().flxFill().flxFillBg(palette.stage)
        ])
    }

    private var activeFeedbackMessage: String? {
        (viewModel.liquidError?.isEmpty == false) ? viewModel.liquidError : nil
    }

    private func inlineFeedbackStrip(message: String) -> AnyView {
        flxHList(spacing: 8, [
            CraftStatusDot(color: palette.statusRed),
            flxText(message, 12, .medium, palette.textPrimary).flxLineLimit(1),
            flxSpacer(6),
            _flxPlainBtn(flxIcon("xmark", 10, .semibold, palette.textTertiary).flxFrame(width: 20, height: 20)) { viewModel.liquidError = nil }
        ]).flxPadH(14).flxFrame(height: 36).craftElevatedCard(palette: palette, cornerRadius: 10)
    }

    private var middleDeviceColumn: AnyView {
        let listContent: AnyView = devices.isEmpty
            ? flxVList(spacing: 8, [
                flxUi(localeStore, "devices.empty_title", 12.5, .medium, palette.textSecondary),
                flxUi(localeStore, "devices.empty_hint", 11, .regular, palette.textTertiary).flxTextAlign(.center)
            ]).flxFlexFrame(maxWidth: .infinity).flxPad(16, 40)
            : flxLazyVList(spacing: 3, devices.map { deviceListRow($0, isSelected: selectedDevice?.id == $0.id) }).flxPadH(8)
        return flxVList(spacing: 0, [
            flxHList(spacing: 6, [
                viewModel.shouldShowCircleSwitcher ? circleDropdownSwitcher : flxUi(localeStore, "devices.paired_section", 12.5, .medium, palette.textSecondary),
                flxText("·", 12.5, .medium, palette.textTertiary),
                flxNumericText("\(devices.count)", 12.5, .semibold, devices.isEmpty ? palette.textTertiary : palette.neutralMeta),
                flxSpacer(),
                _flxPlainBtn(flxIcon("person.2.badge.plus", 12.5, .medium, isNewCircleHovered ? palette.textPrimary : palette.textSecondary).flxFrame(width: 26, height: 26).craftBg(isNewCircleHovered ? palette.rowHoverFill : .clear, radius: 6)) {
                    viewModel.wave3031.isNewCircleSheetPresented = true
                }.flxHelp(localeStore.ui("w31.new_circle")).flxHover { isNewCircleHovered = $0 },
                _flxPlainBtn(flxIcon("plus", 13.5, .medium, isAddHovered ? palette.textPrimary : palette.textSecondary).flxFrame(width: 26, height: 26).craftBg(isAddHovered ? palette.rowHoverFill : .clear, radius: 6)) {
                    openPairSheet(joinMode: false)
                }.flxHelp(localeStore.ui("devices.pair_btn")).flxHover { isAddHovered = $0 }
            ]).flxPad(.top, 16).flxPadH(14).flxPad(.bottom, 12),
            flxScroll(.vertical, indicators: false, listContent).flxClip()
        ]).flxFillBg(palette.listColumn)
    }

    private var circleDropdownSwitcher: AnyView {
        let active = viewModel.activeSelectedCircle
        let activeTitle = (active?.isPersonal ?? true) ? localeStore.ui("w31.circle_personal") : (active?.displayName ?? localeStore.ui("w31.circle_personal"))
        let selectedId = active?.circleId ?? "personal"
        var cItems: [FlxMenuItem] = viewModel.wave3031.circles.map { circle in
            let title = circle.isPersonal ? localeStore.ui("w31.circle_personal") : circle.displayName
            return .item(title, icon: circle.circleId == selectedId ? "checkmark" : nil) {
                viewModel.wave3031.selectedCircleId = circle.circleId; selectedPeerId = nil
            }
        }
        cItems.append(.divider)
        cItems.append(.item(localeStore.ui("w31.new_circle"), icon: "plus") { viewModel.wave3031.isNewCircleSheetPresented = true })
        return flxMenu(cItems, label: flxHList(spacing: 4, [
            flxText(activeTitle, 12.5, .semibold, palette.textPrimary).flxLineLimit(1),
            flxIcon("chevron.down", 9.5, .semibold, palette.textSecondary)
        ]).flxPadH(8).flxFrame(height: 24)
        .craftBoxSurface(fill: isCircleMenuHovered ? palette.rowHoverFill : palette.inputFill, border: palette.cardBorder, radius: 7), fixed: true)
        .flxShapeRR(7).flxHover { isCircleMenuHovered = $0 }
    }

    private func deviceListRow(_ device: UnifiedMeshDevice, isSelected: Bool) -> AnyView {
        let verifiedRtt: UInt64? = device.lastRttMs.flatMap { raw in
            if raw > 0 { return UInt64(raw) }
            return device.linkTruth.isVerified ? 1 : nil
        }
        let isHovered = hoveredPeerId == device.id
        let isMenuHovered = hoveredMenuPeerId == device.id
        var inner: [AnyView] = [
            flxIcon(DevicesDisplayHelper.symbol(for: device.name), 13, .regular, device.isConnected ? palette.textSecondary : palette.textTertiary)
                .flxFrame(width: 28, height: 28)
                .craftBoxSurface(fill: palette.cardSurface, border: palette.cardBorder, radius: 7, lineWidth: 0.5),
            flxVL(2, [
                flxText(device.name, 13, isSelected ? .semibold : .medium, device.isConnected ? palette.textPrimary : palette.textSecondary).flxLineLimit(1),
                flxHList(spacing: 4, [
                    CraftStatusDot(color: DevicesDisplayHelper.statusColor(device, palette: palette), size: 5.5),
                    flxText(DevicesDisplayHelper.subtitleLabel(device, localeStore: localeStore), 11, .regular, palette.textSecondary).flxLineLimit(1)
                ])
            ]),
            flxSpacer(4)
        ]
        if device.isConnected, let rtt = verifiedRtt {
            let latDisplay: NodeLatencyDisplay = .measured(rtt)
            inner.append(flxNumericText(latencyText(for: latDisplay, localeStore: localeStore), 11.5, .regular, craftLatencyColor(for: latDisplay, palette: palette)).ltrTechnicalField())
        }
        let devMenu = deviceMenuItems(for: device)
        var outer: [AnyView] = [_flxPlainBtn(flxHL(10, inner).flxShapeRect()) { selectedPeerId = device.id }]
        if isHovered || isMenuHovered {
            outer.append(flxMenu(devMenu, label: flxIcon("ellipsis", 11, .medium, isMenuHovered ? palette.textPrimary : palette.textSecondary)
                .flxFrame(width: 20, height: 20).craftBg(isMenuHovered ? palette.rowSelectedFill : .clear, radius: 5), fixed: true)
            .flxHelp(localeStore.ui("devices.actions_help")).flxHover { hoveredMenuPeerId = $0 ? device.id : (hoveredMenuPeerId == device.id ? nil : hoveredMenuPeerId) })
        }
        return flxHL(6, outer)
            .flxPadH(10).flxPad(.vertical, 8)
            .craftBg(isSelected ? palette.rowSelectedFill : (isHovered ? palette.rowHoverFill : .clear), radius: 8).flxShapeRR(8)
            .flxHover { hoveredPeerId = $0 ? device.id : (hoveredPeerId == device.id ? nil : hoveredPeerId) }
            .flxContextMenu(devMenu)
    }

    @inline(never)
    private func deviceMenuItems(for device: UnifiedMeshDevice) -> [FlxMenuItem] {
        var items: [FlxMenuItem] = []
        if device.isConnected {
            if let meshPeer = device.meshRecord {
                items.append(.item(localeStore.ui("devices.ctx_borrow_egress"), icon: "arrow.triangle.branch", disabled: viewModel.isUpdatingLiquidPolicy) {
                    selectedPeerId = device.id; flxTask { await viewModel.pinTrafficViaPeer(meshPeer) }
                })
            }
            items.append(.item(localeStore.ui("devices.ctx_probe_path"), icon: "speedometer", disabled: viewModel.isResolvingLiquidRoute) {
                selectedPeerId = device.id
                let target = device.virtualIp.isEmpty ? device.name : device.virtualIp
                flxTask { await viewModel.resolveLiquidRoute(target: target) }
            })
            items.append(.item(localeStore.ui("devices.disconnect"), icon: "bolt.slash", disabled: viewModel.isMutatingPeerLifecycle) {
                flxTask { _ = await viewModel.disconnectTrustedPeer(peerId: device.id) }
            })
        } else {
            items.append(.item(localeStore.ui("devices.reconnect"), icon: "arrow.triangle.2.circlepath", disabled: viewModel.isMutatingPeerLifecycle) {
                flxTask { _ = await viewModel.reconnectTrustedPeer(peerId: device.id) }
            })
        }
        items.append(.item(localeStore.ui("devices.ctx_refresh"), icon: "arrow.clockwise") { flxTask { await viewModel.fetchDevicesCollections() } })
        items.append(.divider)
        items.append(.item(localeStore.ui("devices.ctx_forget"), icon: "trash", destructive: true, disabled: viewModel.isMutatingPeerLifecycle) { confirmForget(device) })
        return items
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
