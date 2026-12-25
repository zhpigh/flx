// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// True viewport-lazy list builder: SwiftUI only invokes `row(idx)` for rows near the visible viewport,
/// preventing eager instantiation of hundreds of `AnyView` / hover states on 300–1000+ node lists.
@MainActor @inline(never)
func v1LazyIndexedList(
    count: Int,
    spacing: CGFloat = 0,
    _ row: @escaping @MainActor (Int) -> AnyView
) -> AnyView {
    AnyView(
        LazyVStack(alignment: .leading, spacing: spacing) {
            ForEach(0..<count, id: \.self) { idx in
                row(idx)
            }
        }
    )
}

/// Expandable full-width Subscription card, Manual/Grouped Nodes card, and child Node rows
/// matching `renderUnifiedNodesAndSubs()` in `flx-design.html` 1:1.
@MainActor @inline(never)
func v1SubscriptionCardView(
    sub: SubscriptionMetaView,
    nodes: [OutboundNode],
    totalCount: Int,
    isFilteredSubset: Bool,
    expanded: Bool,
    selectedExitName: String?,
    isProxyOn: Bool,
    viewModel: AppViewModel,
    palette p: FlxCraftPalette,
    localeStore: GlobalLocaleStore
) -> AnyView {
    let L: (String) -> String = { V1Copy.t(localeStore, $0) }
    let ratio = sub.usageRatio ?? 0.0
    let pct = Int((ratio * 100.0).rounded())
    let tierColor: Color = pct >= 90 ? p.statusRed : (pct >= 70 ? p.statusAmber : p.statusGreen)
    let isSubExit = isProxyOn && viewModel.v1State.exitScopeKey == sub.group
    let countText = isFilteredSubset
        ? V1Copy.f(localeStore, "{0} / {1} 节点", "\(nodes.count)", "\(totalCount)")
        : V1Copy.f(localeStore, "{0} 节点", "\(totalCount)")

    var titleRowLeft: [AnyView] = [
        p.t(sub.group, _fs(26, 2, 21, 1)),
        p.n(countText, _fs(21, 0, 22)).flxPadH(6).flxFrame(height: 19).flxBg(p, 10, 5)
    ]
    if isSubExit {
        titleRowLeft.append(
            flxText(L("出口"), 10.5, .medium, p.statusGreen)
                .flxPadH(6).flxFrame(height: 19)
                .craftBg(p.statusGreen.opacity(p.isDark ? 0.14 : 0.10), radius: 5)
        )
    }
    if !sub.urlHost.isEmpty && sub.urlHost.caseInsensitiveCompare(sub.group) != .orderedSame {
        titleRowLeft.append(p.m(sub.urlHost, _fs(21, 0, 23, 5)))
    }

    let subMoreEntries: [V1PopEntry] = [
        .item(title: L("设为出口")) {
            viewModel.v1State.exitScopeKey = sub.group
            viewModel.v1State.notifyChange()
            if let first = nodes.first { flxTask { await viewModel.selectNode(first.name) } }
        },
        .item(title: L("全部测速")) { flxTask { await viewModel.testLatency(names: nodes.map(\.name)) } },
        .item(title: L("立即刷新")) { flxTask { await viewModel.refreshSingleSubscription(group: sub.group) } },
        .item(title: L("编辑")) { viewModel.openSubEditModal(editing: sub) },
        .item(title: L("复制域名")) {
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(sub.urlHost, forType: .string)
            viewModel.showToast(L("已复制链接域名"), tone: .info, logToRuntime: false)
        },
        .divider,
        .item(title: L("删除"), destructive: true) {
            flxTask { _ = await viewModel.removeSubscription(group: sub.group, removeNodes: true) }
        }
    ]

    let inlineActions = flxH4(4,
        V1SharedUI.actionIcon(.setExit, help: L("设为出口"), palette: p, size: 14, boxW: 26, boxH: 26) {
            viewModel.v1State.exitScopeKey = sub.group
            viewModel.v1State.notifyChange()
            if let first = nodes.first { flxTask { await viewModel.selectNode(first.name) } }
        },
        V1SharedUI.actionIcon(.speed, help: L("测速该订阅全部节点"), palette: p, size: 14, boxW: 26, boxH: 26, disabled: viewModel.isTestingLatency) {
            flxTask { await viewModel.testLatency(names: nodes.map(\.name)) }
        },
        V1SharedUI.actionIcon(.refresh, help: L("立即刷新订阅"), palette: p, size: 14, boxW: 26, boxH: 26, disabled: viewModel.isRefreshingSubscriptions) {
            flxTask { await viewModel.refreshSingleSubscription(group: sub.group) }
        },
        V1SharedUI.morePopButton(entries: subMoreEntries, palette: p, boxW: 26, boxH: 26, minWidth: 132, help: L("更多操作"))
    )

    var metaLeft: [AnyView] = []
    if let used = sub.usedBytes, let total = sub.totalBytes, total > 0 {
        let usedGb = String(format: "%.1f", Double(used) / 1_073_741_824.0)
        let totalGb = String(format: "%.0f", Double(total) / 1_073_741_824.0)
        metaLeft.append(flxNumericText(V1Copy.f(localeStore, "已用 {0}/{1} GB", usedGb, totalGb), 11.5, .regular, tierColor).flxNoWrap())
    }
    metaLeft.append(p.n(V1Copy.f(localeStore, "到期 {0}", sub.formattedExpiryDate ?? L("长期有效")), _fs(23, 0, 22, 9)))

    let metaRight: AnyView
    if let errText = viewModel.v1State.subSyncErrorByGroup[sub.group], !errText.isEmpty {
        metaRight = flxH2(6,
            flxText(errText, 11, .regular, p.statusAmber).flxLineLimit(1),
            _flxPlainTask(p.t(L("重试"), _fs(21, 1, 21)).flxPadH(5).flxFrame(height: 18)) {
                await viewModel.refreshSingleSubscription(group: sub.group)
            }
        )
    } else {
        metaRight = p.t(V1Copy.f(localeStore, "刷新 {0}", _subUpdatedLabel(sub.lastUpdatedUnixSecs, localeStore: localeStore)), _fs(22, 0, 23, 9)).flxPad(.trailing, 4)
    }

    let toggleExpand: () -> Void = {
        if expanded { viewModel.v1State.collapsedSubGroups.insert(sub.group) }
        else { viewModel.v1State.collapsedSubGroups.remove(sub.group) }
        viewModel.v1State.notifyChange()
    }
    let chev = _flxPlainBtn(
        flxActionIcon(expanded ? .chevDown : .chevRight, size: 14, color: p.textSecondary).flxFrame(width: 26, height: 26),
        action: toggleExpand
    )
    let headBody = flxV2(5,
        flxH3(8, flxHL(7, titleRowLeft).flxFillWLead(), flxSpacer(4), inlineActions),
        flxH3(8, flxHL(12, metaLeft), flxSpacer(4), metaRight)
    )
    let headerRow = flxZList(alignment: .bottom, [
        flxHList(alignment: .top, spacing: 6, [chev, headBody])
            .flxPad(EdgeInsets(top: 10, leading: 8, bottom: 12, trailing: 6))
            .flxShapeRect().flxTap(toggleExpand),
        _v1UsageHairline(ratio: ratio, fillColor: tierColor, trackColor: p.isDark ? Color.white.opacity(0.06) : Color.black.opacity(0.05))
    ])

    var cardItems: [AnyView] = [headerRow]
    if expanded {
        let childrenView: AnyView
        if nodes.isEmpty {
            childrenView = p.t(L("该订阅下暂无节点"), _fs(23, 0, 22)).flxPad(16, 10).flxFillWLead()
        } else {
            childrenView = v1LazyIndexedList(count: nodes.count, spacing: 0) { idx in
                let row = v1NodeRowView(
                    node: nodes[idx], selectedExitName: selectedExitName,
                    isProxyOn: isProxyOn, viewModel: viewModel, palette: p, localeStore: localeStore
                )
                return idx > 0 ? flxV2(0, p.div(), row) : row
            }
        }
        cardItems.append(childrenView.flxFillBg(p.cardSecondary))
    }
    return flxLazyVList(alignment: .leading, spacing: 0, cardItems).flxClip().craftElevatedCard(palette: p, cornerRadius: 10)
}

