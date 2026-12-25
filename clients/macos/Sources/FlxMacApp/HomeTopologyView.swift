// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// Full-bleed V1 interactive Network Topology view (`renderTopology` in `flx-design.html`):
/// - Drag blank canvas to pan (`.openHand` / `.closedHand`), scroll wheel / trackpad pinch zooms `50%...200%`
/// - Drag LAN box or any individual node card freely with live-updating cubic Bezier connectors + speed pills
/// - Clicking ANY node (without dragging) opens its edit modal or management view
/// - Clicking `100%` or `复位` resets zoom, pan offset, and all node drag offsets
@MainActor @inline(never)
func HomeTopologyView(
    viewModel: AppViewModel,
    palette p: FlxCraftPalette,
    localeStore: GlobalLocaleStore,
    headerOverlay: AnyView
) -> AnyView {
    AnyView(_HomeTopologyInteractiveView(
        viewModel: viewModel,
        palette: p,
        localeStore: localeStore,
        headerOverlay: headerOverlay
    ))
}

private struct _TopoPeerSpec {
    let key: String
    let icon: String
    let title: String
    let sub: String
    let dot: Color
    let wireColor: Color
    let dashed: Bool
    let action: () -> Void
}

private struct _HomeTopologyInteractiveView: View {
    @Environment(\.displayScale) private var displayScale
    @ObservedObject var viewModel: AppViewModel
    let palette: FlxCraftPalette
    @ObservedObject var localeStore: GlobalLocaleStore
    let headerOverlay: AnyView

    @State private var transform = FlxTopologyTransform()
    @State private var panStart: CGSize? = nil
    @State private var draggingNodeKey: String? = nil
    @State private var nodeDragStart: CGSize = .zero
    @State private var hoveredKey: String? = nil

    private let stageW: CGFloat = 860
    private let stageH: CGFloat = 380
    private let cardW: CGFloat = 212
    private let cardH: CGFloat = 50
    private let rowGap: CGFloat = 14

    private func L(_ s: String) -> String { V1Copy.t(localeStore, s) }

