// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Unified V1 `代理` (`Proxy`) workspace matching `renderProxy()` in `flx-design.html` 100%:
/// - Row 1 (`page-head`): Left `代理` title + Center compact `renderProxyTopControl()` pill
/// - Row 2 (`row-between`): Left `[节点 | 规则]` segmented pill + Right monochrome `+` button & compact bordered icon group
/// - Body: 100% single-column full-width `V1ProxyNodesView` or `V1ProxyRulesView` (ZERO 2-column legacy split!)
@MainActor @inline(never)
func ProxyWorkspaceView(
    viewModel: AppViewModel,
    themeController: ThemeController,
    localeStore: GlobalLocaleStore,
    middleColumnWidth: Binding<CGFloat>,
    isRailCollapsed: Binding<Bool>,
    initialDetailStripExpanded: Bool = false,
    initialInspectorPresented: Bool = false,
    forceSubTab: ProxySubTab? = nil
) -> AnyView {
    let _ = (middleColumnWidth, isRailCollapsed, initialDetailStripExpanded, initialInspectorPresented)
    let L: (String) -> String = { V1Copy.t(localeStore, $0) }
    let p = FlxCraftPalette.resolve(themeController.resolvedTheme)
    let activeTab = forceSubTab ?? viewModel.v1State.proxySubTab
    let tabs = ProxySubTab.allCases
    let selectedIdx = tabs.firstIndex(of: activeTab) ?? 0

    let titleView = p.t(L("代理"), _fs(34, 2, 21)).flxTrack(-0.3).flxLineLimit(1, trunc: .tail)
    let topControl = V1SharedUI.proxyTopControlPill(viewModel: viewModel, palette: p, localeStore: localeStore)
    let pageHead = flxFitH(
        flxH5(12, titleView.flxNoWrap(), flxSpacer(12), topControl.flxNoWrap(), flxSpacer(12), titleView.flxOpacity(0).flxNoWrap()),
        flxH3(10, titleView, flxSpacer(8), topControl)
    ).flxFrame(height: 32)

    let subSeg = flxSegmented(
        labels: [L("节点"), L("规则")],
        selected: selectedIdx,
        palette: p,
        compact: false
    ) { idx in
        viewModel.openProxySubTab(tabs[idx])
    }

    let rightActions: AnyView
    if activeTab == .subs {
        let allSubKeys = Set(viewModel.subscriptions.map(\.group)).union(["__manual__"])
        let allCollapsed = !allSubKeys.isEmpty && allSubKeys.isSubset(of: viewModel.v1State.collapsedSubGroups)
        let plusBtn = V1SharedUI.primaryPlusButton(help: L("新增订阅或节点"), palette: p) {
            viewModel.lastAddError = nil
            viewModel.isAddSheetPresented = true
        }
        var moreEntries: [V1PopEntry] = [
            .item(title: L("全部测速")) { flxTask { await viewModel.testLatency() } },
            .item(title: L("全部刷新")) { flxTask { await viewModel.refreshAllSubscriptions() } }
        ]
        if !allSubKeys.isEmpty {
            if allCollapsed {
                moreEntries.append(.item(title: L("全部展开")) {
                    viewModel.v1State.collapsedSubGroups.removeAll()
                    viewModel.v1State.notifyChange()
                })
            } else {
                moreEntries.append(.item(title: L("全部收起")) {
                    viewModel.v1State.collapsedSubGroups = allSubKeys
                    viewModel.v1State.notifyChange()
                })
            }
        }
        moreEntries.append(.divider)
        moreEntries.append(.item(title: L("新增订阅")) { viewModel.openSubEditModal(editing: nil) })
        moreEntries.append(.item(title: L("新增节点")) { viewModel.openNodeEditModal(editing: nil) })
        moreEntries.append(.item(title: L("订阅管理与清理"), destructive: true) {
            viewModel.isSubManagerSheetPresented = true
        })
        let iconGroup = V1SharedUI.compactIconGroup([
            V1SharedUI.actionIcon(.speed, help: L("全部测速"), palette: p, size: 14, boxW: 34, boxH: 30, disabled: viewModel.isTestingLatency) {
                flxTask { await viewModel.testLatency() }
            },
            V1SharedUI.actionIcon(.refresh, help: L("全部刷新"), palette: p, size: 14, boxW: 34, boxH: 30, disabled: viewModel.isRefreshingSubscriptions) {
                flxTask { await viewModel.refreshAllSubscriptions() }
            },
            V1SharedUI.morePopButton(entries: moreEntries, palette: p, boxW: 34, boxH: 30, minWidth: 144, help: L("更多操作"))
        ], palette: p)
        rightActions = flxH2(8, plusBtn, iconGroup)
    } else {
        let isTest = viewModel.v1State.rulesTestMode
        let allRuleIds = Set(viewModel.userRules.map(\.id))
        let allExpanded = !allRuleIds.isEmpty && allRuleIds.isSubset(of: viewModel.v1State.expandedRuleIds)
        let plusBtn = V1SharedUI.primaryPlusButton(help: L("新增规则"), palette: p, disabled: isTest) {
            viewModel.openAddRuleSheet()
        }
        var moreEntries: [V1PopEntry] = []
        if isTest {
            moreEntries.append(.item(title: L("取消测试")) {
                viewModel.v1State.rulesTestMode = false
                viewModel.v1State.notifyChange()
            })
        } else {
            moreEntries.append(.item(title: L("测试命中")) {
                viewModel.v1State.rulesTestMode = true
                viewModel.v1State.notifyChange()
            })
            if !allRuleIds.isEmpty {
                if !allExpanded {
                    moreEntries.append(.item(title: L("全部展开")) {
                        viewModel.v1State.expandedRuleIds = allRuleIds
                        viewModel.v1State.notifyChange()
                    })
                }
                if !viewModel.v1State.expandedRuleIds.isEmpty {
                    moreEntries.append(.item(title: L("全部收起")) {
                        viewModel.v1State.expandedRuleIds.removeAll()
                        viewModel.v1State.notifyChange()
                    })
                }
            }
            moreEntries.append(.item(title: L("分流规则库管理")) {
                viewModel.v1State.isRuleDbSheetPresented = true
                viewModel.v1State.notifyChange()
                flxTask { await viewModel.refreshRemoteRuleSets() }
            })
            moreEntries.append(.divider)
            moreEntries.append(.item(title: L("恢复默认推荐规则"), destructive: true) {
                flxTask { _ = await viewModel.applyRecommendedSplitRules() }
            })
        }
        let iconGroup = V1SharedUI.compactIconGroup([
            V1SharedUI.actionIcon(
                .probe,
                help: L(isTest ? "取消测试" : "测试命中"),
                palette: p,
                size: 14.5,
                boxW: 34,
                boxH: 30,
                activeTint: isTest ? p.statusBlue : nil
            ) {
                viewModel.v1State.rulesTestMode.toggle()
                viewModel.v1State.notifyChange()
            },
            V1SharedUI.morePopButton(entries: moreEntries, palette: p, boxW: 34, boxH: 30, minWidth: 144, help: L("更多操作"))
        ], palette: p)
        rightActions = flxH2(8, plusBtn, iconGroup)
    }

    let tabBar = flxH3(10, subSeg, flxSpacer(4), rightActions)

    let bodyContent: AnyView = activeTab == .subs
        ? V1ProxyNodesView(viewModel: viewModel, palette: p, localeStore: localeStore)
        : V1ProxyRulesView(viewModel: viewModel, palette: p, localeStore: localeStore)

    return flxVL(13, [pageHead, tabBar, bodyContent.flxFill()])
        .flxFlexFrame(maxWidth: 820, alignment: .leading)
        .flxPad(.top, 36).flxPadH(24).flxPad(.bottom, 18)
        .flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .flxFillBg(p.stage)
}
