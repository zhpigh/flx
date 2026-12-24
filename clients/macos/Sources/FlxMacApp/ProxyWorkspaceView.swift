// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Unified V1 `代理` (`Proxy`) workspace:
/// - Top bar with centered `[节点 | 规则]` segmented switch (`连接` cleanly hidden in V1)
/// - `节点` sub-tab: inline subscription sync-error retry strip + Add Node / Add Sub modal triggers + `ConnectView`
/// - `规则` sub-tab: `RulesPageView` with instant Domain Match Preview & Rule DB footer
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
    let p = FlxCraftPalette.resolve(themeController.resolvedTheme)
    let activeTab = forceSubTab ?? viewModel.v1State.proxySubTab
    let tabs = ProxySubTab.allCases
    let selectedIdx = tabs.firstIndex(of: activeTab) ?? 0

    let topControl = flxSegmented(
        labels: ["节点", "规则"],
        selected: selectedIdx,
        palette: p,
        compact: true
    ) { idx in
        viewModel.openProxySubTab(tabs[idx])
    }

    let rightActions: AnyView
    if activeTab == .subs {
        rightActions = flxH3(6,
            p.b("新增订阅", "link", _bf(26, 9, 22, false, false)) {
                viewModel.openSubEditModal(editing: nil)
            },
            p.b("新增节点", "plus", _bf(26, 9, 22, false, false)) {
                viewModel.openNodeEditModal(editing: nil)
            },
            p.ub(localeStore, _Uk.subs_manager_title, "slider.horizontal.3", _bf(26, 9, 22, false, false)) {
                viewModel.isSubManagerSheetPresented = true
            }
        )
    } else {
        rightActions = flxH2(6,
            p.b("规则库", "tray.full", _bf(26, 9, 22, false, false)) {
                viewModel.v1State.isRuleDbSheetPresented = true
                viewModel.v1State.notifyChange()
                flxTask { await viewModel.refreshRemoteRuleSets() }
            },
            p.upb(localeStore, _Uk.rules_add_btn, "plus", _bf(26, 10, 22, false, false)) {
                viewModel.openAddRuleSheet()
            }
        )
    }

    let topBar = flxH3(10,
        p.t("代理", _fs(34, 2, 21)).flxTrack(-0.3).flxFrame(width: 96, alignment: .leading),
        flxH3(0, flxSpacer(4), topControl, flxSpacer(4)),
        rightActions
    )
    .flxPad(.top, 36).flxPadH(20).flxPad(.bottom, 10)
    .flxFillBg(p.stage)

    var subErrorBanners: [AnyView] = []
    if activeTab == .subs {
        for (group, errText) in viewModel.v1State.subSyncErrorByGroup.sorted(by: { $0.key < $1.key }) {
            subErrorBanners.append(
                flxH4(8,
                    p.dot(30, 6),
                    p.t("订阅「\(group)」同步失败：\(errText)", _fs(23, 0, 30, 1)).flxFillWLead(),
                    p.b("重试", "arrow.clockwise", _bf(24, 9, 22, false, viewModel.isRefreshingSubscriptions)) {
                        flxTask { await viewModel.refreshSingleSubscription(group: group) }
                    },
                    _flxPlainBtn(p.ic("xmark", _fs(19, 1, 23)).flxFrame(width: 20, height: 20)) {
                        viewModel.v1State.subSyncErrorByGroup.removeValue(forKey: group)
                        viewModel.v1State.notifyChange()
                    }
                )
                .flxPad(12, 8)
                .craftBoxSurface(fill: p.cardSurface, border: p.cardBorder, radius: 8, lineWidth: 0.5)
                .flxPadH(20).flxPad(.bottom, 8)
            )
        }
    }

    let bodyContent: AnyView = activeTab == .subs
        ? ConnectView(
            viewModel: viewModel,
            themeController: themeController,
            localeStore: localeStore,
            middleColumnWidth: middleColumnWidth,
            isRailCollapsed: isRailCollapsed,
            initialDetailStripExpanded: initialDetailStripExpanded,
            initialInspectorPresented: initialInspectorPresented
        )
        : RulesPageView(
            viewModel: viewModel,
            themeController: themeController,
            localeStore: localeStore,
            embeddedInProxy: true
        )

    var stack: [AnyView] = [topBar, p.div()]
    stack.append(contentsOf: subErrorBanners)
    stack.append(bodyContent.flxFill())
    return flxVL(0, stack).flxFill().flxFillBg(p.stage)
}