@MainActor @inline(never)
func v1ManualNodesCardView(
    nodes: [OutboundNode],
    totalCount: Int,
    expanded: Bool,
    selectedExitName: String?,
    isProxyOn: Bool,
    viewModel: AppViewModel,
    palette p: FlxCraftPalette,
    localeStore: GlobalLocaleStore
) -> AnyView {
    v1GroupedNodesCardView(
        groupKey: "__manual__",
        title: V1Copy.t(localeStore, "手动节点"),
        nodes: nodes,
        totalCount: totalCount,
        expanded: expanded,
        selectedExitName: selectedExitName,
        isProxyOn: isProxyOn,
        viewModel: viewModel,
        palette: p,
        localeStore: localeStore
    )
}

@MainActor @inline(never)
func v1GroupedNodesCardView(
    groupKey: String,
    title: String,
    nodes: [OutboundNode],
    totalCount: Int,
    expanded: Bool,
    selectedExitName: String?,
    isProxyOn: Bool,
    viewModel: AppViewModel,
    palette p: FlxCraftPalette,
    localeStore: GlobalLocaleStore
) -> AnyView {
    let toggleExpand: () -> Void = {
        if expanded { viewModel.v1State.collapsedSubGroups.insert(groupKey) }
        else { viewModel.v1State.collapsedSubGroups.remove(groupKey) }
        viewModel.v1State.notifyChange()
    }
    let headerRow = flxH4(6,
        flxActionIcon(expanded ? .chevDown : .chevRight, size: 14, color: p.textSecondary).flxFrame(width: 26, height: 26),
        flxH2(7,
            p.t(title, _fs(26, 2, 21, 1)),
            p.n(V1Copy.f(localeStore, "{0} 节点", "\(totalCount)"), _fs(21, 0, 22)).flxPadH(6).flxFrame(height: 19).flxBg(p, 10, 5)
        ),
        flxSpacer(4),
        V1SharedUI.actionIcon(.speed, help: V1Copy.t(localeStore, "测速该组全部节点"), palette: p, size: 14, boxW: 26, boxH: 26, disabled: viewModel.isTestingLatency) {
            flxTask { await viewModel.testLatency(names: nodes.map(\.name)) }
        }
    )
    .flxPad(EdgeInsets(top: 10, leading: 8, bottom: 10, trailing: 6))
    .flxShapeRect().flxTap(toggleExpand)

    var cardItems: [AnyView] = [headerRow]
    if expanded {
        cardItems.append(p.div())
        let lazyChildren = v1LazyIndexedList(count: nodes.count, spacing: 0) { idx in
            let row = v1NodeRowView(
                node: nodes[idx], selectedExitName: selectedExitName,
                isProxyOn: isProxyOn, viewModel: viewModel, palette: p, localeStore: localeStore
            )
            return idx > 0 ? flxV2(0, p.div(), row) : row
        }
        cardItems.append(lazyChildren.flxFillBg(p.cardSecondary))
    }
    return flxLazyVList(alignment: .leading, spacing: 0, cardItems).flxClip().craftElevatedCard(palette: p, cornerRadius: 10)
}

