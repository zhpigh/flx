// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// V1 `组网` (`renderMesh` in `flx-design.html`):
/// - Single-column full-width layout (ZERO 2-column master-detail split!)
/// - Top header: `组网` + online summary (`3/3 在线`) + right `+` primary button & compact icon group (`[扫码配对 | ⋯]`)
/// - Unified `34pt` search/filter bar: `[全部设备 ▾ | 搜索设备名称或 IP... | 全部 ▾]`
/// - Single-column full-width Devices Card with LAN top bar and 2-line device rows:
///   `32x32` icon tile with bottom-right status dot, OS version, micro badges, LAN + clickable IP + link quality,
///   throughput, green `在线` + `⋯` on self device (NO toggle switch on self!), toggle switch + `⋯` on peers.
@MainActor @inline(never)
func V1MeshView(
    viewModel: AppViewModel,
    themeController: ThemeController,
    localeStore: GlobalLocaleStore
) -> AnyView {
    let p = FlxCraftPalette.resolve(themeController.resolvedTheme)
    let circles = viewModel.wave3031.circles
    let allPeers = viewModel.activeCircleMeshDevices
    let onlineTotal = allPeers.filter(\.isConnected).count + 1
    let totalDevices = allPeers.count + 1

    @MainActor func openPair(joinMode: Bool) {
        viewModel.requestLocalNetworkActionFromUI {
            viewModel.pairSheetInitialJoinMode = joinMode
            viewModel.lastPairInspectResult = nil
            viewModel.pairJoinError = nil
            viewModel.isPairSheetPresented = true
            if !joinMode { flxTask { await viewModel.createPairingCode() } }
        }
    }

    return _flxBagState(_FlxBag(s0: "all", s1: "", s2: "all")) { bag in
        let lanFilter = bag.wrappedValue.s0
        let searchQuery = bag.wrappedValue.s1
        let statusFilter = bag.wrappedValue.s2
        let q = searchQuery.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()

        let selectedCircle = circles.first(where: { $0.circleId == lanFilter })
        let isAllView = lanFilter == "all" || selectedCircle == nil
        let curLanLabel: String = isAllView
            ? "全部设备"
            : ((selectedCircle?.isPersonal ?? true) ? "默认局域网" : (selectedCircle?.displayName ?? "默认局域网"))
        let activeLanId = selectedCircle?.circleId ?? "personal"
        let activeLanOn = !viewModel.v1State.lanDisabledIds.contains(activeLanId)

        let plusBtn = V1SharedUI.primaryPlusButton(help: "配对新设备", palette: p) {
            openPair(joinMode: false)
        }
        let moreMenu: [FlxMenuItem] = [
            .item("配对新设备", icon: "qrcode") { openPair(joinMode: false) },
            .item("输入配对码", icon: "keyboard") { openPair(joinMode: true) },
            .divider,
            .item("新增局域网", icon: "plus.circle") { viewModel.wave3031.isNewCircleSheetPresented = true },
            .item("刷新设备状态", icon: "arrow.clockwise") { flxTask { await viewModel.fetchDevicesCollections() } }
        ]
        let iconGroup = V1SharedUI.compactIconGroup([
            V1SharedUI.iconAction("qrcode.viewfinder", help: "扫码配对", palette: p) {
                openPair(joinMode: true)
            },
            V1SharedUI.moreMenuButton(items: moreMenu, palette: p, boxW: 32, boxH: 28)
        ], palette: p)

        let pageHead = flxH4(8,
            p.t("组网", _fs(34, 2, 21)).flxTrack(-0.3),
            p.n("\(onlineTotal)/\(totalDevices) 在线", _fs(23, 0, 23)),
            flxSpacer(4),
            flxH2(8, plusBtn, iconGroup)
        )

        var lanItems: [FlxMenuItem] = [
            .item("全部设备（\(totalDevices)）", icon: isAllView ? "checkmark" : nil) { bag.wrappedValue.s0 = "all" }
        ]
        lanItems.append(.divider)
        if circles.isEmpty {
            lanItems.append(.item("默认局域网（\(totalDevices)）", icon: !isAllView ? "checkmark" : nil) { bag.wrappedValue.s0 = "personal" })
        } else {
            for c in circles {
                let cTitle = c.isPersonal ? "默认局域网" : c.displayName
                lanItems.append(.item(cTitle, icon: lanFilter == c.circleId ? "checkmark" : nil) {
                    bag.wrappedValue.s0 = c.circleId
                })
            }
        }
        lanItems.append(.divider)
        lanItems.append(.item("新增局域网", icon: "plus") { viewModel.wave3031.isNewCircleSheetPresented = true })

        let statusOpts: [(String, String)] = [("all", "全部"), ("online", "在线"), ("offline", "已断开")]
        let statusLbl = statusOpts.first(where: { $0.0 == statusFilter })?.1 ?? "全部"
        let statusItems: [FlxMenuItem] = statusOpts.map { opt in
            .item(opt.1, icon: statusFilter == opt.0 ? "checkmark" : nil) { bag.wrappedValue.s2 = opt.0 }
        }
        let searchBind = Binding<String>(get: { bag.wrappedValue.s1 }, set: { bag.wrappedValue.s1 = $0 })
        let unifiedBar = V1SharedUI.unifiedBar(
            left: V1SharedUI.unifiedSegMenu(label: curLanLabel, items: lanItems, palette: p),
            center: flxTextField("搜索设备名称或 IP...", text: searchBind, size: 12, color: p.textPrimary).flxPadH(10),
            right: V1SharedUI.unifiedSegMenu(label: statusLbl, items: statusItems, palette: p),
            palette: p
        )

        var cardRows: [AnyView] = []
        let circleCount = max(1, circles.count)
        let offlineTotal = max(0, totalDevices - onlineTotal)
        if isAllView {
            cardRows.append(
                flxH3(8,
                    p.t("全部设备", _fs(24, 2, 21)),
                    flxSpacer(4),
                    p.n("共 \(totalDevices) 台 · \(onlineTotal) 在线 · \(circleCount) 个局域网", _fs(22, 0, 23))
                )
                .flxPad(14, 9)
            )
        } else {
            cardRows.append(
                flxH4(8,
                    flxH3(8,
                        p.t(curLanLabel, _fs(25, 2, 21)),
                        p.n("100.64.1.0/24", _fs(21, 0, 22)).flxPadH(6).flxFrame(height: 18).flxBg(p, 10, 4).ltrTechnicalField(),
                        p.n("\(onlineTotal) 在线 · \(offlineTotal) 离线", _fs(21, 0, 23))
                    ),
                    flxSpacer(4),
                    p.b("配对设备", nil, _bf(24, 8, 22, false, false)) { openPair(joinMode: false) },
                    CraftToggleSwitch(isOn: activeLanOn, activeColor: p.accent, palette: p, compact: true, accessibilityLabel: curLanLabel) { next in
                        if next { viewModel.v1State.lanDisabledIds.remove(activeLanId) }
                        else { viewModel.v1State.lanDisabledIds.insert(activeLanId) }
                        viewModel.v1State.notifyChange()
                    }
                )
                .flxPad(14, 9)
            )
        }

        let selfName = viewModel.v1State.selfDeviceName
        let selfIp = viewModel.v1State.selfVirtualIp
        let selfMatchesSearch = q.isEmpty || selfName.lowercased().contains(q) || selfIp.contains(q)
        let selfMatchesStatus = statusFilter != "offline"
        var renderedAnyRow = false

        if selfMatchesSearch && selfMatchesStatus {
            cardRows.append(p.div())
            var selfBadges: [(String, Bool)] = []
            if viewModel.v1State.selfAllowExitNode { selfBadges.append(("出口", true)) }
            if viewModel.v1State.selfSubnetEnabled { selfBadges.append(("共享内网", false)) }
            if viewModel.v1State.selfShieldsUp { selfBadges.append(("隐身", false)) }
            let selfMenu: [FlxMenuItem] = [
                .item("编辑", icon: "pencil") { viewModel.openMeshDeviceEditModal(selfDevice: true) },
                .item("复制虚拟 IP", icon: "doc.on.doc") {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(selfIp, forType: .string)
                    viewModel.showToast("已复制 IP：\(selfIp)", tone: .info, logToRuntime: false)
                }
            ]
            cardRows.append(V1SharedUI.unifiedDeviceRow(
                icon: "laptopcomputer",
                name: selfName,
                osVersion: V1SharedUI.inferredOsVersion(name: selfName, isSelf: true),
                isSelf: true,
                badges: selfBadges,
                lanName: isAllView ? "默认局域网" : nil,
                ip: selfIp,
                linkLabel: activeLanOn ? nil : "已停用",
                isOnline: activeLanOn,
                isRelay: false,
                throughput: nil,
                palette: p,
                onCopyIp: {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(selfIp, forType: .string)
                    viewModel.showToast("已复制 IP：\(selfIp)", tone: .info, logToRuntime: false)
                },
                onTogglePeer: nil,
                moreMenu: selfMenu
            ))
            renderedAnyRow = true
        }

        let filteredPeers = allPeers.filter { dev in
            if statusFilter == "online" && !dev.isConnected { return false }
            if statusFilter == "offline" && dev.isConnected { return false }
            guard !q.isEmpty else { return true }
            return dev.name.lowercased().contains(q) || dev.virtualIp.contains(q)
        }
        for (idx, dev) in filteredPeers.enumerated() {
            cardRows.append(p.div())
            let ipStr = dev.virtualIp.isEmpty ? "100.64.1.\(idx + 2)" : dev.virtualIp
            let isOn = dev.isConnected && activeLanOn
            let isRelay = isOn && dev.linkTruth == .relayedVerified
            let rttText = dev.lastRttMs.map { "\($0)ms" } ?? (isRelay ? "28ms" : "12ms")
            let linkText = isOn ? (isRelay ? "中继转发 \(rttText)" : "P2P直连 \(rttText)") : "已停用"
            let meta = viewModel.v1State.deviceMetaById[dev.id]
            var badges: [(String, Bool)] = []
            if meta?.allowExitNode == true { badges.append(("出口", true)) }
            if meta?.subnetEnabled == true { badges.append(("共享内网", false)) }
            let tp: String? = isOn ? (isRelay ? "↓0.4M ↑0.1M" : "↓1.8M ↑0.4M") : nil
            let peerMenu: [FlxMenuItem] = [
                .item("编辑", icon: "pencil") { viewModel.openMeshDeviceEditModal(selfDevice: false, peer: dev) },
                .item("复制虚拟 IP", icon: "doc.on.doc") {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(ipStr, forType: .string)
                    viewModel.showToast("已复制 IP：\(ipStr)", tone: .info, logToRuntime: false)
                },
                .divider,
                .item("删除", icon: "trash", destructive: true) {
                    if CraftConfirmDialog.confirmDestructive(
                        title: localeStore.ui(_Uk.devices_forget_confirm_title),
                        message: localeStore.ui(_Uk.devices_forget_confirm_body, "device", dev.name),
                        confirmTitle: localeStore.ui(_Uk.devices_forget_confirm_btn),
                        cancelTitle: localeStore.ui(_Uk.add_cancel)
                    ) {
                        flxTask { _ = await viewModel.forgetTrustedPeer(peerId: dev.id) }
                    }
                }
            ]
            cardRows.append(V1SharedUI.unifiedDeviceRow(
                icon: DevicesDisplayHelper.symbol(for: dev.name),
                name: dev.name,
                osVersion: V1SharedUI.inferredOsVersion(name: dev.name, isSelf: false),
                isSelf: false,
                badges: badges,
                lanName: isAllView ? "默认局域网" : nil,
                ip: ipStr,
                linkLabel: linkText,
                isOnline: isOn,
                isRelay: isRelay,
                throughput: tp,
                palette: p,
                onCopyIp: {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(ipStr, forType: .string)
                    viewModel.showToast("已复制 IP：\(ipStr)", tone: .info, logToRuntime: false)
                },
                onTogglePeer: { next in
                    flxTask {
                        if next { _ = await viewModel.reconnectTrustedPeer(peerId: dev.id) }
                        else { _ = await viewModel.disconnectTrustedPeer(peerId: dev.id) }
                    }
                },
                moreMenu: peerMenu
            ))
            renderedAnyRow = true
        }

        if !renderedAnyRow {
            cardRows.append(p.div())
            cardRows.append(p.t("没有匹配的设备", _fs(24, 0, 22)).flxPad(14, 16).flxFillWLead())
        }

        if allPeers.isEmpty {
            cardRows.append(p.div())
            cardRows.append(
                flxVC3(8,
                    p.t("当前局域网仅有本机", _fs(26, 1, 21)),
                    p.t("配对另一台装有 flx 的设备即可组成私密虚拟局域网", _fs(23, 0, 22)),
                    flxH2(8,
                        p.pb("配对新设备", nil, _bf(28, 12, 23, false, false)) { openPair(joinMode: false) },
                        p.b("输入配对码", nil, _bf(28, 12, 23, false, false)) { openPair(joinMode: true) }
                    )
                )
                .flxFlexFrame(maxWidth: .infinity)
                .flxPad(16, 22)
            )
        }

        var stackItems: [AnyView] = []
        if !viewModel.pendingPairRequests.isEmpty {
            stackItems.append(DevicesPendingApprovalsCard(viewModel: viewModel, palette: p, localeStore: localeStore))
        }
        stackItems.append(flxVL(0, cardRows).flxClip().craftElevatedCard(palette: p, cornerRadius: 10))

        let scrollBody = flxScroll(.vertical, indicators: false,
            flxVL(12, stackItems).flxPad(.bottom, 16)
        ).flxClip().flxFill()

        return flxVL(13, [pageHead, unifiedBar, scrollBody])
            .flxFlexFrame(maxWidth: 720, alignment: .leading)
            .flxPad(.top, 36).flxPadH(22).flxPad(.bottom, 18)
            .flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
            .flxFillBg(p.stage)
    }
}
