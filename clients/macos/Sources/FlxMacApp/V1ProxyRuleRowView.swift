// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Single-line expandable V1 rule row, pinned `兜底规则` row, and rule formatting helpers
/// matching `renderRulesList()` in `flx-design.html`.
@MainActor @inline(never)
func v1RuleRowView(
    rule: UserRuleView,
    index: Int,
    total: Int,
    isHit: Bool,
    isDimmed: Bool,
    expanded: Bool,
    testing: Bool,
    viewModel: AppViewModel,
    palette p: FlxCraftPalette,
    localeStore: GlobalLocaleStore
) -> AnyView {
    let L: (String) -> String = { V1Copy.t(localeStore, $0) }
    let action = v1RuleAction(for: rule)
    let hitCol = v1RuleActionColor(action, palette: p)
    let exitTxt: String? = action == "proxy" ? viewModel.humanizedRuleOutboundLabel(for: rule.outbound) : nil
    let title = v1RuleDisplayTitle(rule, localeStore: localeStore)

    let toggleExpand: () -> Void = {
        if expanded { viewModel.v1State.expandedRuleIds.remove(rule.id) }
        else { viewModel.v1State.expandedRuleIds.insert(rule.id) }
        viewModel.v1State.notifyChange()
    }
    let chev = _flxPlainBtn(
        flxActionIcon(expanded ? .chevDown : .chevRight, size: 14, color: p.textSecondary).flxFrame(width: 26, height: 26),
        action: toggleExpand
    ).flxA11yLabel(L(expanded ? "收起" : "展开") + " " + title)
    var leftParts: [AnyView] = [chev, p.t(title, _fs(25, 1, 21, 1))]
    if isHit {
        leftParts.append(
            flxText(L("命中"), 10, .medium, hitCol)
                .flxPadH(5).flxFrame(height: 17)
                .craftBg(hitCol.opacity(p.isDark ? 0.14 : 0.10), radius: 4)
        )
    }
    let quickPillEntries: [V1PopEntry] = [
        .item(title: L("代理"), selected: action == "proxy", showCheck: true) {
            let target = action == "proxy" ? rule.outbound : "auto:fastest"
            flxTask { _ = await viewModel.upsertRule(id: rule.id, condition: .servicePack(id: rule.conditionValue), outbound: target, enabled: rule.enabled, note: rule.note) }
        },
        .item(title: L("直连"), selected: action == "direct", showCheck: true) {
            flxTask { _ = await viewModel.upsertRule(id: rule.id, condition: .servicePack(id: rule.conditionValue), outbound: "direct", enabled: rule.enabled, note: rule.note) }
        },
        .item(title: L("拦截"), selected: action == "block", showCheck: true) {
            flxTask { _ = await viewModel.upsertRule(id: rule.id, condition: .servicePack(id: rule.conditionValue), outbound: "reject", enabled: rule.enabled, note: rule.note) }
        },
        .divider,
        .item(title: L("编辑详情…")) { viewModel.openEditRuleSheet(rule) }
    ]
    let pillDot: Color = action == "direct" ? p.statusGreen : (action == "block" ? p.statusRed : p.statusBlue)
    let pillActTxt: String = L(action == "direct" ? "直连" : (action == "block" ? "拦截" : "代理"))
    var pillParts: [AnyView] = [CraftStatusDot(color: pillDot, size: 5.5), p.t(pillActTxt, _fs(23, 0, 22, 1))]
    if let ex = exitTxt, !ex.isEmpty {
        pillParts.append(p.t("·", _fs(22, 0, 23)).flxOpacity(0.5))
        pillParts.append(p.t(ex, _fs(23, 0, 23, 1)))
    }
    leftParts.append(
        v1PopMenuButton(entries: quickPillEntries, palette: p, minWidth: 142, accessibilityLabel: pillActTxt, help: L("点击修改连接方式与使用节点")) { isOpen in
            flxHL(5, pillParts).flxPadH(7).flxFrame(height: 22)
                .craftBg(isOpen ? p.rowHoverFill : .clear, radius: 6).flxShapeRR(6)
        }.flxDisabled(testing)
    )

    var moreEntries: [V1PopEntry] = [.item(title: L("编辑")) { viewModel.openEditRuleSheet(rule) }]
    if index > 0 {
        moreEntries.append(.item(title: L("上移")) { flxTask { _ = await viewModel.moveRule(id: rule.id, by: -1) } })
    }
    if index < total - 1 {
        moreEntries.append(.item(title: L("下移")) { flxTask { _ = await viewModel.moveRule(id: rule.id, by: 1) } })
    }
    moreEntries.append(.divider)
    moreEntries.append(.item(title: L("删除"), destructive: true) {
        flxTask { _ = await viewModel.deleteRule(id: rule.id) }
    })

    let mainRow = _flxHoverState { hovered in
        flxH4(8,
            flxHL(6, leftParts).flxFillWLead().flxOpacity(rule.enabled ? 1.0 : 0.45).flxShapeRect().flxTap {
                if expanded { viewModel.v1State.expandedRuleIds.remove(rule.id) }
                else { viewModel.v1State.expandedRuleIds.insert(rule.id) }
                viewModel.v1State.notifyChange()
            },
            flxSpacer(4),
            CraftToggleSwitch(isOn: rule.enabled, activeColor: p.accent, palette: p, compact: true, disabled: testing, accessibilityLabel: title) { next in
                flxTask { _ = await viewModel.toggleRule(id: rule.id, enabled: next) }
            },
            V1SharedUI.morePopButton(entries: moreEntries, palette: p, boxW: 26, boxH: 26, minWidth: 120, help: L("更多操作"))
        )
        .flxPad(EdgeInsets(top: 8, leading: 8, bottom: 8, trailing: 6))
        .flxFillBg(isHit ? hitCol.opacity(p.isDark ? 0.12 : 0.08) : (hovered ? p.rowHoverFill : .clear))
        .flxOverlay(alignment: .leading, isHit ? Rectangle().fill(hitCol).flxFrame(width: 2) : AnyView(EmptyView()))
    }

    var stack: [AnyView] = [mainRow]
    if expanded {
        let tagLabel = L(v1IsAppRule(rule) ? "应用" : "地址")
        let items = v1RuleExpandedItems(rule)
        let wrappedChips = AnyView(
            V1WrapChipLayout(spacing: 5) {
                ForEach(0..<items.count, id: \.self) { i in
                    p.m(items[i], _fs(21, 0, 21, 5))
                        .flxPadH(7).flxFrame(height: 21)
                        .craftBoxSurface(fill: p.cardSurface, border: p.cardBorder, radius: 5, lineWidth: 0.5)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        )
        let expandRow = flxHList(alignment: .top, spacing: 8, [
            p.t(tagLabel, _fs(20, 0, 22)).flxPadH(5).flxFrame(height: 18).flxBg(p, 10, 4).flxPad(.top, 1.5),
            wrappedChips
        ])
        .flxPad(EdgeInsets(top: 8, leading: 36, bottom: 8, trailing: 12))
        .flxFillBg(p.cardSecondary)
        stack.append(p.div())
        stack.append(expandRow)
    }

    return flxVL(0, stack).flxOpacity(isDimmed ? 0.4 : 1.0)
}

@MainActor @inline(never)
func v1FallbackRuleRowView(
    testing: Bool,
    testMatch: InstantRuleMatchPreview?,
    viewModel: AppViewModel,
    palette p: FlxCraftPalette,
    localeStore: GlobalLocaleStore
) -> AnyView {
    let L: (String) -> String = { V1Copy.t(localeStore, $0) }
    let fbAction = viewModel.v1State.fallbackRuleAction
    let fbHit = testing && (testMatch?.isFallback ?? false)
    let fbDimmed = testing && testMatch != nil && !fbHit
    let fbHitCol = v1RuleActionColor(fbAction, palette: p)
    let w2b = viewModel.v1State.wave2b
    let openFallbackModal: () -> Void = {
        w2b.isFallbackSheetPresented = true
        viewModel.v1State.notifyChange()
    }
    let fbEntries: [V1PopEntry] = [
        .item(title: L("代理（默认出口）"), selected: fbAction == "proxy", showCheck: true) {
            viewModel.v1State.fallbackRuleAction = "proxy"; viewModel.v1State.notifyChange()
        },
        .item(title: L("直连"), selected: fbAction == "direct", showCheck: true) {
            viewModel.v1State.fallbackRuleAction = "direct"; viewModel.v1State.notifyChange()
        },
        .item(title: L("拦截"), selected: fbAction == "block", showCheck: true) {
            viewModel.v1State.fallbackRuleAction = "block"; viewModel.v1State.notifyChange()
        },
        .divider,
        .item(title: L("配置出口与策略…"), action: openFallbackModal)
    ]
    var fbLeft: [AnyView] = [
        flxActionIcon(.fallbackPin, size: 12.5, color: p.textTertiary).flxFrame(width: 26, height: 26),
        p.t(L("兜底规则"), _fs(25, 1, 21, 1))
    ]
    if fbHit {
        fbLeft.append(
            flxText(L("命中"), 10, .medium, fbHitCol)
                .flxPadH(5).flxFrame(height: 17)
                .craftBg(fbHitCol.opacity(p.isDark ? 0.14 : 0.10), radius: 4)
        )
    }
    let fbDotColor: Color = fbAction == "direct" ? p.statusGreen : (fbAction == "block" ? p.statusRed : p.statusBlue)
    let fbExitSuffix: String = {
        guard fbAction == "proxy" else { return "" }
        let ex = w2b.fallbackExit == "all" ? L("默认出口") : w2b.fallbackExit
        return " · \(ex)"
    }()
    let fbActionText: String = L(fbAction == "direct" ? "直连" : (fbAction == "block" ? "拦截" : "代理")) + fbExitSuffix
    fbLeft.append(
        _flxPlainBtn(
            flxHL(5, [CraftStatusDot(color: fbDotColor, size: 5.5), p.t(fbActionText, _fs(23, 0, 22, 1))])
                .flxPadH(7).flxFrame(height: 22).flxShapeRR(6),
            action: openFallbackModal
        ).flxHelp(L("点击编辑兜底规则"))
    )
    return flxH4(8,
        flxHL(6, fbLeft).flxFillWLead(),
        flxSpacer(4),
        CraftToggleSwitch(isOn: true, activeColor: p.accent, palette: p, compact: true, disabled: true, accessibilityLabel: L("兜底规则")) { _ in },
        V1SharedUI.morePopButton(entries: fbEntries, palette: p, boxW: 26, boxH: 26, minWidth: 152, help: L("更多操作"))
    )
    .flxPad(EdgeInsets(top: 9, leading: 8, bottom: 9, trailing: 6))
    .flxFillBg(fbHit ? fbHitCol.opacity(p.isDark ? 0.12 : 0.08) : p.cardSecondary)
    .flxOpacity(fbDimmed ? 0.4 : 1.0)
}

func v1RuleAction(for rule: UserRuleView) -> String {
    let ob = rule.outbound.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    if ob == "direct" { return "direct" }
    if ob == "reject" || ob == "block" { return "block" }
    return "proxy"
}

@MainActor
func v1RuleActionLabel(_ action: String, localeStore: GlobalLocaleStore) -> String {
    V1Copy.t(localeStore, action == "direct" ? "直连" : (action == "block" ? "拦截" : "代理"))
}

func v1RuleActionColor(_ action: String, palette p: FlxCraftPalette) -> Color {
    action == "direct" ? p.statusGreen : (action == "block" ? p.statusRed : p.statusBlue)
}

func v1IsAppRule(_ rule: UserRuleView) -> Bool {
    let k = rule.conditionType.lowercased()
    return k == "app_process" || k == "process_and_target"
}

@MainActor
func v1RuleDisplayTitle(_ rule: UserRuleView, localeStore: GlobalLocaleStore) -> String {
    if let note = rule.note?.trimmingCharacters(in: .whitespacesAndNewlines), !note.isEmpty { return note }
    let k = rule.conditionType.lowercased()
    if k == "service_pack" {
        return V1Copy.t(localeStore, _localizedRulePackName(rule.conditionValue))
    }
    if k == "api_endpoint", let host = rule.host, !host.isEmpty { return host }
    if k == "process_and_target", let proc = rule.process, let target = rule.targetHost { return "\(proc) · \(target)" }
    return V1Copy.t(localeStore, _localizedRulePackName(rule.conditionValue))
}

private func _localizedRulePackName(_ raw: String) -> String {
    let low = raw.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    switch low {
    case "china_direct": return "国内常见网站"
    case "lan_direct", "private_direct": return "局域网与私网"
    case "sensitive_direct": return "敏感直连（银行与内网）"
    case "foreign_proxy", "global_proxy": return "国外常见网站"
    case "github": return "GitHub"
    case "google": return "Google"
    case "apple": return "Apple"
    case "microsoft": return "Microsoft"
    case "telegram": return "Telegram"
    case "youtube": return "YouTube"
    case "streaming", "media": return "流媒体服务"
    case "gemini": return "Gemini"
    case "openai", "chatgpt": return "OpenAI"
    case "claude", "anthropic": return "Claude"
    case "ai", "ai_services": return "AI 服务"
    case "ads", "adblock", "tracker_block": return "广告与追踪"
    case "wechat": return "微信"
    default:
        if raw.contains("_") && !raw.contains(".") && !raw.contains("/") {
            return raw.split(separator: "_").map { part in
                let s = String(part)
                return s.prefix(1).uppercased() + s.dropFirst()
            }.joined(separator: " ")
        }
        return raw
    }
}

func v1RuleExpandedItems(_ rule: UserRuleView) -> [String] {
    let k = rule.conditionType.lowercased()
    if k == "service_pack" {
        switch rule.conditionValue.lowercased() {
        case "china_direct": return ["geosite:cn", "geoip:cn", "*.baidu.com", "*.qq.com"]
        case "gemini": return ["gemini.google.com", "generativelanguage.googleapis.com", "aistudio.google.com"]
        case "openai": return ["api.openai.com", "chatgpt.com", "oaistatic.com"]
        case "claude": return ["claude.ai", "api.anthropic.com"]
        default: return ["geosite:\(rule.conditionValue)"]
        }
    }
    if k == "process_and_target" {
        return [rule.process, rule.targetHost].compactMap { $0 }.filter { !$0.isEmpty }
    }
    return [rule.conditionValue]
}

@MainActor
func v1MatchRuleForTest(query: String, kind: String, viewModel: AppViewModel, localeStore: GlobalLocaleStore) -> InstantRuleMatchPreview {
    let q = query.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    let fallbackName = V1Copy.t(localeStore, "兜底规则")
    if kind == "app" {
        for rule in viewModel.userRules where rule.enabled && v1IsAppRule(rule) {
            let val = (rule.process ?? rule.conditionValue).lowercased()
            if val.contains(q) || q.contains(val) {
                let act = v1RuleAction(for: rule)
                return InstantRuleMatchPreview(
                    query: query,
                    matchedRuleName: v1RuleDisplayTitle(rule, localeStore: localeStore),
                    matchedRuleId: rule.id,
                    action: act,
                    outboundLabel: act == "proxy" ? viewModel.humanizedRuleOutboundLabel(for: rule.outbound) : nil,
                    isFallback: false
                )
            }
        }
        let fb = viewModel.v1State.fallbackRuleAction
        return InstantRuleMatchPreview(query: query, matchedRuleName: fallbackName, matchedRuleId: nil, action: fb, outboundLabel: nil, isFallback: true)
    }
    return viewModel.instantRuleMatchPreview(for: q) ?? InstantRuleMatchPreview(
        query: query,
        matchedRuleName: fallbackName,
        matchedRuleId: nil,
        action: viewModel.v1State.fallbackRuleAction,
        outboundLabel: nil,
        isFallback: true
    )
}