@MainActor @inline(never)
func v1NodeRowView(
    node: OutboundNode,
    selectedExitName: String?,
    isProxyOn: Bool,
    viewModel: AppViewModel,
    palette p: FlxCraftPalette,
    localeStore: GlobalLocaleStore
) -> AnyView {
    let L: (String) -> String = { V1Copy.t(localeStore, $0) }
    let isSel = selectedExitName == node.name
    let latDisplay = viewModel.latencyDisplay(for: node)
    let latStr: String = {
        switch latDisplay {
        case .measured(let ms): return ms > 0 ? "\(ms)ms" : "—"
        case .timeout: return L("超时")
        case .untested: return "—"
        }
    }()
    let latColor = craftLatencyColor(for: latDisplay, palette: p)
    let protoLabel = v1FormatProtocolTag(node.protocolName)
    let displayName = viewModel.humanizedNodeLabel(node)
    let dotColor: Color = (isSel && isProxyOn) ? p.statusGreen : p.textTertiary.opacity(0.42)
    let flagGlyph: AnyView = {
        if let info = v1RegionFlag(forNodeName: displayName, server: node.server) {
            return flxText(info.flag, 14, .regular, p.textPrimary).flxFrame(width: 18, alignment: .center)
        }
        return flxDesignIcon(.navProxy, size: 13.5, color: p.textTertiary.opacity(0.75)).flxFrame(width: 18, alignment: .center)
    }()

    var leftItems: [AnyView] = [
        CraftStatusDot(color: dotColor, size: 5.5).flxFrame(width: 26, alignment: .center),
        flagGlyph,
        p.t(displayName, _fs(25, isSel ? 2 : 0, 21, 1))
    ]
    if !protoLabel.isEmpty {
        leftItems.append(p.n(protoLabel, _fs(20, 0, 22)).flxPadH(5).flxFrame(height: 17).flxBg(p, 10, 4).ltrTechnicalField())
    }
    if isSel && isProxyOn {
        leftItems.append(
            flxText(L("出口"), 10, .medium, p.statusGreen)
                .flxPadH(5).flxFrame(height: 17)
                .craftBg(p.statusGreen.opacity(p.isDark ? 0.14 : 0.10), radius: 4)
        )
    }

    let nodeEntries: [V1PopEntry] = [
        .item(title: L("设为当前出口")) { flxTask { await viewModel.selectNode(node.name) } },
        .item(title: L("单独测速")) { flxTask { await viewModel.testLatency(names: [node.name]) } },
        .item(title: L("编辑")) { viewModel.openNodeEditModal(editing: node) },
        .item(title: L("复制链接")) {
            let link = "\(node.protocolName)://\(node.server):\(node.port)#\(node.name)"
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(link, forType: .string)
            viewModel.showToast(L("已复制节点链接"), tone: .info, logToRuntime: false)
        },
        .divider,
        .item(title: L("删除"), destructive: true) { flxTask { await viewModel.removeNode(name: node.name) } }
    ]

    return _flxHoverState { hovered in
        flxH4(8,
            _flxPlainTask(flxHL(6, leftItems).flxFillWLead().flxShapeRect()) { await viewModel.selectNode(node.name) },
            flxSpacer(4),
            flxNumericText(latStr, 11.5, .regular, latColor).flxFrame(width: 46, alignment: .trailing).ltrTechnicalField(),
            V1SharedUI.morePopButton(entries: nodeEntries, palette: p, boxW: 26, boxH: 26, minWidth: 132, help: L("更多操作"))
        )
        .flxPad(EdgeInsets(top: 7.5, leading: 8, bottom: 7.5, trailing: 6))
        .flxFillBg(hovered ? p.rowHoverFill : .clear)
    }
}

