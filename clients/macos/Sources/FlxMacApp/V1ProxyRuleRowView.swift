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

    let chev = p.ic(expanded ? "chevron.down" : "chevron.right", _fs(19, 2, 22)).flxFrame(width: 24, height: 24)
    var leftParts: [AnyView] = [chev, p.t(title, _fs(25, 1, 21, 1))]
    if isHit {
        leftParts.append(
            flxText(L("命中"), 10, .medium, hitCol)
                .flxPadH(5).flxFrame(height: 17)
                .craftBg(hitCol.opacity(p.isDark ? 0.14 : 0.10), radius: 4)
        )
    }
    leftParts.append(
        V1SharedUI.rulePill(action: action, exitLabel: exitTxt, palette: p, localeStore: localeStore, disabled: testing) {
            viewModel.openEditRuleSheet(rule)
        }
    )

    var moreItems: [FlxMenuItem] = [.item(L("编辑"), icon: "pencil") { viewModel.openEditRuleSheet(rule) }]
    if index > 0 {
        moreItems.append(.item(L("上移"), icon: "arrow.up") { flxTask { _ = await viewModel.moveRule(id: rule.id, by: -1) } })
    }
    if index < total - 1 {
        moreItems.append(.item(L("下移"), icon: "arrow.down") { flxTask { _ = await viewModel.moveRule(id: rule.id, by: 1) } })
    }
    moreItems.append(.divider)
    moreItems.append(.item(L("删除"), icon: "trash", destructive: true) {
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
            V1SharedUI.moreMenuButton(items: moreItems, palette: p, boxW: 26, boxH: 24, help: L("更多操作"))
        )
        .flxPad(EdgeInsets(top: 8, leading: 8, bottom: 8, trailing: 10))
        .flxFillBg(isHit ? hitCol.opacity(p.isDark ? 0.12 : 0.08) : (hovered ? p.rowHoverFill : .clear))
        .flxOverlay(alignment: .leading, isHit ? Rectangle().fill(hitCol).flxFrame(width: 2) : AnyView(EmptyView()))
    }

    var stack: [AnyView] = [mainRow]
    if expanded {
        let tagLabel = L(v1IsAppRule(rule) ? "应用" : "地址")
        let items = v1RuleExpandedItems(rule)
        var chips: [AnyView] = []
        for item in items {
            chips.append(
                p.n(item, _fs(21, 0, 21, 5))
                    .flxPadH(7).flxFrame(height: 21)
                    .craftBoxSurface(fill: p.cardSurface, border: p.cardBorder, radius: 5, lineWidth: 0.5)
            )
        }
        let expandRow = flxH3(8,
            p.t(tagLabel, _fs(20, 0, 22)).flxPadH(5).flxFrame(height: 18).flxBg(p, 10, 4),
            flxHL(6, chips),
            flxSpacer(0)
        )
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
    let fbMenuItems: [FlxMenuItem] = [
        .item(L("代理（默认出口）"), icon: fbAction == "proxy" ? "checkmark" : nil) {
            viewModel.v1State.fallbackRuleAction = "proxy"; viewModel.v1State.notifyChange()
        },
        .item(L("直连"), icon: fbAction == "direct" ? "checkmark" : nil) {
            viewModel.v1State.fallbackRuleAction = "direct"; viewModel.v1State.notifyChange()
        },
        .item(L("拦截"), icon: fbAction == "block" ? "checkmark" : nil) {
            viewModel.v1State.fallbackRuleAction = "block"; viewModel.v1State.notifyChange()
        }
    ]
    var fbLeft: [AnyView] = [
        flxActionIcon(.fallbackPin, size: 12.5, color: p.textTertiary).flxFrame(width: 24, height: 24),
        p.t(L("兜底规则"), _fs(25, 1, 21, 1))
    ]
    if fbHit {
        fbLeft.append(
            flxText(L("命中"), 10, .medium, fbHitCol)
                .flxPadH(5).flxFrame(height: 17)
                .craftBg(fbHitCol.opacity(p.isDark ? 0.14 : 0.10), radius: 4)
        )
    }
    fbLeft.append(
        flxMenu(
            fbMenuItems,
            label: V1SharedUI.rulePill(action: fbAction, exitLabel: nil, palette: p, localeStore: localeStore, disabled: testing) {},
            fixed: true
        )
    )
    return flxH4(8,
        flxHL(6, fbLeft).flxFillWLead(),
        flxSpacer(4),
        CraftToggleSwitch(isOn: true, activeColor: p.accent, palette: p, compact: true, disabled: true, accessibilityLabel: L("兜底规则")) { _ in },
        V1SharedUI.moreMenuButton(items: fbMenuItems, palette: p, boxW: 26, boxH: 24, help: L("更多操作"))
    )
    .flxPad(EdgeInsets(top: 9, leading: 8, bottom: 9, trailing: 10))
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
