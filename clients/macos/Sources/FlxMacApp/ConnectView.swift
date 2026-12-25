// SPDX-License-Identifier: Apache-2.0
#if !FLX_LEAN_RELEASE

import FlxClientCore
import SwiftUI

/// Page 1 (`Nodes`): Focused 2-column master-detail workbench for Node & Subscription Management:
/// - Resizable middle `220...340 pt` node list column (`NodeListSectionView`) with health-first default ordering
/// - Right stage: unified top action bar (`Test All` / `Refresh Subs` / `Import`),
///   primary node detail & integrated node-rules card (`ConnectNodeDetailCard`),
///   and concise Subscriptions + collapsible Network Check card (`ConnectSubAndDiagCard`).
@MainActor @inline(never)
func ConnectView(
    viewModel: AppViewModel,
    themeController: ThemeController,
    localeStore: GlobalLocaleStore,
    middleColumnWidth: Binding<CGFloat>,
    isRailCollapsed: Binding<Bool> = .constant(false),
    initialDetailStripExpanded: Bool = false,
    initialInspectorPresented: Bool = false
) -> AnyView {
    let _ = isRailCollapsed
    let _ = initialDetailStripExpanded
    let palette = FlxCraftPalette.resolve(themeController.resolvedTheme)
    return _flxIntState(initialInspectorPresented ? 1 : 0) { st in
        let isRulesBinding = Binding<Bool>(
            get: { st.wrappedValue != 0 },
            set: { st.wrappedValue = $0 ? 1 : 0 }
        )
        return flxGeo { size in
            let metrics = ConnectLayoutMetrics.solve(
                detailWidth: Double(size.width),
                requestedMiddleWidth: Double(middleColumnWidth.wrappedValue),
                inspectorRequested: false
            )
            let stageView: AnyView
            if viewModel.userNodes.isEmpty {
                stageView = flxVC3(14, palette.ic("globe", _fs(40, 4, 22)).flxFrame(width: 48, height: 48).flxBox(palette, 3, 5, 12), flxVC2(4, palette.u(localeStore, _Uk.nodes_empty_title, _fs(32, 2, 21)), palette.u(localeStore, _Uk.nodes_empty_hint, _fs(25, 0, 22)).flxTextAlign(.center).flxFlexFrame(maxWidth: 320)), palette.upb(localeStore, _Uk.nodes_empty_cta, "plus", _bf(32, 16, 25, false, false)) {
                    viewModel.lastAddError = nil
                    viewModel.lastSubFetchResult = nil
                    viewModel.lastImportResult = nil
                    viewModel.isAddSheetPresented = true
                }.flxPad(.top, 2)).flxFill().flxFillBg(palette.stage)
            } else {
                stageView = flxScroll(
                    .vertical,
                    indicators: false,
                    flxV4(14, ConnectNodesActionBar(viewModel: viewModel, palette: palette, localeStore: localeStore), ConnectStatusCards(viewModel: viewModel, themeController: themeController, localeStore: localeStore), ConnectNodeDetailCard(
                            viewModel: viewModel,
                            palette: palette,
                            localeStore: localeStore,
                            isRulesExpanded: isRulesBinding
                        ), ConnectSubAndDiagCard(
                            viewModel: viewModel,
                            themeController: themeController,
                            localeStore: localeStore
                        )).flxPad(.top, 38).flxPadH(22).flxPad(.bottom, 24)
                ).flxClip().flxFill().flxFillBg(palette.stage)
            }
            return flxH3(0,
                NodeListSectionView(viewModel: viewModel, themeController: themeController, localeStore: localeStore) {
                    withAnimation(.easeInOut(duration: 0.15)) { st.wrappedValue = 1 }
                }.flxFrame(width: CGFloat(metrics.effectiveMiddleWidth)).flxFlexFrame(maxHeight: .infinity).flxClip(),
                CraftResizableSplitDivider(
                    width: middleColumnWidth,
                    minWidth: 220,
                    maxWidth: CGFloat(metrics.maxMiddleWidth),
                    palette: palette
                ).flxAny(),
                stageView
            )
        }
    }
}
#endif
