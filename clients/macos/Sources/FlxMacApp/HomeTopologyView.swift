// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Pure-SwiftUI V1 interactive Network Topology view toggled from Home top bar (`总览 | 拓扑`).
/// Pure-neutral mirrored dual-theme, `0.5pt` hairlines, zero shadows, zero infinite animations.
@MainActor @inline(never)
func HomeTopologyView(
    viewModel: AppViewModel,
    palette p: FlxCraftPalette,
    localeStore: GlobalLocaleStore
) -> AnyView {
    let isProxyOn = viewModel.isProtectedActive
    let exitName = isProxyOn ? viewModel.homeExitDisplayName() : "系统原生直连"
    let exitNode = viewModel.effectiveDefaultExitNode
    let exitLat: String = {
        guard isProxyOn, let node = exitNode, !node.isBuiltin else { return "—" }
        return latencyText(for: viewModel.latencyDisplay(for: node), localeStore: localeStore)
    }()
    let peers = viewModel.activeCircleMeshDevices
    let selfName = viewModel.v1State.selfDeviceName
    let selfIp = viewModel.v1State.selfVirtualIp

    return _flxBagState(_FlxBag(i: 100, s0: "self")) { bag in
        let zoomPct = max(70, min(140, bag.wrappedValue.i))
        let scale = CGFloat(zoomPct) / 100.0
        let selectedId = bag.wrappedValue.s0

        func topoNodeCard(id: String, icon: String, title: String, subtitle: String, dot: Color, action: @escaping () -> Void) -> AnyView {
            let sel = selectedId == id
            return _flxPlainBtn(
                flxH3(8,
                    p.ic(icon, _fs(28, 1, 21)).flxFrame(width: 28, height: 28).flxBox(p, 4, 5, 7),
                    flxV2(2,
                        flxH2(5, p.t(title, _fs(25, 2, 21, 1)), CraftStatusDot(color: dot, size: 5.5)),
                        p.n(subtitle, _fs(21, 0, 22, 1))
                    ),
                    flxSpacer(0)
                )
                .flxPad(10, 9).flxFrame(width: 176)
                .craftBoxSurface(fill: p.cardSurface, border: sel ? p.textPrimary : p.cardBorder, radius: 10, lineWidth: sel ? 1.0 : 0.5)
                .flxShapeRR(10),
                action: action
            )
        }

        let peerCards: [AnyView] = peers.isEmpty
            ? [topoNodeCard(id: "add-peer", icon: "plus", title: "添加组网设备", subtitle: "点击配对新设备", dot: p.textTertiary) {
                viewModel.openQuickPairSheet(joinMode: false)
            }]
            : Array(peers.prefix(3).map { dev in
                topoNodeCard(
                    id: dev.id,
                    icon: DevicesDisplayHelper.symbol(for: dev.name),
                    title: dev.name,
                    subtitle: dev.virtualIp.isEmpty ? DevicesDisplayHelper.subtitleLabel(dev, localeStore: localeStore) : dev.virtualIp,
                    dot: DevicesDisplayHelper.statusColor(dev, palette: p)
                ) { bag.wrappedValue.s0 = dev.id }
            })

        let leftCol = flxVL(10, peerCards)
        let centerSelf = topoNodeCard(
            id: "self",
            icon: "laptopcomputer",
            title: selfName,
            subtitle: "本机 · \(selfIp)",
            dot: p.statusGreen
        ) { bag.wrappedValue.s0 = "self" }
        let rightExit = flxVL(10, [
            topoNodeCard(
                id: "exit",
                icon: "globe",
                title: exitName,
                subtitle: isProxyOn ? "代理出口 · \(exitLat)" : "直连出口",
                dot: isProxyOn ? p.statusGreen : p.textTertiary
            ) { bag.wrappedValue.s0 = "exit" },
            topoNodeCard(
                id: "direct",
                icon: "network",
                title: "互联网直连",
                subtitle: viewModel.status?.mode == .global ? "全局代理模式" : "国内/局域网直连",
                dot: p.textSecondary
            ) { bag.wrappedValue.s0 = "direct" }
        ])

        let connector = Rectangle().fill(p.hairline).flxFrame(width: 36, height: 0.5)
        let graph = flxH5(0, leftCol, connector, centerSelf, connector, rightExit)
            .scaleEffect(scale)
            .flxFill()

        let zoomBar = flxH3(0,
            _flxPlainBtn(p.t("-", _fs(24, 1, 22)).flxFrame(width: 26, height: 24)) {
                bag.wrappedValue.i = max(70, zoomPct - 10)
            },
            _flxPlainBtn(p.n("\(zoomPct)%", _fs(21, 1, 21)).flxPadH(8).flxFrame(height: 24)) {
                bag.wrappedValue.i = 100
            },
            _flxPlainBtn(p.t("+", _fs(24, 1, 22)).flxFrame(width: 26, height: 24)) {
                bag.wrappedValue.i = min(140, zoomPct + 10)
            }
        ).craftBoxSurface(fill: p.cardSurface, border: p.borderStrong, radius: 7, lineWidth: 0.5)

        let inspTitle: String
        let inspActionTitle: String
        let inspAction: () -> Void
        if selectedId == "exit" {
            inspTitle = "代理出口：\(exitName)"
            inspActionTitle = "管理节点"
            inspAction = { viewModel.openProxySubTab(.subs) }
        } else if selectedId == "direct" {
            inspTitle = "分流策略：\(localeStore.ui("home.mode.\((viewModel.status?.mode ?? .rule).rawValue)"))"
            inspActionTitle = "查看规则"
            inspAction = { viewModel.openProxySubTab(.rules) }
        } else if selectedId == "self" {
            inspTitle = "本机：\(selfName) (\(selfIp))"
            inspActionTitle = "本机设置"
            inspAction = { viewModel.openMeshDeviceEditModal(selfDevice: true) }
        } else {
            let peer = peers.first { $0.id == selectedId }
            inspTitle = "组网设备：\(peer?.name ?? "未选择")"
            inspActionTitle = "编辑设备"
            inspAction = {
                if let peer { viewModel.openMeshDeviceEditModal(selfDevice: false, peer: peer) }
                else { viewModel.selectPage(.devices) }
            }
        }

        let bottomStrip = flxH4(10,
            zoomBar,
            flxSpacer(8),
            p.t(inspTitle, _fs(23, 1, 22, 1)),
            p.b(inspActionTitle, nil, _bf(26, 10, 22, false, false), inspAction)
        ).flxPad(16, 12)

        return flxV2(0, graph, bottomStrip)
            .flxFill()
            .flxFillBg(p.stage)
    }
}
