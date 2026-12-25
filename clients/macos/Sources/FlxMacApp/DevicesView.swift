// SPDX-License-Identifier: Apache-2.0
#if !FLX_LEAN_RELEASE

import AppKit
import FlxClientCore
import SwiftUI

/// Page 4 (`Mesh` / 畅联): Centered single-focus empty state when 0 devices are paired,
/// upgrading cleanly to a 2-column master-detail workbench with 0px splitter once devices exist.
@MainActor @inline(never)
func DevicesView(
    viewModel: AppViewModel,
    themeController: ThemeController,
    localeStore: GlobalLocaleStore,
    middleColumnWidth: Binding<CGFloat>
) -> AnyView {
    let palette = FlxCraftPalette.resolve(themeController.resolvedTheme)
    let devices = viewModel.activeCircleMeshDevices
    let shareEnabled = (viewModel.liquidStatus?.shareEgress ?? .auto) != .off

    @MainActor func openPairSheet(joinMode: Bool) {
        viewModel.requestLocalNetworkActionFromUI {
            viewModel.pairSheetInitialJoinMode = joinMode
            viewModel.lastPairInspectResult = nil
            viewModel.pairJoinError = nil
            viewModel.isPairSheetPresented = true
            if !joinMode { flxTask { await viewModel.createPairingCode() } }
        }
    }

    return _flxBagState { bag in
        let b = bag.wrappedValue
        let selectedDevice: UnifiedMeshDevice? = (!b.s0.isEmpty ? devices.first(where: { $0.id == b.s0 }) : nil) ?? devices.first
        let isAddHovered = (b.i & 1) != 0
        let isNewCircleHovered = (b.i & 2) != 0
        let isCircleMenuHovered = (b.i & 4) != 0

        let content: AnyView
        if devices.isEmpty && viewModel.pendingPairRequests.isEmpty {
            content = DevicesZeroEmptyStateView(viewModel: viewModel, palette: palette, localeStore: localeStore, onOpenPair: openPairSheet)
        } else {
            let active = viewModel.activeSelectedCircle
            let activeTitle = (active?.isPersonal ?? true) ? localeStore.ui(_Uk.w31_circle_personal) : (active?.displayName ?? localeStore.ui(_Uk.w31_circle_personal))
            let selectedId = active?.circleId ?? "personal"
            var cItems: [FlxMenuItem] = viewModel.wave3031.circles.map { circle in
                .item(circle.isPersonal ? localeStore.ui(_Uk.w31_circle_personal) : circle.displayName, icon: circle.circleId == selectedId ? "checkmark" : nil) {
                    viewModel.wave3031.selectedCircleId = circle.circleId; bag.wrappedValue.s0 = ""
                }
            }
            cItems.append(.divider)
            cItems.append(.item(localeStore.ui(_Uk.w31_new_circle), icon: "plus") { viewModel.wave3031.isNewCircleSheetPresented = true })
            let circleDropdown = flxMenu(cItems, label: flxH2(4, palette.t(activeTitle, _fs(25, 2, 21, 1)), palette.ic("chevron.down", _fs(19, 2, 22))).flxPadH(8).flxFrame(height: 24)
                .craftBoxSurface(fill: isCircleMenuHovered ? palette.rowHoverFill : palette.inputFill, border: palette.cardBorder, radius: 7), fixed: true)
                .flxShapeRR(7).flxHover { h in bag.wrappedValue.i = h ? (bag.wrappedValue.i | 4) : (bag.wrappedValue.i & ~4) }

            let selfRow = flxH4(8,
                flxIcon("laptopcomputer", 13, .regular, palette.textSecondary).flxFrame(width: 28, height: 28).flxBox(palette, 3, 5, 7),
                flxV2(2,
                    flxH2(5, palette.t(viewModel.v1State.selfDeviceName, _fs(26, 2, 21, 1)), palette.t(V1Copy.t(localeStore, "本机"), _fs(20, 0, 22)).flxPadH(5).flxFrame(height: 17).flxBg(palette, 10, 4)),
                    flxH2(4, CraftStatusDot(color: palette.statusGreen, size: 5.5), palette.n(viewModel.v1State.selfVirtualIp, _fs(22, 0, 22, 1)))
                ),
                flxSpacer(4),
                palette.b(V1Copy.t(localeStore, "编辑"), nil, _bf(24, 8, 22, false, false)) {
                    viewModel.openMeshDeviceEditModal(selfDevice: true)
                }
            ).flxPadH(10).flxPad(.vertical, 8).flxBox(palette, 3, 5, 8)
            var listItems: [AnyView] = [selfRow]
            listItems.append(contentsOf: devices.map { device in
                _devicesListRow(device: device, isSelected: selectedDevice?.id == device.id, viewModel: viewModel, palette: palette, localeStore: localeStore) {
                    bag.wrappedValue.s0 = device.id
                }
            })
            let listContent: AnyView = flxLazyVList(spacing: 4, listItems).flxPadH(8)

            let middleCol = flxVC2(0, flxHL(6, [
                viewModel.shouldShowCircleSwitcher ? circleDropdown : palette.u(localeStore, _Uk.devices_paired_section, _fs(25, 1, 22)),
                palette.t("·", _fs(25, 1, 23)),
                flxNumericText("\(devices.count)", 12.5, .semibold, devices.isEmpty ? palette.textTertiary : palette.neutralMeta),
                flxSpacer(),
                _flxPlainBtn(flxIcon("person.2.badge.plus", 12.5, .medium, isNewCircleHovered ? palette.textPrimary : palette.textSecondary).flxFrame(width: 26, height: 26).craftBg(isNewCircleHovered ? palette.rowHoverFill : .clear, radius: 6)) {
                    viewModel.wave3031.isNewCircleSheetPresented = true
                }.flxHelp(localeStore.ui(_Uk.w31_new_circle)).flxHover { h in bag.wrappedValue.i = h ? (bag.wrappedValue.i | 2) : (bag.wrappedValue.i & ~2) },
                _flxPlainBtn(flxIcon("plus", 13.5, .medium, isAddHovered ? palette.textPrimary : palette.textSecondary).flxFrame(width: 26, height: 26).craftBg(isAddHovered ? palette.rowHoverFill : .clear, radius: 6)) {
                    openPairSheet(joinMode: false)
                }.flxHelp(localeStore.ui(_Uk.devices_pair_btn)).flxHover { h in bag.wrappedValue.i = h ? (bag.wrappedValue.i | 1) : (bag.wrappedValue.i & ~1) }
            ]).flxPad(.top, 16).flxPadH(14).flxPad(.bottom, 12), flxScroll(.vertical, indicators: false, listContent).flxClip()).flxFillBg(palette.listColumn)

            var stageCards: [AnyView] = [Wave31CircleViews.circleHeaderBar(viewModel: viewModel, palette: palette, localeStore: localeStore)]
            if let feedback = viewModel.liquidError, !feedback.isEmpty {
                stageCards.append(flxH4(8, palette.dot(30), palette.t(feedback, _fs(24, 1, 21, 1)), flxSpacer(6), _flxPlainBtn(palette.ic("xmark", _fs(20, 2, 23)).flxFrame(width: 20, height: 20)) { viewModel.liquidError = nil }).flxPadH(14).flxFrame(height: 36).craftElevatedCard(palette: palette, cornerRadius: 10))
            }
            stageCards.append(DevicesFirewallBannerCard(viewModel: viewModel, palette: palette, localeStore: localeStore))
            stageCards.append(DevicesPendingApprovalsCard(viewModel: viewModel, palette: palette, localeStore: localeStore))
            stageCards.append(DevicesSelectedDeviceCard(viewModel: viewModel, selectedDevice: selectedDevice, shareEnabled: shareEnabled, palette: palette, localeStore: localeStore, onOpenPair: openPairSheet))
            if viewModel.shouldShowCircleSwitcher || viewModel.activeSelectedCircle?.isVpnShareEnabled == true {
                stageCards.append(Wave31CircleViews.circleVpnShareCard(viewModel: viewModel, palette: palette, localeStore: localeStore))
            }
            let rightScroll = flxScroll(.vertical, indicators: false, flxVL(14, stageCards).flxPad(20)).flxClip().flxFill().flxFillBg(palette.stage)
            content = flxGeo { size in
                let metrics = ConnectLayoutMetrics.solve(detailWidth: Double(size.width), requestedMiddleWidth: Double(middleColumnWidth.wrappedValue), inspectorRequested: false)
                return flxH3(0,
                    middleCol.flxFrame(width: CGFloat(metrics.effectiveMiddleWidth)).flxFlexFrame(maxHeight: .infinity).flxClip(),
                    CraftResizableSplitDivider(width: middleColumnWidth, minWidth: 220, maxWidth: CGFloat(metrics.maxMiddleWidth), palette: palette),
                    rightScroll
                )
            }
        }
        return AnyView(content.onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
            if viewModel.firewallDiagnosis?.status == .blocked && !viewModel.isRecheckingFirewall {
                flxTask { _ = await viewModel.recheckFirewall() }
            }
        })
    }
}