@inline(never)
private func _v1UsageHairline(ratio: Double, fillColor: Color, trackColor: Color) -> AnyView {
    let clamped = min(1.0, max(0.0, ratio))
    return AnyView(
        GeometryReader { geo in
            ZStack(alignment: .leading) {
                Rectangle().fill(trackColor)
                if clamped > 0 {
                    Rectangle().fill(fillColor.opacity(0.85)).frame(width: geo.size.width * CGFloat(clamped))
                }
            }
        }
        .frame(height: 2)
    )
}

func v1NodeLatencyRank(_ display: NodeLatencyDisplay) -> UInt64 {
    switch display {
    case .measured(let ms): return ms > 0 ? ms : UInt64.max - 2
    case .untested: return UInt64.max - 1
    case .timeout: return UInt64.max
    }
}

func v1FormatProtocolTag(_ raw: String) -> String {
    switch raw.lowercased() {
    case "vless": return "VLESS"
    case "hysteria2", "hy2": return "Hysteria2"
    case "anytls", "any_tls": return "AnyTLS"
    case "trojan": return "Trojan"
    case "wireguard", "wg": return "WireGuard"
    case "shadowsocks", "ss": return "Shadowsocks"
    case "vmess": return "VMess"
    case "tuic": return "TUIC"
    case "socks5": return "SOCKS5"
    case "": return ""
    default: return raw.uppercased()
    }
}

@MainActor
private func _subUpdatedLabel(_ unixSecs: UInt64, localeStore: GlobalLocaleStore) -> String {
    guard unixSecs > 0 else { return V1Copy.f(localeStore, "{0} 分钟前", "5") }
    let delta = Int(Date().timeIntervalSince1970) - Int(unixSecs)
    if delta < 90 { return V1Copy.t(localeStore, "刚刚") }
    if delta < 3600 { return V1Copy.f(localeStore, "{0} 分钟前", "\(max(1, delta / 60))") }
    if delta < 86400 { return V1Copy.f(localeStore, "{0} 小时前", "\(max(1, delta / 3600))") }
    return V1Copy.f(localeStore, "{0} 天前", "\(max(1, delta / 86400))")
}
