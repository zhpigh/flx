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
        let plusMenu = V1SharedUI.primaryPlusMenu(
            items: [
                .item(L("新增订阅"), icon: "link") { viewModel.openSubEditModal(editing: nil) },
                .item(L("新增节点"), icon: "plus.circle") { viewModel.openNodeEditModal(editing: nil) },
                .item(L("粘贴链接 / 扫码导入"), icon: "qrcode.viewfinder") {
                    viewModel.lastAddError = nil
                    viewModel.isAddSheetPresented = true
                },
                .divider,
                .item(L("订阅管理与清理"), icon: "slider.horizontal.3") {
                    viewModel.isSubManagerSheetPresented = true
                }
            ],
            help: L("新增订阅或节点"),
            palette: p
        )
        let moreItems: [FlxMenuItem] = [
            .item(L("全部测速"), icon: "bolt") { flxTask { await viewModel.testLatency() } },
            .item(L("全部刷新"), icon: "arrow.clockwise") { flxTask { await viewModel.refreshAllSubscriptions() } },
            .divider,
            .item(L(allCollapsed ? "全部展开" : "全部收起"), icon: allCollapsed ? "chevron.down" : "chevron.up") {
                if allCollapsed {
                    viewModel.v1State.collapsedSubGroups.removeAll()
                } else {
                    viewModel.v1State.collapsedSubGroups = allSubKeys
                }
                viewModel.v1State.notifyChange()
            },
            .divider,
            .item(L("订阅管理与清理"), icon: "slider.horizontal.3") {
                viewModel.isSubManagerSheetPresented = true
            }
        ]
        let iconGroup = V1SharedUI.compactIconGroup([
            V1SharedUI.actionIcon(.speed, help: L("全部测速"), palette: p, disabled: viewModel.isTestingLatency) {
                flxTask { await viewModel.testLatency() }
            },
            V1SharedUI.actionIcon(.refresh, help: L("全部刷新"), palette: p, disabled: viewModel.isRefreshingSubscriptions) {
                flxTask { await viewModel.refreshAllSubscriptions() }
            },
            V1SharedUI.moreMenuButton(items: moreItems, palette: p, boxW: 32, boxH: 28, help: L("更多操作"))
        ], palette: p)
        rightActions = flxH2(8, plusMenu, iconGroup)
    } else {
        let isTest = viewModel.v1State.rulesTestMode
        let allRuleIds = Set(viewModel.userRules.map(\.id))
        let allExpanded = !allRuleIds.isEmpty && allRuleIds.isSubset(of: viewModel.v1State.expandedRuleIds)
        let plusBtn = V1SharedUI.primaryPlusButton(help: L("新增规则"), palette: p, disabled: isTest) {
            viewModel.openAddRuleSheet()
        }
        let moreItems: [FlxMenuItem] = [
            .item(L(isTest ? "退出命中测试" : "命中测试"), icon: "scope") {
                viewModel.v1State.rulesTestMode.toggle()
                viewModel.v1State.notifyChange()
            },
            .item(L(allExpanded ? "全部收起" : "全部展开"), icon: allExpanded ? "chevron.up" : "chevron.down") {
                if allExpanded {
                    viewModel.v1State.expandedRuleIds.removeAll()
                } else {
                    viewModel.v1State.expandedRuleIds = allRuleIds
                }
                viewModel.v1State.notifyChange()
            },
            .divider,
            .item(L("分流规则库管理"), icon: "tray.full") {
                viewModel.v1State.isRuleDbSheetPresented = true
                viewModel.v1State.notifyChange()
                flxTask { await viewModel.refreshRemoteRuleSets() }
            }
        ]
        let iconGroup = V1SharedUI.compactIconGroup([
            V1SharedUI.actionIcon(
                .probe,
                help: L(isTest ? "退出命中测试" : "命中测试"),
                palette: p,
                size: 14.5,
                activeTint: isTest ? p.statusBlue : nil
            ) {
                viewModel.v1State.rulesTestMode.toggle()
                viewModel.v1State.notifyChange()
            },
            V1SharedUI.iconAction(
                allExpanded ? "rectangle.compress.vertical" : "rectangle.expand.vertical",
                help: L(allExpanded ? "全部收起" : "全部展开"),
                palette: p,
                disabled: viewModel.userRules.isEmpty
            ) {
                if allExpanded {
                    viewModel.v1State.expandedRuleIds.removeAll()
                } else {
                    viewModel.v1State.expandedRuleIds = allRuleIds
                }
                viewModel.v1State.notifyChange()
            },
            V1SharedUI.moreMenuButton(items: moreItems, palette: p, boxW: 32, boxH: 28, help: L("更多操作"))
        ], palette: p)
        rightActions = flxH2(8, plusBtn, iconGroup)
    }

    let tabBar = flxH3(10, subSeg, flxSpacer(4), rightActions)

    let bodyContent: AnyView = activeTab == .subs
        ? V1ProxyNodesView(viewModel: viewModel, palette: p, localeStore: localeStore)
        : V1ProxyRulesView(viewModel: viewModel, palette: p, localeStore: localeStore)

    return flxVL(13, [pageHead, tabBar, bodyContent.flxFill()])
        .flxFlexFrame(maxWidth: 720, alignment: .leading)
        .flxPad(.top, 36).flxPadH(22).flxPad(.bottom, 18)
        .flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .flxFillBg(p.stage)
}
