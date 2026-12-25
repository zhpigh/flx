// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// V1 `代理 → 规则` (`renderRulesList` in `flx-design.html` L7302-7665):
/// - Unified `34pt` bar (`[默认规则 ▾ | 搜索规则、地址、应用或节点... | 全部 ▾]`) + Test Mode bar
/// - Instant 1-line `域名命中预演` bar directly below unified-bar
/// - Single-column full-width Rules Card + bottom pinned `兜底规则` row + default-only `内置规则库` footer
@MainActor @inline(never)
func V1ProxyRulesView(
    viewModel: AppViewModel,
    palette p: FlxCraftPalette,
    localeStore: GlobalLocaleStore
) -> AnyView {
    return _flxBagState(_FlxBag(s0: "all", s1: "addr", s2: "")) { bag in
        let actionFilter = bag.wrappedValue.s0
        let testKind = bag.wrappedValue.s1
        let testInput = bag.wrappedValue.s2
        let testing = viewModel.v1State.rulesTestMode

        let searchBind = Binding<String>(
            get: { viewModel.v1State.ruleSearchQuery },
            set: { viewModel.v1State.ruleSearchQuery = $0; viewModel.v1State.notifyChange() }
        )
        let testBind = Binding<String>(get: { bag.wrappedValue.s2 }, set: { bag.wrappedValue.s2 = $0 })

        let groupItems: [FlxMenuItem] = [
            .item("默认规则（\(viewModel.userRules.count)）", icon: viewModel.v1State.isDefaultRuleGroupActive ? "checkmark" : nil) {
                viewModel.v1State.isDefaultRuleGroupActive = true
                viewModel.v1State.notifyChange()
            },
            .divider,
            .item("恢复默认推荐规则", icon: "arrow.counterclockwise") {
                flxTask { _ = await viewModel.applyRecommendedSplitRules() }
            }
        ]
        let groupMenu = V1SharedUI.unifiedSegMenu(label: "默认规则", items: groupItems, palette: p)
        let testMatch: InstantRuleMatchPreview? = testing && !testInput.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            ? v1MatchRuleForTest(query: testInput, kind: testKind, viewModel: viewModel)
            : nil

        let unifiedBar: AnyView
        if testing {
            let kindLabel = testKind == "app" ? "应用" : "地址"
            let kindMenu = V1SharedUI.unifiedSegMenu(
                label: kindLabel,
                items: [
                    .item("地址", icon: testKind == "addr" ? "checkmark" : nil) { bag.wrappedValue.s1 = "addr" },
                    .item("应用", icon: testKind == "app" ? "checkmark" : nil) { bag.wrappedValue.s1 = "app" }
                ],
                palette: p
            )
            let vDiv = Rectangle().fill(p.borderStrong.opacity(0.85)).flxFrame(width: 0.5, height: 18)
            let placeholder = testKind == "app" ? "输入应用名称测试命中（如 Cursor、WeChat）..." : "输入域名或 IP 测试命中（如 claude.ai、baidu.com）..."
            var rightParts: [AnyView] = []
            if let hit = testMatch {
                let hitCol = v1RuleActionColor(hit.action, palette: p)
                let hitLabel: String
                if let rid = hit.matchedRuleId, let idx = viewModel.userRules.firstIndex(where: { $0.id == rid }) {
                    hitLabel = "命中 #\(idx + 1) · \(v1RuleActionLabel(hit.action))"
                } else {
                    hitLabel = "命中兜底 · \(v1RuleActionLabel(hit.action))"
                }
                rightParts.append(
                    flxText(hitLabel, 10.5, .medium, hitCol)
                        .flxPadH(7).flxFrame(height: 20)
                        .craftBg(hitCol.opacity(p.isDark ? 0.14 : 0.10), radius: 5)
                )
            }
            rightParts.append(
                _flxPlainBtn(p.ic("xmark", _fs(20, 2, 22)).flxFrame(width: 24, height: 24)) {
                    viewModel.v1State.rulesTestMode = false
                    bag.wrappedValue.s2 = ""
                    viewModel.v1State.notifyChange()
                }.flxHelp("退出测试")
            )
            unifiedBar = V1SharedUI.unifiedBar(
                left: flxH3(0, groupMenu, vDiv, kindMenu),
                center: flxTextField(placeholder, text: testBind, size: 12, color: p.textPrimary).flxPadH(10),
                right: flxHL(6, rightParts).flxPadH(6),
                palette: p
            )
        } else {
            let filterOpts: [(String, String)] = [("all", "全部"), ("proxy", "代理"), ("direct", "直连"), ("block", "拦截")]
            let filterLbl = filterOpts.first(where: { $0.0 == actionFilter })?.1 ?? "全部"
            let actionMenu = V1SharedUI.unifiedSegMenu(
                label: filterLbl,
                items: filterOpts.map { opt in
                    .item(opt.1, icon: actionFilter == opt.0 ? "checkmark" : nil) { bag.wrappedValue.s0 = opt.0 }
                },
                palette: p
            )
            unifiedBar = V1SharedUI.unifiedBar(
                left: groupMenu,
                center: flxTextField("搜索规则、地址、应用或节点...", text: searchBind, size: 12, color: p.textPrimary).flxPadH(10),
                right: actionMenu,
                palette: p
            )
        }

        let q = viewModel.v1State.ruleSearchQuery.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        let quickPreview: InstantRuleMatchPreview? = (!testing && !q.isEmpty) ? viewModel.instantRuleMatchPreview(for: q) : nil

        let filteredRules: [UserRuleView] = viewModel.userRules.filter { rule in
            let act = v1RuleAction(for: rule)
            if !testing && actionFilter != "all" && act != actionFilter { return false }
            guard !testing && !q.isEmpty else { return true }
            let title = v1RuleDisplayTitle(rule).lowercased()
            let outbound = viewModel.humanizedRuleOutboundLabel(for: rule.outbound).lowercased()
            let tags = v1RuleExpandedItems(rule).map { $0.lowercased() }.joined(separator: " ")
            return title.contains(q)
                || rule.conditionValue.lowercased().contains(q)
                || outbound.contains(q)
                || tags.contains(q)
                || v1RuleActionLabel(act).contains(q)
        }

        var topItems: [AnyView] = [unifiedBar]
        if let quick = quickPreview {
            let hitCol = v1RuleActionColor(quick.action, palette: p)
            let exitSuffix = quick.outboundLabel.map { " · \($0)" } ?? ""
            topItems.append(
                flxH5(7,
                    p.t("域名命中预演", _fs(22, 0, 23)),
                    p.n(quick.query, _fs(22, 1, 21, 5)),
                    p.t("→", _fs(22, 0, 23)),
                    flxText("\(quick.matchedRuleName) · \(v1RuleActionLabel(quick.action))\(exitSuffix)", 10.5, .medium, hitCol)
                        .flxPadH(7).flxFrame(height: 20)
                        .craftBg(hitCol.opacity(p.isDark ? 0.14 : 0.10), radius: 5),
                    flxH3(4,
                        flxSpacer(4),
                        _flxPlainBtn(p.t("定位高亮", _fs(22, 0, 22)).flxPadH(6).flxFrame(height: 22)) {
                            bag.wrappedValue.s1 = "addr"
                            bag.wrappedValue.s2 = quick.query
                            viewModel.v1State.rulesTestMode = true
                            viewModel.v1State.ruleSearchQuery = ""
                            viewModel.v1State.notifyChange()
                        },
                        p.b("+ 建规则", nil, _bf(22, 8, 22, false, false)) { viewModel.openAddRuleSheet() }
                    )
                )
                .flxPad(11, 7)
                .craftElevatedCard(palette: p, cornerRadius: 9)
            )
        }

        var cardRows: [AnyView] = []
        if filteredRules.isEmpty {
            cardRows.append(p.t("没有匹配的规则", _fs(24, 0, 22)).flxPad(14, 14).flxFillWLead())
        } else {
            for (idx, rule) in filteredRules.enumerated() {
                if idx > 0 { cardRows.append(p.div()) }
                let isHit = testing && testMatch?.matchedRuleId == rule.id
                let isDimmed = testing && testMatch != nil && !isHit
                let expanded = viewModel.v1State.expandedRuleIds.contains(rule.id) || isHit
                cardRows.append(v1RuleRowView(
                    rule: rule,
                    index: idx,
                    total: filteredRules.count,
                    isHit: isHit,
                    isDimmed: isDimmed,
                    expanded: expanded,
                    testing: testing,
                    viewModel: viewModel,
                    palette: p
                ))
            }
        }

        // Bottom Pinned Row: `兜底规则`
        cardRows.append(p.div())
        cardRows.append(v1FallbackRuleRowView(
            testing: testing,
            testMatch: testMatch,
            viewModel: viewModel,
            palette: p
        ))

        let rulesCard = flxVL(0, cardRows).flxClip().craftElevatedCard(palette: p, cornerRadius: 10)
        var scrollItems: [AnyView] = [rulesCard]

        // Card Footer (ONLY when default rule group is active)
        if viewModel.v1State.isDefaultRuleGroupActive {
            let rsCount = viewModel.v1State.remoteRuleSets.count
            let rsSuffix = rsCount > 0 ? " · 已关联 \(rsCount) 个远程集" : ""
            scrollItems.append(
                flxH4(8,
                    p.n("内置规则库（GeoSite / GeoIP）· \(viewModel.v1State.geoVersion)\(rsSuffix)", _fs(22, 0, 23, 1)).flxFillWLead(),
                    flxSpacer(4),
                    _flxPlainBtn(p.t("管理", _fs(22, 1, 22)).flxPadH(6).flxFrame(height: 22)) {
                        viewModel.v1State.isRuleDbSheetPresented = true
                        viewModel.v1State.notifyChange()
                        flxTask { await viewModel.refreshRemoteRuleSets() }
                    },
                    _flxPlainTask(p.t("检查更新", _fs(22, 1, 22)).flxPadH(6).flxFrame(height: 22)) {
                        await viewModel.triggerGeoSiteUpdate()
                    }
                )
                .flxPadH(4)
            )
        }

        let scrollBody = flxScroll(.vertical, indicators: false,
            flxVL(10, scrollItems).flxPad(.bottom, 16)
        ).flxClip().flxFill()

        topItems.append(scrollBody)
        return flxVL(10, topItems).flxFill()
    }
}
