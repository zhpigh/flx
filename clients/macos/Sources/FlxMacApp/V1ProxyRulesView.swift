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
    let L: (String) -> String = { V1Copy.t(localeStore, $0) }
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

        let w2b = viewModel.v1State.wave2b
        let activeGrpName = w2b.activeGroupDisplayName(defaultLabel: L("默认规则"))
        var groupEntries: [V1PopEntry] = [
            .section(L("系统内置")),
            .item(
                title: L("默认规则"),
                count: "\(viewModel.userRules.count)",
                selected: w2b.activeRuleGroupId == "default",
                showCheck: true
            ) {
                w2b.activeRuleGroupId = "default"
                viewModel.v1State.isDefaultRuleGroupActive = true
                viewModel.v1State.notifyChange()
            },
            .item(title: L("复制到我的分组")) {
                let copy = V1CustomRuleGroup(
                    name: L("我的规则组") + " \(w2b.customRuleGroups.count + 1)",
                    ruleIds: viewModel.userRules.map(\.id)
                )
                w2b.customRuleGroups.append(copy)
                w2b.activeRuleGroupId = copy.id
                viewModel.v1State.isDefaultRuleGroupActive = false
                viewModel.v1State.notifyChange()
                viewModel.showToast(V1Copy.f(localeStore, "已复制到分组：{0}", copy.name), tone: .success, logToRuntime: false)
            },
            .divider,
            .section(L("我的分组"))
        ]
        for grp in w2b.customRuleGroups {
            groupEntries.append(.item(
                title: grp.name,
                count: "\(grp.ruleIds.count)",
                selected: w2b.activeRuleGroupId == grp.id,
                showCheck: true
            ) {
                w2b.activeRuleGroupId = grp.id
                viewModel.v1State.isDefaultRuleGroupActive = false
                viewModel.v1State.notifyChange()
            })
        }
        groupEntries.append(.item(title: "+ " + L("新增规则组")) {
            w2b.editingRuleGroupId = nil
            w2b.ruleGroupNameDraft = ""
            w2b.isRuleGroupSheetPresented = true
            viewModel.v1State.notifyChange()
        })
        if w2b.activeRuleGroupId != "default", let cur = w2b.customRuleGroups.first(where: { $0.id == w2b.activeRuleGroupId }) {
            groupEntries.append(.item(title: L("编辑当前规则组")) {
                w2b.editingRuleGroupId = cur.id
                w2b.ruleGroupNameDraft = cur.name
                w2b.isRuleGroupSheetPresented = true
                viewModel.v1State.notifyChange()
            })
        }
        groupEntries.append(.divider)
        groupEntries.append(.item(title: L("恢复默认推荐规则")) {
            w2b.activeRuleGroupId = "default"
            viewModel.v1State.isDefaultRuleGroupActive = true
            viewModel.v1State.notifyChange()
            flxTask { _ = await viewModel.applyRecommendedSplitRules() }
        })
        let groupMenu = V1SharedUI.unifiedSegPopButton(label: activeGrpName, entries: groupEntries, palette: p, minWidth: 218)
        let testMatch: InstantRuleMatchPreview? = testing && !testInput.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            ? v1MatchRuleForTest(query: testInput, kind: testKind, viewModel: viewModel, localeStore: localeStore)
            : nil

        let unifiedBar: AnyView
        if testing {
            let kindLabel = L(testKind == "app" ? "应用" : "地址")
            let kindEntries: [V1PopEntry] = [
                .item(title: L("地址"), selected: testKind == "addr", showCheck: true) { bag.wrappedValue.s1 = "addr" },
                .item(title: L("应用"), selected: testKind == "app", showCheck: true) { bag.wrappedValue.s1 = "app" }
            ]
            let kindMenu = V1SharedUI.unifiedSegPopButton(label: kindLabel, entries: kindEntries, palette: p, minWidth: 112)
            let vDiv = flxVDivider(p.hairline, height: 16)
            let placeholder = L(testKind == "app" ? "输入应用名称测试命中（如 Cursor、WeChat）..." : "输入域名或 IP 测试命中（如 claude.ai、baidu.com）...")
            var rightParts: [AnyView] = []
            if let hit = testMatch {
                let hitCol = v1RuleActionColor(hit.action, palette: p)
                let actLbl = v1RuleActionLabel(hit.action, localeStore: localeStore)
                let hitLabel: String
                if let rid = hit.matchedRuleId, let idx = viewModel.userRules.firstIndex(where: { $0.id == rid }) {
                    hitLabel = V1Copy.f(localeStore, "命中 #{0} · {1}", "\(idx + 1)", actLbl)
                } else {
                    hitLabel = V1Copy.f(localeStore, "命中兜底 · {0}", actLbl)
                }
                rightParts.append(
                    flxText(hitLabel, 10.5, .medium, hitCol)
                        .flxPadH(7).flxFrame(height: 20)
                        .craftBg(hitCol.opacity(p.isDark ? 0.14 : 0.10), radius: 5)
                )
            }
            rightParts.append(
                _flxPlainBtn(p.ic("xmark", _fs(20, 1, 22)).flxFrame(width: 24, height: 24)) {
                    viewModel.v1State.rulesTestMode = false
                    bag.wrappedValue.s2 = ""
                    viewModel.v1State.notifyChange()
                }.flxHelp(L("退出测试"))
            )
            unifiedBar = V1SharedUI.unifiedBar(
                left: flxH3(0, groupMenu, vDiv, kindMenu),
                center: flxTextField(placeholder, text: testBind, size: 12, color: p.textPrimary).flxPadH(10),
                right: flxHL(6, rightParts).flxPadH(6),
                palette: p
            )
        } else {
            let filterOpts: [(String, String)] = [("all", L("全部")), ("proxy", L("代理")), ("direct", L("直连")), ("block", L("拦截"))]
            let filterLbl = filterOpts.first(where: { $0.0 == actionFilter })?.1 ?? L("全部")
            let actionEntries: [V1PopEntry] = filterOpts.map { opt in
                .item(title: opt.1, selected: actionFilter == opt.0, showCheck: true) { bag.wrappedValue.s0 = opt.0 }
            }
            let actionMenu = V1SharedUI.unifiedSegPopButton(label: filterLbl, entries: actionEntries, palette: p, minWidth: 112)
            unifiedBar = V1SharedUI.unifiedBar(
                left: groupMenu,
                center: flxTextField(L("搜索规则、地址、应用或节点..."), text: searchBind, size: 12, color: p.textPrimary).flxPadH(10),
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
            let title = v1RuleDisplayTitle(rule, localeStore: localeStore).lowercased()
            let outbound = viewModel.humanizedRuleOutboundLabel(for: rule.outbound).lowercased()
            let tags = v1RuleExpandedItems(rule).map { $0.lowercased() }.joined(separator: " ")
            return title.contains(q)
                || rule.conditionValue.lowercased().contains(q)
                || outbound.contains(q)
                || tags.contains(q)
                || v1RuleActionLabel(act, localeStore: localeStore).lowercased().contains(q)
        }

        var topItems: [AnyView] = [unifiedBar]
        if let quick = quickPreview {
            let hitCol = v1RuleActionColor(quick.action, palette: p)
            let exitSuffix = quick.outboundLabel.map { " · \($0)" } ?? ""
            let actLbl = v1RuleActionLabel(quick.action, localeStore: localeStore)
            topItems.append(
                flxH5(7,
                    p.t(L("域名命中预演"), _fs(22, 0, 23)),
                    p.n(quick.query, _fs(22, 1, 21, 5)),
                    p.t("→", _fs(22, 0, 23)),
                    flxText("\(L(quick.matchedRuleName)) · \(actLbl)\(exitSuffix)", 10.5, .medium, hitCol)
                        .flxPadH(7).flxFrame(height: 20)
                        .craftBg(hitCol.opacity(p.isDark ? 0.14 : 0.10), radius: 5),
                    flxH3(4,
                        flxSpacer(4),
                        _flxPlainBtn(p.t(L("定位高亮"), _fs(22, 0, 22)).flxPadH(6).flxFrame(height: 22)) {
                            bag.wrappedValue.s1 = "addr"
                            bag.wrappedValue.s2 = quick.query
                            viewModel.v1State.rulesTestMode = true
                            viewModel.v1State.ruleSearchQuery = ""
                            viewModel.v1State.notifyChange()
                        },
                        p.b(L("+ 建规则"), nil, _bf(22, 8, 22, false, false)) { viewModel.openAddRuleSheet() }
                    )
                )
                .flxPad(11, 7)
                .craftElevatedCard(palette: p, cornerRadius: 9)
            )
        }

        var cardRows: [AnyView] = []
        if filteredRules.isEmpty {
            cardRows.append(p.t(L("没有匹配的规则"), _fs(24, 0, 22)).flxPad(14, 14).flxFillWLead())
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
                    palette: p,
                    localeStore: localeStore
                ))
            }
        }

        // Bottom Pinned Row: `兜底规则`
        cardRows.append(p.div())
        cardRows.append(v1FallbackRuleRowView(
            testing: testing,
            testMatch: testMatch,
            viewModel: viewModel,
            palette: p,
            localeStore: localeStore
        ))

        let rulesCard = flxVL(0, cardRows).flxClip().craftElevatedCard(palette: p, cornerRadius: 10)
        var scrollItems: [AnyView] = [rulesCard]

        // Card Footer (ONLY when default rule group is active)
        if viewModel.v1State.isDefaultRuleGroupActive {
            let rsCount = viewModel.v1State.remoteRuleSets.count
            let rsSuffix = rsCount > 0 ? V1Copy.f(localeStore, " · 已关联 {0} 个远程集", "\(rsCount)") : ""
            scrollItems.append(
                flxH4(8,
                    p.n(V1Copy.f(localeStore, "内置规则库（GeoSite / GeoIP）· {0}{1}", viewModel.v1State.geoVersion, rsSuffix), _fs(22, 0, 23, 1)).flxFillWLead(),
                    flxSpacer(4),
                    _flxPlainBtn(p.t(L("管理"), _fs(22, 1, 22)).flxPadH(6).flxFrame(height: 22)) {
                        viewModel.v1State.isRuleDbSheetPresented = true
                        viewModel.v1State.notifyChange()
                        flxTask { await viewModel.refreshRemoteRuleSets() }
                    },
                    _flxPlainTask(p.t(L("检查更新"), _fs(22, 1, 22)).flxPadH(6).flxFrame(height: 22)) {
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