@MainActor @inline(never)
private func _devicesListRow(
    device: UnifiedMeshDevice, isSelected: Bool, viewModel: AppViewModel, palette: FlxCraftPalette, localeStore: GlobalLocaleStore, onSelect: @escaping () -> Void
) -> AnyView {
    let verifiedRtt: UInt64? = device.lastRttMs.flatMap { raw in
        raw > 0 ? UInt64(raw) : (device.linkTruth.isVerified ? 1 : nil)
    }
    var devMenu: [FlxMenuItem] = []
    if device.isConnected {
        if let meshPeer = device.meshRecord {
            devMenu.append(.item(localeStore.ui(_Uk.devices_ctx_borrow_egress), icon: "arrow.triangle.branch", disabled: viewModel.isUpdatingLiquidPolicy) {
                onSelect(); flxTask { await viewModel.pinTrafficViaPeer(meshPeer) }
            })
        }
        devMenu.append(.item(localeStore.ui(_Uk.devices_ctx_probe_path), icon: "speedometer", disabled: viewModel.isResolvingLiquidRoute) {
            onSelect()
            let target = device.virtualIp.isEmpty ? device.name : device.virtualIp
            flxTask { await viewModel.resolveLiquidRoute(target: target) }
        })
        devMenu.append(.item(localeStore.ui(_Uk.devices_disconnect), icon: "bolt.slash", disabled: viewModel.isMutatingPeerLifecycle) {
            flxTask { _ = await viewModel.disconnectTrustedPeer(peerId: device.id) }
        })
    } else {
        devMenu.append(.item(localeStore.ui(_Uk.devices_reconnect), icon: "arrow.triangle.2.circlepath", disabled: viewModel.isMutatingPeerLifecycle) {
            flxTask { _ = await viewModel.reconnectTrustedPeer(peerId: device.id) }
        })
    }
    devMenu.append(.item(localeStore.ui(_Uk.devices_ctx_refresh), icon: "arrow.clockwise") { flxTask { await viewModel.fetchDevicesCollections() } })
    devMenu.append(.divider)
    devMenu.append(.item(localeStore.ui(_Uk.devices_ctx_forget), icon: "trash", destructive: true, disabled: viewModel.isMutatingPeerLifecycle) {
        if CraftConfirmDialog.confirmDestructive(
            title: localeStore.ui(_Uk.devices_forget_confirm_title),
            message: localeStore.ui(_Uk.devices_forget_confirm_body, "device", device.name),
            confirmTitle: localeStore.ui(_Uk.devices_forget_confirm_btn), cancelTitle: localeStore.ui(_Uk.add_cancel)
        ) { flxTask { _ = await viewModel.forgetTrustedPeer(peerId: device.id) } }
    })

    var inner: [AnyView] = [
        flxIcon(DevicesDisplayHelper.symbol(for: device.name), 13, .regular, device.isConnected ? palette.textSecondary : palette.textTertiary).flxFrame(width: 28, height: 28).flxBox(palette, 3, 5, 7),
        flxV2(2, flxText(device.name, 13, isSelected ? .semibold : .medium, device.isConnected ? palette.textPrimary : palette.textSecondary).flxLineLimit(1), flxH2(4, CraftStatusDot(color: DevicesDisplayHelper.statusColor(device, palette: palette), size: 5.5), palette.t(DevicesDisplayHelper.subtitleLabel(device, localeStore: localeStore), _fs(22, 0, 22, 1)))),
        flxSpacer(4)
    ]
    if device.isConnected, let rtt = verifiedRtt {
        let latDisplay: NodeLatencyDisplay = .measured(rtt)
        inner.append(flxNumericText(latencyText(for: latDisplay, localeStore: localeStore), 11.5, .regular, craftLatencyColor(for: latDisplay, palette: palette)).ltrTechnicalField())
    }
    let mainBtn = _flxPlainBtn(flxHL(10, inner).flxShapeRect(), action: onSelect)

    return _flxIntState(0) { st in
        let isHovered = (st.wrappedValue & 1) != 0
        let isMenuHovered = (st.wrappedValue & 2) != 0
        var outer: [AnyView] = [mainBtn]
        if isHovered || isMenuHovered {
            outer.append(flxMenu(devMenu, label: flxIcon("ellipsis", 11, .medium, isMenuHovered ? palette.textPrimary : palette.textSecondary)
                .flxFrame(width: 20, height: 20).craftBg(isMenuHovered ? palette.rowSelectedFill : .clear, radius: 5), fixed: true)
                .flxHelp(localeStore.ui(_Uk.devices_actions_help)).flxHover { _flxSetBit(st, 2, $0) })
        }
        return flxHL(6, outer)
            .flxPadH(10).flxPad(.vertical, 8)
            .craftBg(isSelected ? palette.rowSelectedFill : (isHovered ? palette.rowHoverFill : .clear), radius: 8).flxShapeRR(8)
            .flxHover { _flxSetBit(st, 1, $0) }
            .flxContextMenu(devMenu)
    }
}
#endif