    var body: some View {
        let p = palette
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

        let inactiveWire: Color = p.borderStrong.opacity(flxHairlineOpticalScale(displayScale))
        let peerSpecs: [_TopoPeerSpec] = peers.isEmpty
            ? [_TopoPeerSpec(
                key: "peer:empty", icon: "plus", title: L("设备组网"), sub: L("点击配对新设备"),
                dot: p.textTertiary, wireColor: inactiveWire, dashed: true,
                action: { viewModel.openQuickPairSheet(joinMode: false) }
            )]
            : peers.prefix(3).enumerated().map { idx, dev in
                let isRelay = dev.isConnected && dev.linkTruth == .relayedVerified
                let dot = !dev.isConnected ? p.textTertiary : (isRelay ? p.statusAmber : p.statusGreen)
                return _TopoPeerSpec(
                    key: "peer:\(idx)", icon: DevicesDisplayHelper.symbol(for: dev.name),
                    title: dev.name, sub: dev.virtualIp.isEmpty ? "100.64.1.2" : dev.virtualIp,
                    dot: dot, wireColor: !dev.isConnected ? inactiveWire : (isRelay ? p.statusAmber.opacity(0.82) : p.statusGreen.opacity(0.82)),
                    dashed: !dev.isConnected,
                    action: { viewModel.openMeshDeviceEditModal(selfDevice: false, peer: dev) }
                )
            }

        let lanW: CGFloat = cardW + 20
        let lanH: CGFloat = 42 + CGFloat(peerSpecs.count) * cardH + CGFloat(max(0, peerSpecs.count - 1)) * rowGap
        let lanOff = transform.offset(for: "lan")
        let lanCenter = CGPoint(x: 126 + lanOff.width, y: 190 + lanOff.height)
        let lanTop = lanCenter.y - lanH * 0.5
        let peerCenters: [CGPoint] = peerSpecs.enumerated().map { idx, spec in
            let off = transform.offset(for: spec.key)
            let baseY = lanTop + 32 + CGFloat(idx) * (cardH + rowGap) + cardH * 0.5
            return CGPoint(x: lanCenter.x + off.width, y: baseY + off.height)
        }
        let selfOff = transform.offset(for: "self")
        let selfCenter = CGPoint(x: 430 + selfOff.width, y: 190 + selfOff.height)
        let proxyOff = transform.offset(for: "proxy")
        let proxyCenter = CGPoint(x: 734 + proxyOff.width, y: 158 + proxyOff.height)
        let directOff = transform.offset(for: "direct")
        let directCenter = CGPoint(x: 734 + directOff.width, y: 222 + directOff.height)

        let proxyCol = isProxyOn ? V1SharedUI.proxyModeTint(curMode, palette: p).opacity(0.82) : inactiveWire
        let directCol = (!isProxyOn || curMode != .global) ? p.statusGreen.opacity(0.82) : inactiveWire
        let hasActivePeer = peers.contains(where: \.isConnected)
        let leftPillMid = peerCenters.first.map {
            CGPoint(x: ($0.x + cardW * 0.5 + selfCenter.x - cardW * 0.5) * 0.5, y: ($0.y + selfCenter.y) * 0.5)
        }
        let rightPillMid = CGPoint(
            x: (selfCenter.x + cardW * 0.5 + proxyCenter.x - cardW * 0.5) * 0.5,
            y: (selfCenter.y + proxyCenter.y) * 0.5
        )
        let leftGroupBg: Color = p.isDark ? Color(hex: 0x141414) : Color(hex: 0xF3F3F3)

        let graphLayer = ZStack {
            // Live Bezier wire layer updating on every drag frame
            Canvas { ctx, _ in
                for (idx, spec) in peerSpecs.enumerated() {
                    let from = CGPoint(x: peerCenters[idx].x + cardW * 0.5, y: peerCenters[idx].y)
                    let to = CGPoint(x: selfCenter.x - cardW * 0.5, y: selfCenter.y)
                    _strokeTopoBezier(&ctx, from: from, to: to, color: spec.wireColor, dashed: spec.dashed)
                }
                let selfRight = CGPoint(x: selfCenter.x + cardW * 0.5, y: selfCenter.y)
                _strokeTopoBezier(
                    &ctx, from: selfRight,
                    to: CGPoint(x: proxyCenter.x - cardW * 0.5, y: proxyCenter.y),
                    color: proxyCol, dashed: !isProxyOn || curMode == .direct
                )
                _strokeTopoBezier(
                    &ctx, from: selfRight,
                    to: CGPoint(x: directCenter.x - cardW * 0.5, y: directCenter.y),
                    color: directCol, dashed: isProxyOn && curMode == .global
                )
            }
            .frame(width: stageW, height: stageH)
            .allowsHitTesting(false)

            // Draggable LAN container backdrop + header tag
            VStack(alignment: .leading, spacing: 0) {
                p.n(L("默认局域网 · 100.64.1.0/24"), _fs(20, 0, 23, 13))
                    .padding(.top, 9).padding(.leading, 14)
                Spacer(minLength: 0)
            }
            .frame(width: lanW, height: lanH, alignment: .topLeading)
            .craftBoxSurface(fill: leftGroupBg, border: hoveredKey == "lan" ? p.borderStrong : p.cardBorder, radius: 11, lineWidth: 0.5)
            .contentShape(RoundedRectangle(cornerRadius: 11, style: .continuous))
            .flxCursor(draggingNodeKey == "lan" ? .closedHand : .openHand)
            .onHover { h in hoveredKey = h ? "lan" : (hoveredKey == "lan" ? nil : hoveredKey) }
            .gesture(nodeDragGesture(key: "lan"))
            .position(lanCenter)

            // Speed pills positioned at live Bezier midpoints
            if hasActivePeer, let mid = leftPillMid {
                speedTag("↓1.8M ↑0.4M", color: p.statusGreen).position(mid).allowsHitTesting(false)
            }
            if isProxyOn {
                speedTag("↓\(downSpd) ↑\(upSpd)", color: proxyCol).position(rightPillMid).allowsHitTesting(false)
            }

            // Peer cards
            ForEach(peerSpecs.indices, id: \.self) { idx in
                let spec = peerSpecs[idx]
                draggableNodeCard(
                    key: spec.key, icon: spec.icon, title: spec.title, sub: spec.sub,
                    dot: spec.dot, accentBorder: nil, dimmed: false, action: spec.action
                )
                .position(peerCenters[idx])
            }

            // Center Self card
            draggableNodeCard(
                key: "self", icon: "laptopcomputer", title: selfName,
                sub: V1Copy.f(localeStore, "{0} · 本机", selfIp),
                dot: p.statusGreen, accentBorder: p.statusGreen, dimmed: false
            ) {
                viewModel.openMeshDeviceEditModal(selfDevice: true)
            }
            .position(selfCenter)

            // Proxy Exit card
            draggableNodeCard(
                key: "proxy", icon: "paperplane",
                title: isProxyOn ? exitName : L("代理已关闭"),
                sub: isProxyOn ? V1Copy.f(localeStore, "代理出口 · {0}", exitLat) : L("启用后自动分流"),
                dot: isProxyOn ? proxyCol : p.textTertiary,
                accentBorder: nil, dimmed: !isProxyOn
            ) {
                viewModel.openProxySubTab(.subs)
            }
            .position(proxyCenter)

            // Direct Internet card
            draggableNodeCard(
                key: "direct", icon: "network", title: L("互联网直连"),
                sub: isProxyOn ? L(curMode == .global ? "全局代理模式" : "规则直连分流") : L("当前全部流量直连"),
                dot: directCol, accentBorder: nil, dimmed: false
            ) {
                viewModel.openProxySubTab(.rules)
            }
            .position(directCenter)
        }
        .frame(width: stageW, height: stageH)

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
                transform.zoomBy(-10)
            }.flxHelp(L("缩小")).flxA11yLabel(L("缩小")),
            vDiv,
            _flxPlainBtn(p.n("\(transform.zoomPct)%", _fs(21, 1, 21)).flxPadH(8).flxFrame(height: 26)) {
                withAnimation(.easeOut(duration: 0.16)) { transform.reset() }
            }.flxHelp(L("点击复位视角与节点位置")).flxA11yLabel("\(transform.zoomPct)%"),
            vDiv,
            _flxPlainBtn(p.t("+", _fs(24, 1, 22)).flxFrame(width: 26, height: 26)) {
                transform.zoomBy(10)
            }.flxHelp(L("放大")).flxA11yLabel(L("放大")),
            vDiv,
            _flxPlainBtn(p.t(L("复位"), _fs(21, 0, 22)).flxPadH(8).flxFrame(height: 26)) {
                withAnimation(.easeOut(duration: 0.16)) { transform.reset() }
            }.flxHelp(L("点击复位视角与节点位置")).flxA11yLabel(L("复位"))
        ])
        .craftBoxSurface(fill: p.cardSurface, border: p.borderStrong, radius: 8, lineWidth: 0.5)
        .flxPad(16)

        flxGeo { size in
            let availW = max(1, size.width)
            let availH = max(1, size.height)
            let fitScale = min(1.0, max(0.55, (availW - 40) / stageW))
            return AnyView(
                ZStack {
                    // Blank canvas pan surface
                    p.stage
                        .contentShape(Rectangle())
                        .flxCursor(panStart != nil ? .closedHand : .openHand)
                        .gesture(
                            DragGesture(minimumDistance: 2)
                                .onChanged { value in
                                    if panStart == nil { panStart = transform.panOffset }
                                    NSCursor.closedHand.set()
                                    transform.setPan(start: panStart ?? .zero, delta: value.translation)
                                }
                                .onEnded { _ in
                                    panStart = nil
                                }
                        )
                    graphLayer
                        .scaleEffect(fitScale * transform.scale)
                        .offset(x: transform.panOffset.width, y: transform.panOffset.height + 24)
                }
                .frame(width: availW, height: availH)
                .clipped()
            )
        }
        .frame(minWidth: 0, maxWidth: .infinity, minHeight: 0, maxHeight: .infinity)
        .clipped()
        .overlay(
            FlxTopoWheelMonitor(
                onWheelZoom: { dy in transform.zoomByWheelDelta(dy) },
                onWheelPan: { delta in transform.panBy(delta) },
                onMagnify: { mag in transform.zoomByMagnification(mag) }
            ).allowsHitTesting(false)
        )
        .overlay(alignment: .top) {
            FlxWindowTitlebarDragStrip().frame(height: 28)
        }
        .overlay(alignment: .top) { topFloating }
        .overlay(alignment: .bottomLeading) { zoomFloating }
    }

    private func nodeDragGesture(key: String) -> some Gesture {
        DragGesture(minimumDistance: 4)
            .onChanged { value in
                if draggingNodeKey != key {
                    draggingNodeKey = key
                    nodeDragStart = transform.offset(for: key)
                }
                NSCursor.closedHand.set()
                transform.setNodeOffset(key: key, start: nodeDragStart, screenDelta: value.translation)
            }
            .onEnded { _ in
                draggingNodeKey = nil
            }
    }

    private func draggableNodeCard(
        key: String,
        icon: String,
        title: String,
        sub: String,
        dot: Color,
        accentBorder: Color?,
        dimmed: Bool,
        action: @escaping () -> Void
    ) -> AnyView {
        let p = palette
        let isHovered = hoveredKey == key
        let isDragging = draggingNodeKey == key
        let borderCol = accentBorder ?? ((isHovered || isDragging) ? p.textPrimary : p.cardBorder)
        let borderW: CGFloat = 0.5
        return AnyView(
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
            .contentShape(RoundedRectangle(cornerRadius: 9, style: .continuous))
            .flxCursor(isDragging ? .closedHand : .openHand)
            .onHover { h in hoveredKey = h ? key : (hoveredKey == key ? nil : hoveredKey) }
            .onTapGesture { action() }
            .gesture(nodeDragGesture(key: key))
            .accessibilityAddTraits(.isButton)
            .accessibilityLabel(title)
        )
    }

    private func speedTag(_ text: String, color: Color) -> AnyView {
        flxNumericText(text, 9.5, .medium, color)
            .flxPadH(6).flxFrame(height: 17)
            .craftBoxSurface(fill: palette.cardSurface, border: color.opacity(0.45), radius: 8.5, lineWidth: 0.5)
            .ltrTechnicalField()
    }
}

private func _strokeTopoBezier(
    _ ctx: inout GraphicsContext,
    from: CGPoint,
    to: CGPoint,
    color: Color,
    dashed: Bool
) {
    var path = Path()
    let dx = (to.x - from.x) * 0.5
    path.move(to: from)
    path.addCurve(
        to: to,
        control1: CGPoint(x: from.x + dx, y: from.y),
        control2: CGPoint(x: to.x - dx, y: to.y)
    )
    let style = dashed
        ? StrokeStyle(lineWidth: 1.0, lineCap: .round, dash: [3.5, 3.5])
        : StrokeStyle(lineWidth: 1.15, lineCap: .round)
    ctx.stroke(path, with: .color(color), style: style)
}

private func _compactTopoSpeed(_ bps: UInt64) -> String {
    let mb = Double(bps) / (1024.0 * 1024.0)
    if mb >= 0.1 { return String(format: "%.1fM", mb) }
    let kb = Double(bps) / 1024.0
    if kb >= 1.0 { return String(format: "%.0fK", kb) }
    return "0.1M"
}
