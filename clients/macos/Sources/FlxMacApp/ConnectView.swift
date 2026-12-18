// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Page 1 (`Nodes`): Focused 2-column master-detail workbench for Node & Subscription Management:
/// - Resizable middle `220...340 pt` node list column (`NodeListSectionView`) with health-first default ordering
/// - Right stage: unified top action bar (`Test All` / `Refresh Subs` / `Import`),
///   primary node detail & integrated node-rules card (`ConnectNodeDetailCard`),
///   and concise Subscriptions + collapsible Network Check card (`ConnectSubAndDiagCard`).
struct ConnectView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore
    @Binding var middleColumnWidth: CGFloat
    @Binding var isRailCollapsed: Bool

    @State private var isRulesExpanded: Bool

    init(
        viewModel: AppViewModel,
        themeController: ThemeController,
        localeStore: GlobalLocaleStore,
        middleColumnWidth: Binding<CGFloat>,
        isRailCollapsed: Binding<Bool> = .constant(false),
        initialDetailStripExpanded: Bool = false,
        initialInspectorPresented: Bool = false
    ) {
        self.viewModel = viewModel
        self.themeController = themeController
        self.localeStore = localeStore
        self._middleColumnWidth = middleColumnWidth
        self._isRailCollapsed = isRailCollapsed
        let _ = initialDetailStripExpanded
        self._isRulesExpanded = State(initialValue: initialInspectorPresented)
    }

    private var palette: FlxCraftPalette {
        FlxCraftPalette.resolve(themeController.resolvedTheme)
    }

    var body: AnyView {
        AnyView(GeometryReader { geo in connectBody(detailWidth: geo.size.width) })
    }

    @inline(never)
    private func connectBody(detailWidth: CGFloat) -> AnyView {
        let metrics = ConnectLayoutMetrics.solve(
            detailWidth: Double(detailWidth),
            requestedMiddleWidth: Double(middleColumnWidth),
            inspectorRequested: false
        )
        var hItems: [AnyView] = [
            NodeListSectionView(viewModel: viewModel, themeController: themeController, localeStore: localeStore) {
                withAnimation(.easeInOut(duration: 0.15)) { isRulesExpanded = true }
            }
            .flxFrame(width: CGFloat(metrics.effectiveMiddleWidth))
            .flxFlexFrame(maxHeight: .infinity)
            .flxClip(),
            CraftResizableSplitDivider(
                width: $middleColumnWidth,
                minWidth: 220,
                maxWidth: CGFloat(metrics.maxMiddleWidth),
                palette: palette
            ).flxAny()
        ]
        if viewModel.userNodes.isEmpty {
            hItems.append(emptyStageView)
        } else {
            hItems.append(detailStageView)
        }
        return flxHList(spacing: 0, hItems)
    }

    @inline(never)
    private var detailStageView: AnyView {
        flxScroll(
            .vertical,
            indicators: false,
            flxVList(alignment: .leading, spacing: 14, [
                ConnectNodesActionBar(viewModel: viewModel, palette: palette, localeStore: localeStore),
                ConnectStatusCards(viewModel: viewModel, themeController: themeController, localeStore: localeStore),
                ConnectNodeDetailCard(
                    viewModel: viewModel,
                    palette: palette,
                    localeStore: localeStore,
                    isRulesExpanded: $isRulesExpanded
                ).flxAny(),
                ConnectSubAndDiagCard(
                    viewModel: viewModel,
                    themeController: themeController,
                    localeStore: localeStore
                ).flxAny()
            ]).flxPad(.top, 38).flxPad(.horizontal, 22).flxPad(.bottom, 24)
        )
        .flxClip()
        .flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity)
        .flxFillBg(palette.stage)
    }

    private var emptyStageView: AnyView {
        flxVList(spacing: 14, [
            flxIcon("globe", 20, .light, palette.textSecondary)
                .flxFrame(width: 48, height: 48)
                .craftBoxSurface(fill: palette.cardSurface, border: palette.cardBorder, radius: 12),
            flxVList(spacing: 4, [
                flxText(localeStore.ui("nodes.empty_title"), 16, .semibold, palette.textPrimary),
                flxText(localeStore.ui("nodes.empty_hint"), 12.5, .regular, palette.textSecondary)
                    .flxTextAlign(.center).flxFlexFrame(maxWidth: 320)
            ]),
            CraftPrimaryButton(
                title: localeStore.ui("nodes.empty_cta"),
                systemImage: "plus",
                height: 32,
                horizontalPadding: 16,
                fontSize: 12.5,
                palette: palette
            ) {
                viewModel.lastAddError = nil
                viewModel.lastSubFetchResult = nil
                viewModel.lastImportResult = nil
                viewModel.isAddSheetPresented = true
            }.flxPad(.top, 2)
        ]).flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity).flxFillBg(palette.stage)
    }
}
