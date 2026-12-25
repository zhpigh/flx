// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Custom Rule Group Create / Rename Modal (`MAC-06`) + Fallback Rule Modal with Exit & Strategy (`MAC-07`).
@MainActor @inline(never)
func V1RuleGroupModalView(
    viewModel: AppViewModel,
    themeController: ThemeController,
    localeStore: GlobalLocaleStore
) -> AnyView {
    let L: (String) -> String = { V1Copy.t(localeStore, $0) }
    let p = FlxCraftPalette.resolve(themeController.resolvedTheme)
    let w = viewModel.v1State.wave2b
    let isEdit = w.editingRuleGroupId != nil
    let nameBind = Binding<String>(
        get: { w.ruleGroupNameDraft },
        set: { w.ruleGroupNameDraft = $0; viewModel.v1State.notifyChange() }
    )
    let canSave = !_flxTrim(w.ruleGroupNameDraft).isEmpty

    return flxVL(12, [
        flxSp2(8, p.t(L(isEdit ? "编辑规则组" : "新增规则组"), _fs(30, 2, 21)), _flxPlainBtn(p.ic("xmark", _fs(22, 1, 22)).flxFrame(width: 24, height: 24)) {
            w.isRuleGroupSheetPresented = false; viewModel.v1State.notifyChange()
        }),
        flxV2(5,
            p.t(L("规则组名称"), _fs(22, 1, 22)),
            flxTextField(L("例如：办公分流"), text: nameBind, color: p.textPrimary).flxPad(10, 7).flxBox(p, 9, 5, 7)
        ),
        flxHL(8, [
            isEdit ? p.b(L("删除"), nil, _bf(30, 12, 24, true, false)) {
                if let eid = w.editingRuleGroupId {
                    w.customRuleGroups.removeAll { $0.id == eid }
                    if w.activeRuleGroupId == eid {
                        w.activeRuleGroupId = "default"
                        viewModel.v1State.isDefaultRuleGroupActive = true
                    }
                }
                w.isRuleGroupSheetPresented = false; viewModel.v1State.notifyChange()
                viewModel.showToast(L("已删除规则组"), tone: .info, logToRuntime: false)
            } : AnyView(EmptyView()),
            flxSpacer(),
            p.b(L("取消"), nil, _bf(30, 14, 24, false, false)) {
                w.isRuleGroupSheetPresented = false; viewModel.v1State.notifyChange()
            },
            p.pb(L("保存"), nil, _bf(30, 16, 24, false, !canSave)) {
                let clean = _flxTrim(w.ruleGroupNameDraft)
                guard !clean.isEmpty else { return }
                if let eid = w.editingRuleGroupId, let idx = w.customRuleGroups.firstIndex(where: { $0.id == eid }) {
                    w.customRuleGroups[idx].name = clean
                } else {
                    let grp = V1CustomRuleGroup(name: clean, ruleIds: viewModel.userRules.map(\.id))
                    w.customRuleGroups.append(grp)
                    w.activeRuleGroupId = grp.id
                    viewModel.v1State.isDefaultRuleGroupActive = false
                }
                w.isRuleGroupSheetPresented = false; viewModel.v1State.notifyChange()
                viewModel.showToast(V1Copy.f(localeStore, isEdit ? "已更新规则组：{0}" : "已创建规则组：{0}", clean), tone: .success, logToRuntime: false)
            }
        ])
    ])
    .flxPad(20).flxFrame(width: 400).flxFillBg(p.stage)
    .preferredColorScheme(themeController.preference.preferredColorScheme).flxAny()
}

