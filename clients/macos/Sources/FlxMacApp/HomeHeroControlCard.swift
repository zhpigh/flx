// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// V1 Home Proxy Card matching `flx-design.html` 100%:
/// - 2-row aligned header grid:
///   Row 1: `代理已开启` + live speed (`↓ X · ↑ Y`) <-> refined medium toggle switch
///   Row 2: mode subtitle (`按分流规则自动决定代理或直连`) <-> `[系统代理 | 虚拟网卡]` segmented pill with exact tooltips
/// - First-run Virtual NIC permission inline hairline banner when `enhanceMode == true` and permission missing
/// - 4-column 3-line summary strip (`代理模式` | `出口范围` | `节点策略` | `当前出口节点`) with `0.5pt` hairlines
/// - Unmeasured latency strictly neutral gray `—` (NEVER fake `0 ms`, tabular sans-serif digits)
@MainActor @inline(never)
func HomeHeroControlCard(
    viewModel: AppViewModel,
    palette p: FlxCraftPalette,
    localeStore: GlobalLocaleStore
) -> AnyView {
    let L: (String) -> String = { V1Copy.t(localeStore, $0) }
    let isConnected = viewModel.isProtectedActive
    let currentMode = viewModel.status?.mode ?? .rule
    let activeNode = viewModel.effectiveDefaultExitNode

    // Row 1: status headline + live speed <-> medium master switch
    var row1Left: [AnyView] = [
        p.t(L(isConnected ? "代理已开启" : "代理已关闭"), _fs(29, 2, 21)).flxTrack(-0.2).flxLineLimit(1)
    ]
    if isConnected {
        let down = TrafficFormatter.formatSpeed(viewModel.trafficStats.downBps)
        let up = TrafficFormatter.formatSpeed(viewModel.trafficStats.upBps)
        row1Left.append(
            p.n("↓ \(down) · ↑ \(up)", _fs(23, 0, 22)).flxLineLimit(1).flxNoWrap().ltrTechnicalField()
        )
    }
    let masterSwitch = CraftToggleSwitch(
        isOn: viewModel.isSysProxyEnabled,
        activeColor: p.accent,
        palette: p,
        compact: false,
        disabled: viewModel.isTogglingSysProxy,
        modeTint: V1SharedUI.proxyModeTint(currentMode, palette: p),
        accessibilityLabel: localeStore.ui(_Uk.help_master_switch)
    ) { viewModel.requestHeroMasterSwitchFromUI($0) }
    .flxHelp(L(isConnected ? "关闭代理" : "开启代理"))

    // Row 2: subtitle <-> mutually exclusive [系统代理 | 虚拟网卡] segmented pill
    let modeSub: String = {
        guard isConnected else { return L("当前不经过 flx 代理，全部流量直接连接") }
        switch currentMode {
        case .rule: return L("按分流规则自动决定代理或直连")
        case .global: return L("全部流量经代理转发")
        case .direct: return L("全部流量直连，不经过代理")
        }
    }()
    let takeoverModes = TrafficTakeoverMode.allCases
    let takeoverIdx = takeoverModes.firstIndex(of: viewModel.v1State.trafficTakeover) ?? 1
    let takeoverSeg = flxSegmented(
        labels: [L("系统代理"), L("虚拟网卡")],
        selected: takeoverIdx,
        helps: [L("接管经过系统代理的应用流量"), L("接管全部包括不遵循系统代理的应用流量")],
        palette: p,
        compact: true
    ) { idx in
        flxTask { await viewModel.setTrafficTakeoverMode(takeoverModes[idx]) }
    }
    .flxOpacity(isConnected ? 1.0 : 0.45)

    let headerGrid = flxV2(6,
        flxH3(12, flxHL(8, row1Left).flxFillWLead(), flxSpacer(4), masterSwitch),
        flxH3(12, p.t(modeSub, _fs(23, 0, 23, 1)).flxFillWLead(), flxSpacer(4), takeoverSeg)
    ).flxPad(16, 15)

    // Optional inline hairline banners (first-run Virtual NIC permission / missing nodes / all timed out)
    var cardRows: [AnyView] = [headerGrid]
    if viewModel.shouldShowTunPermissionBanner {
        cardRows.append(p.div())
        cardRows.append(
            flxH5(8,
                p.dot(29, 6),
                p.t(L("首次启用虚拟网卡需授予系统网络扩展权限"), _fs(23, 0, 22, 1)).flxFillWLead(),
                flxSpacer(4),
                p.b(L("暂用系统代理"), nil, _bf(24, 8, 22, false, false)) {
                    flxTask { await viewModel.setTrafficTakeoverMode(.systemProxy) }
                },
                p.pb(L("一键授权"), nil, _bf(24, 10, 22, false, false)) {
                    viewModel.grantVirtualNicPermissionFromBanner()
                }
            )
            .flxPad(16, 9)
            .flxFillBg(p.cardSecondary)
        )
    } else if let hint = viewModel.masterSwitchInlineHint {
        cardRows.append(p.div())
        cardRows.append(
            flxH5(8, p.ic(hint == .missingNodes ? "globe" : "shield", _fs(24, 1, 29)), p.u(localeStore, hint.messageKey, _fs(24, 1, 21)).flxLineLimit(2).flxWrap(), flxSpacer(6), p.pb(localeStore.ui(hint.actionKey), nil, _bf(24, 10, 22, false, false)) { viewModel.performMasterSwitchInlineHintAction() }, _flxPlainBtn(p.ic("xmark", _fs(20, 1, 23)).flxFrame(width: 22, height: 22)) { viewModel.dismissMasterSwitchInlineHint() })
            .flxPad(16, 8).flxFillBg(p.cardSecondary)
        )
    }

    // 4-Column 3-line summary strip (代理模式 | 出口范围 | 节点策略 | 当前出口节点)
    let enabledRules = viewModel.userRules.filter(\.enabled).count
    let w2b = viewModel.v1State.wave2b
    let activeRuleGroupName = w2b.activeGroupDisplayName(defaultLabel: L("默认"))
    let modeTitle = currentMode == .rule ? V1Copy.f(localeStore, "规则 · {0}", activeRuleGroupName) : localeStore.ui("home.mode.\(currentMode.rawValue)")
    let modeMetaSub = currentMode == .rule ? V1Copy.f(localeStore, "{0} 条分流规则", "\(enabledRules)") : L(currentMode == .global ? "全部流量走代理" : "全部流量直连")
    var modePopEntries: [V1PopEntry] = [
        .section(L("代理模式")),
        .item(title: localeStore.ui("home.mode.rule"), subtitle: L("按分流规则自动决定代理或直连"), selected: currentMode == .rule, showCheck: true) {
            flxTask { await viewModel.setMode(.rule) }
        },
        .item(title: localeStore.ui("home.mode.global"), subtitle: L("全部流量经代理转发"), selected: currentMode == .global, showCheck: true) {
            flxTask { await viewModel.setMode(.global) }
        },
        .item(title: localeStore.ui("home.mode.direct"), subtitle: L("全部流量直连，不经过代理"), selected: currentMode == .direct, showCheck: true) {
            flxTask { await viewModel.setMode(.direct) }
        },
        .divider,
        .section(L("规则组")),
        .item(title: L("默认规则"), count: "\(viewModel.userRules.count)", selected: w2b.activeRuleGroupId == "default", showCheck: true) {
            w2b.activeRuleGroupId = "default"; viewModel.v1State.isDefaultRuleGroupActive = true; viewModel.v1State.notifyChange()
            if currentMode != .rule { flxTask { await viewModel.setMode(.rule) } }
        }
    ]
    for grp in w2b.customRuleGroups {
        modePopEntries.append(.item(title: grp.name, count: "\(grp.ruleIds.count)", selected: w2b.activeRuleGroupId == grp.id, showCheck: true) {
            w2b.activeRuleGroupId = grp.id; viewModel.v1State.isDefaultRuleGroupActive = false; viewModel.v1State.notifyChange()
            if currentMode != .rule { flxTask { await viewModel.setMode(.rule) } }
        })
    }

    let routableCount = viewModel.routableUserNodes.count
    let isSingleNode = !(viewModel.status?.selectedOutbound ?? "auto:fastest").hasPrefix("auto:") && viewModel.status?.selectedOutbound != nil
    let scopeTitle: String = isSingleNode ? L("单个指定节点") : (viewModel.v1State.exitScopeKey == "all" ? L("全部节点") : viewModel.v1State.exitScopeKey)
    let scopeSub: String = isSingleNode ? L("已固定单节点") : V1Copy.f(localeStore, "共 {0} 个可用节点", "\(routableCount)")

    let curStrat = viewModel.v1State.exitStrategy
    let stratTitle: String = isSingleNode ? L("手动固定") : L(curStrat == "failover" ? "故障转移" : (curStrat == "random" ? "随机均衡" : "速度优先"))
    let stratSub: String = isSingleNode ? L("固定走已指定的单节点") : L(curStrat == "failover" ? "主节点异常时自动切换" : (curStrat == "random" ? "按连接随机分散出口流量" : "自动选择延迟最低节点"))
    let stratPopEntries: [V1PopEntry] = [
        .section(L("节点策略")),
        .item(title: L("速度优先"), subtitle: L("自动选择延迟最低节点"), selected: curStrat == "fastest", showCheck: true) {
            viewModel.v1State.exitStrategy = "fastest"; viewModel.v1State.notifyChange()
            flxTask { await viewModel.selectNode("auto:fastest") }
        },
        .item(title: L("故障转移"), subtitle: L("主节点异常时自动切换"), selected: curStrat == "failover", showCheck: true) {
            viewModel.v1State.exitStrategy = "failover"; viewModel.v1State.notifyChange()
            flxTask { await viewModel.selectNode("auto:failover") }
        },
        .item(title: L("随机均衡"), subtitle: L("按连接随机分散出口流量"), selected: curStrat == "random", showCheck: true) {
            viewModel.v1State.exitStrategy = "random"; viewModel.v1State.notifyChange()
            flxTask { await viewModel.selectNode("auto:random") }
        }
    ]

    let exitLine2: String = isConnected ? (activeNode != nil ? viewModel.humanizedNodeLabel(activeNode ?? OutboundNode(name: "—", protocolName: "", server: "", port: 0)) : "—") : L("已关闭")
    let exitLatDisplay: NodeLatencyDisplay = {
        guard isConnected, let node = activeNode, !node.isBuiltin else { return .untested }
        let base = viewModel.latencyDisplay(for: node)
        if base == .untested, let rtt = viewModel.status?.lastRttMs, rtt > 0 { return .measured(rtt) }
        return base
    }()
    let exitLine3Text: String = {
        guard isConnected else { return L("开启代理后生效") }
        guard let node = activeNode, !node.isBuiltin else { return "—" }
        let lat = latencyText(for: exitLatDisplay, localeStore: localeStore)
        let proto = node.protocolName.isEmpty ? "" : " · \(node.protocolName.uppercased())"
        return "\(lat)\(proto)"
    }()
    let exitLine3Color: Color = isConnected ? craftLatencyColor(for: exitLatDisplay, palette: p) : p.textTertiary

    func popLabelView(_ value: String, isOpen: Bool) -> AnyView {
        flxH2(4,
            flxFitText(value, size: 12.5, weight: .semibold, color: p.textPrimary, minScale: 0.85),
            flxActionIcon(isOpen ? .chevDown : .chevRight, size: 11, color: p.textTertiary)
        ).flxFrame(height: 22, alignment: .leading).flxFillWLead()
    }

    func popCell(label: String, value: String, sub: String, entries: [V1PopEntry], minWidth: CGFloat, dimmed: Bool) -> AnyView {
        flxV3(3,
            p.t(label, _fs(21, 0, 23, 1)),
            v1PopMenuButton(entries: entries, palette: p, minWidth: minWidth, accessibilityLabel: label) { isOpen in
                popLabelView(value, isOpen: isOpen)
            },
            p.n(sub, _fs(21, 0, 23, 1))
        )
        .flxFillWLead().flxPad(14, 11).flxOpacity(dimmed ? 0.78 : 1.0)
    }

    let c1 = popCell(label: L("代理模式"), value: modeTitle, sub: modeMetaSub, entries: modePopEntries, minWidth: 230, dimmed: !isConnected)
    let c2 = flxV3(3,
        p.t(L("出口范围"), _fs(21, 0, 23, 1)),
        v1CustomPopButton(palette: p, accessibilityLabel: L("出口范围")) { isOpen in
            popLabelView(scopeTitle, isOpen: isOpen)
        } content: { dismiss in
            v1UnifiedExitPickerContent(viewModel: viewModel, palette: p, localeStore: localeStore, showStrategy: false, onPicked: dismiss)
                .flxFrame(width: 248)
        },
        p.n(scopeSub, _fs(21, 0, 23, 1))
    ).flxFillWLead().flxPad(14, 11).flxOpacity(!isConnected ? 0.78 : 1.0)
    let c3 = isSingleNode
        ? flxV3(3, p.t(L("节点策略"), _fs(21, 0, 23, 1)), p.t(stratTitle, _fs(25, 2, 21, 1)).flxFrame(height: 22, alignment: .leading), p.t(stratSub, _fs(21, 0, 23, 1))).flxFillWLead().flxPad(14, 11).flxOpacity(isConnected ? 1.0 : 0.78)
        : popCell(label: L("节点策略"), value: stratTitle, sub: stratSub, entries: stratPopEntries, minWidth: 220, dimmed: !isConnected)

    let exitCell = _flxPlainBtn(
        flxV3(3,
            p.t(L("当前出口节点"), _fs(21, 0, 23, 1)),
            p.t(exitLine2, _fs(25, 2, isConnected ? 21 : 22, 1)).flxFrame(height: 22, alignment: .leading),
            flxNumericText(exitLine3Text, 10.5, .regular, exitLine3Color).flxLineLimit(1).ltrTechnicalField()
        )
        .flxFillWLead().flxPad(14, 11).flxOpacity(isConnected ? 1.0 : 0.55).flxShapeRect()
    ) {
        if isConnected { viewModel.openProxySubTab(.subs) }
    }
    let vSep = flxVDivider(p.hairline)
    let fourColStrip = flxHL(0, [c1, vSep, c2, vSep, c3, vSep, exitCell]).flxFrame(height: 74)
    let twoByTwoStrip = flxV3(0,
        flxHL(0, [c1, vSep, c2]).flxFrame(height: 72),
        p.div(),
        flxHL(0, [c3, vSep, exitCell]).flxFrame(height: 72)
    )
    let strip = flxFitH(fourColStrip.flxFlexFrame(minWidth: 500), twoByTwoStrip)

    cardRows.append(p.div())
    cardRows.append(strip)
    return flxVL(0, cardRows).flxClip().craftElevatedCard(palette: p, cornerRadius: 10)
}
