// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Full-bleed V1 interactive Network Topology view (`renderTopology` in `flx-design.html`):
/// - Edge-to-edge canvas with floating top header + right-aligned link legend (`畅通 / 偏弱 / 无流量`)
/// - Smooth Bezier connectors + subtle mono throughput pills (`↓1.8M ↑0.4M`) along active links
/// - Compact floating bottom-left zoom/reset control (`− | 100% | + | 复位`)
/// - Clicking ANY node (self, peer, proxy exit, direct) directly opens its edit modal or management view
/// - ZERO bottom `本机：... [本机设置]` bar!
@MainActor @inline(never)
func HomeTopologyView(
    viewModel: AppViewModel,
    palette p: FlxCraftPalette,
    localeStore: GlobalLocaleStore,
    headerOverlay: AnyView
) -> AnyView {
    let L: (String) -> String = { V1Copy.t(localeStore, $0) }
    let isProxyOn = viewModel.isProtectedActive
    let curMode = viewModel.status?.mode ?? .rule
    let exitName = isProxyOn ? viewModel.homeExitDisplayName() : L("系统原生直连")
    let exitNode = viewModel.effectiveDefaultExitNode
    let exitLat: String = {
        guard isProxyOn, let node = exitNode, !node.isBuiltin else { return "—" }
        return latencyText(for: viewModel.latencyDisplay(for: node), localeStore: localeStore)
    }()
    let peers = viewModel.activeCircleMeshDevices
    let selfName = viewModel.v1State.selfDeviceName
    let selfIp = viewModel.v1State.selfVirtualIp
    let downSpd = _compactTopoSpeed(viewModel.trafficStats.downBps)
    let upSpd = _compactTopoSpeed(viewModel.trafficStats.upBps)

    return _flxIntState(100) { zoomState in
        let zoomPct = max(70, min(140, zoomState.wrappedValue))
        let scale = CGFloat(zoomPct) / 100.0
        let cardW: CGFloat = 212
        let cardH: CGFloat = 50
        let rowGap: CGFloat = 14

        @MainActor func nodeCard(
            icon: String,
            title: String,
            sub: String,
            dot: Color,
            accentBorder: Color? = nil,
            dimmed: Bool = false,
            action: @escaping () -> Void
        ) -> AnyView {
            _flxHoverState { hovered in
                let borderCol = accentBorder ?? (hovered ? p.textPrimary : p.cardBorder)
                let borderW: CGFloat = accentBorder != nil ? 1.0 : 0.5
                return _flxPlainBtn(
                    flxH3(9,
                        V1SharedUI.deviceIconTile(symbol: icon, isOnline: !dimmed, dotColor: dot, palette: p, tileSize: 28),
                        flxV2(2,
                            p.t(title, _fs(24, 2, dimmed ? 22 : 21, 1)),
                            p.n(sub, _fs(20, 0, 23, 5))
                        ),
                        flxSpacer(0)
                    )
                    .flxPad(10, 8)
                    .flxFrame(width: cardW, height: cardH)
                    .craftBoxSurface(fill: p.cardSurface, border: borderCol, radius: 9, lineWidth: borderW)
                    .flxOpacity(dimmed ? 0.65 : 1.0)
                    .flxShapeRR(9),
                    action: action
                )
            }
        }

        func speedTag(_ text: String, color: Color) -> AnyView {
            flxNumericText(text, 9.5, .medium, color)
                .flxPadH(6).flxFrame(height: 17)
                .craftBoxSurface(fill: p.cardSurface, border: color.opacity(0.45), radius: 8.5, lineWidth: 0.5)
                .ltrTechnicalField()
        }

        func bezierBridge(
            count: Int,
            fanFromRight: Bool,
            colors: [Color],
            dashed: [Bool],
            pillText: String?,
            pillColor: Color,
            topInset: CGFloat = 0,
            wireWidth: CGFloat = 88
        ) -> AnyView {
            let n = max(1, count)
            let totalH = topInset + CGFloat(n) * cardH + CGFloat(max(0, n - 1)) * rowGap
            let canvas = AnyView(
                Canvas { ctx, sz in
                    let midY = sz.height * 0.5
                    for idx in 0..<n {
                        let y = topInset + CGFloat(idx) * (cardH + rowGap) + cardH * 0.5
                        var path = Path()
                        if fanFromRight {
                            path.move(to: CGPoint(x: 0, y: y))
                            path.addCurve(
                                to: CGPoint(x: sz.width, y: midY),
                                control1: CGPoint(x: sz.width * 0.52, y: y),
                                control2: CGPoint(x: sz.width * 0.48, y: midY)
                            )
                        } else {
                            path.move(to: CGPoint(x: 0, y: midY))
                            path.addCurve(
                                to: CGPoint(x: sz.width, y: y),
                                control1: CGPoint(x: sz.width * 0.52, y: midY),
                                control2: CGPoint(x: sz.width * 0.48, y: y)
                            )
                        }
                        let col = idx < colors.count ? colors[idx] : p.borderStrong
                        let isDash = idx < dashed.count ? dashed[idx] : false
                        let style = isDash
                            ? StrokeStyle(lineWidth: 1.25, lineCap: .round, dash: [4, 3.5])
                            : StrokeStyle(lineWidth: 1.5, lineCap: .round)
                        ctx.stroke(path, with: .color(col), style: style)
                    }
                }
                .frame(width: wireWidth, height: totalH)
            )
            if let pillText, !pillText.isEmpty {
                return flxZList(alignment: .center, [canvas, speedTag(pillText, color: pillColor)])
            }
            return canvas
        }

        let peerCards: [AnyView] = peers.isEmpty
            ? [nodeCard(icon: "plus", title: L("设备组网"), sub: L("点击配对新设备"), dot: p.textTertiary) {
                viewModel.openQuickPairSheet(joinMode: false)
            }]
            : Array(peers.prefix(3).map { dev in
                let isRelay = dev.isConnected && dev.linkTruth == .relayedVerified
                let dot = !dev.isConnected ? p.textTertiary : (isRelay ? p.statusAmber : p.statusGreen)
                return nodeCard(
                    icon: DevicesDisplayHelper.symbol(for: dev.name),
                    title: dev.name,
                    sub: dev.virtualIp.isEmpty ? "100.64.1.2" : dev.virtualIp,
                    dot: dot
                ) {
                    viewModel.openMeshDeviceEditModal(selfDevice: false, peer: dev)
                }
            })

        let leftColors: [Color] = peers.isEmpty
            ? [p.borderStrong]
            : peers.prefix(3).map { dev in
                guard dev.isConnected else { return p.borderStrong }
                return dev.linkTruth == .relayedVerified ? p.statusAmber : p.statusGreen
            }
        let leftDashed: [Bool] = peers.isEmpty ? [true] : peers.prefix(3).map { !$0.isConnected }
        let hasActivePeer = peers.contains(where: \.isConnected)
        let leftWire = bezierBridge(
            count: peerCards.count,
            fanFromRight: true,
            colors: leftColors,
            dashed: leftDashed,
            pillText: hasActivePeer ? "↓1.8M ↑0.4M" : nil,
            pillColor: p.statusGreen,
            topInset: 24,
            wireWidth: 92
        )
        .flxPad(.leading, -10)

        let centerSelf = nodeCard(
            icon: "laptopcomputer",
            title: selfName,
            sub: V1Copy.f(localeStore, "{0} · 本机", selfIp),
            dot: p.statusGreen,
            accentBorder: p.statusGreen
        ) {
            viewModel.openMeshDeviceEditModal(selfDevice: true)
        }

        let proxyCol = isProxyOn ? V1SharedUI.proxyModeTint(curMode, palette: p) : p.borderStrong
        let directCol = (!isProxyOn || curMode != .global) ? p.statusGreen : p.borderStrong
        let rightWire = bezierBridge(
            count: 2,
            fanFromRight: false,
            colors: [proxyCol, directCol],
            dashed: [!isProxyOn || curMode == .direct, isProxyOn && curMode == .global],
            pillText: isProxyOn ? "↓\(downSpd) ↑\(upSpd)" : nil,
            pillColor: proxyCol
        )

        let rightCol = flxVL(rowGap, [
            nodeCard(
                icon: "paperplane",
                title: isProxyOn ? exitName : L("代理已关闭"),
                sub: isProxyOn ? V1Copy.f(localeStore, "代理出口 · {0}", exitLat) : L("启用后自动分流"),
                dot: isProxyOn ? proxyCol : p.textTertiary,
                dimmed: !isProxyOn
            ) {
                viewModel.openProxySubTab(.subs)
            },
            nodeCard(
                icon: "network",
                title: L("互联网直连"),
                sub: isProxyOn ? L(curMode == .global ? "全局代理模式" : "规则直连分流") : L("当前全部流量直连"),
                dot: directCol
            ) {
                viewModel.openProxySubTab(.rules)
            }
        ])

        let lanTag = p.n(L("默认局域网 · 100.64.1.0/24"), _fs(20, 0, 23, 13))
            .flxPad(.leading, 4)
        let leftGroupBg: Color = p.isDark ? Color(hex: 0x141414) : Color(hex: 0xF3F3F3)
        let leftGroup = flxV2(8, lanTag, flxVL(rowGap, peerCards))
            .flxPad(10)
            .craftBoxSurface(fill: leftGroupBg, border: p.cardBorder, radius: 11, lineWidth: 0.5)

        let graph = flxH5(0, leftGroup, leftWire, centerSelf, rightWire, rightCol)
            .scaleEffect(scale)
            .flxPad(.top, 42)
            .flxFill()

        let legend = flxH4(10,
            flxSpacer(4),
            flxH2(4, CraftStatusDot(color: p.statusGreen, size: 5.5), p.t(L("畅通"), _fs(21, 0, 23))),
            flxH2(4, CraftStatusDot(color: p.statusAmber, size: 5.5), p.t(L("偏弱"), _fs(21, 0, 23))),
            flxH2(4, CraftStatusDot(color: p.textTertiary, size: 5.5), p.t(L("无流量"), _fs(21, 0, 23)))
        )

        let topFloating = flxV2(7, headerOverlay, legend)
            .flxFlexFrame(maxWidth: 720, alignment: .leading)
            .flxPad(.top, 36).flxPadH(22)
            .flxFlexFrame(maxWidth: .infinity, alignment: .center)

        let vDiv = flxVDivider(p.hairline, height: 14)
        let zoomFloating = flxHL(0, [
            _flxPlainBtn(p.t("−", _fs(24, 1, 22)).flxFrame(width: 26, height: 26)) {
                zoomState.wrappedValue = max(70, zoomPct - 10)
            }.flxHelp(L("缩小")),
            vDiv,
            _flxPlainBtn(p.n("\(zoomPct)%", _fs(21, 1, 21)).flxPadH(8).flxFrame(height: 26)) {
                zoomState.wrappedValue = 100
            }.flxHelp(L("点击复位缩放")),
            vDiv,
            _flxPlainBtn(p.t("+", _fs(24, 1, 22)).flxFrame(width: 26, height: 26)) {
                zoomState.wrappedValue = min(140, zoomPct + 10)
            }.flxHelp(L("放大")),
            vDiv,
            _flxPlainBtn(p.t(L("复位"), _fs(21, 0, 22)).flxPadH(8).flxFrame(height: 26)) {
                zoomState.wrappedValue = 100
            }.flxHelp(L("复位视角"))
        ])
        .craftBoxSurface(fill: p.cardSurface, border: p.borderStrong, radius: 8, lineWidth: 0.5)
        .flxPad(16)

        return graph
            .flxFill()
            .flxFillBg(p.stage)
            .flxOverlay(alignment: .top, topFloating)
            .flxOverlay(alignment: .bottomLeading, zoomFloating)
    }
}

private func _compactTopoSpeed(_ bps: UInt64) -> String {
    let mb = Double(bps) / (1024.0 * 1024.0)
    if mb >= 0.1 { return String(format: "%.1fM", mb) }
    let kb = Double(bps) / 1024.0
    if kb >= 1.0 { return String(format: "%.0fK", kb) }
    return "0.1M"
}