/// Full SSOT `兜底规则` modal with Action (`代理 | 直连 | 拦截`) + Exit Node & Strategy picker when action = `proxy`.
@MainActor @inline(never)
func V1FallbackRuleModalView(
    viewModel: AppViewModel,
    themeController: ThemeController,
    localeStore: GlobalLocaleStore
) -> AnyView {
    let L: (String) -> String = { V1Copy.t(localeStore, $0) }
    let p = FlxCraftPalette.resolve(themeController.resolvedTheme)
    let w = viewModel.v1State.wave2b
    let acts = [("proxy", L("代理")), ("direct", L("直连")), ("block", L("拦截"))]
    let strats = [("fastest", L("速度优先")), ("failover", L("故障转移")), ("random", L("随机均衡"))]

    return _flxBagState(_FlxBag(s0: viewModel.v1State.fallbackRuleAction, s1: w.fallbackExit, s2: w.fallbackStrategy)) { bag in
        let actIdx = acts.firstIndex(where: { $0.0 == bag.wrappedValue.s0 }) ?? 0
        let stratIdx = strats.firstIndex(where: { $0.0 == bag.wrappedValue.s2 }) ?? 0

        var rows: [AnyView] = [
            flxSp2(8, p.t(L("兜底规则"), _fs(30, 2, 21)), _flxPlainBtn(p.ic("xmark", _fs(22, 1, 22)).flxFrame(width: 24, height: 24)) {
                w.isFallbackSheetPresented = false; viewModel.v1State.notifyChange()
            }),
            p.t(L("未命中任何自定义规则的流量将按此方式处理"), _fs(23, 0, 22, 2)),
            flxV2(6,
                p.t(L("连接方式"), _fs(22, 1, 22)),
                flxSegmented(labels: acts.map(\.1), selected: actIdx, palette: p, equalWidth: true) { idx in
                    bag.wrappedValue.s0 = acts[idx].0
                }
            )
        ]

        if bag.wrappedValue.s0 == "proxy" {
            let curExit = bag.wrappedValue.s1
            let exitTitle = curExit == "all" ? L("默认出口（跟随首页）") : curExit
            var exitEntries: [V1PopEntry] = [
                .item(title: L("默认出口（跟随首页）"), selected: curExit == "all", showCheck: true) { bag.wrappedValue.s1 = "all" }
            ]
            for sub in viewModel.subscriptions.prefix(6) {
                exitEntries.append(.item(title: sub.group, selected: curExit == sub.group, showCheck: true) { bag.wrappedValue.s1 = sub.group })
            }
            if !viewModel.routableUserNodes.isEmpty {
                exitEntries.append(.divider)
                for n in viewModel.routableUserNodes.prefix(10) {
                    let lbl = viewModel.humanizedNodeLabel(n)
                    exitEntries.append(.item(title: lbl, selected: curExit == n.name, showCheck: true) { bag.wrappedValue.s1 = n.name })
                }
            }
            rows.append(
                flxV2(6,
                    p.t(L("使用出口"), _fs(22, 1, 22)),
                    v1PopMenuButton(entries: exitEntries, palette: p, minWidth: 260, accessibilityLabel: L("使用出口")) { _ in
                        flxH3(8, p.t(exitTitle, _fs(24, 1, 21, 1)), flxSpacer(4), p.ic("chevron.down", _fs(18, 1, 23)))
                            .flxPadH(10).flxFrame(height: 32).flxFillWLead().flxBox(p, 9, 5, 7)
                    }
                )
            )
            rows.append(
                flxV2(6,
                    p.t(L("节点策略"), _fs(22, 1, 22)),
                    flxSegmented(labels: strats.map(\.1), selected: stratIdx, palette: p, compact: true, equalWidth: true) { idx in
                        bag.wrappedValue.s2 = strats[idx].0
                    }
                )
            )
        }

        rows.append(
            flxHL(8, [
                flxSpacer(),
                p.b(L("取消"), nil, _bf(30, 14, 24, false, false)) {
                    w.isFallbackSheetPresented = false; viewModel.v1State.notifyChange()
                },
                p.pb(L("保存"), nil, _bf(30, 16, 24, false, false)) {
                    viewModel.v1State.fallbackRuleAction = bag.wrappedValue.s0
                    w.fallbackExit = bag.wrappedValue.s1
                    w.fallbackStrategy = bag.wrappedValue.s2
                    w.isFallbackSheetPresented = false; viewModel.v1State.notifyChange()
                    viewModel.showToast(L("已更新兜底规则"), tone: .success, logToRuntime: false)
                }
            ])
        )
        return flxVL(12, rows)
            .flxPad(20).flxFrame(width: 420).flxFillBg(p.stage)
            .preferredColorScheme(themeController.preference.preferredColorScheme).flxAny()
    }
}
