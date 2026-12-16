// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Page 1 (`Nodes`): 3-column master-detail workbench with clear Global vs Per-Node separation:
/// - Resizable middle `220...340 pt` node list column (`NodeListSectionView`)
/// - Right stage: Global Control Card (global connection status, default exit subtitle, Test All / Refresh Subs,
///   global Rule|Global|Direct switch) + `ConnectStatusCards` + 2-tab `ConnectInspectorTabsView` (Connections | Repair)
/// - Right Node Details drawer (`ConnectNodeInspectorDrawer`): per-node telemetry, Test Node / Delete Node,
///   and persisted Node Override policy (`Follow Global` / `Force Global` / `Rules Exit Only`).
struct ConnectView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore
    @Binding var middleColumnWidth: CGFloat
    @Binding var isRailCollapsed: Bool

    @State private var isDetailStripExpanded: Bool
    @State private var isInspectorPresented: Bool
    @State private var didAutoCollapseRail: Bool = false
    @State private var isInspectorBtnHovered: Bool = false
    @State private var modeFeedbackText: String?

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
        self._isDetailStripExpanded = State(initialValue: initialDetailStripExpanded)
        self._isInspectorPresented = State(initialValue: initialInspectorPresented)
    }

    private var palette: FlxCraftPalette {
        FlxCraftPalette.resolve(themeController.resolvedTheme)
    }

    private var currentMode: RoutingMode {
        viewModel.status?.mode ?? .rule
    }

    var body: AnyView {
        flxErase {
        GeometryReader { geo in
            let metrics = ConnectLayoutMetrics.solve(
                detailWidth: Double(geo.size.width),
                requestedMiddleWidth: Double(middleColumnWidth),
                inspectorRequested: isInspectorPresented && !viewModel.userNodes.isEmpty
            )

            FlxZStack(alignment: .trailing) {
                FlxHStack(spacing: 0) {
                    NodeListSectionView(
                        viewModel: viewModel,
                        themeController: themeController,
                        localeStore: localeStore,
                        onOpenInspectorForNode: {
                            openInspector(availableDetailWidth: geo.size.width)
                        }
                    )
                    .flxFrame(width: CGFloat(metrics.effectiveMiddleWidth))
                    .flxFlexFrame(maxHeight: .infinity)
                    .flxClip()

                    CraftResizableSplitDivider(
                        width: $middleColumnWidth,
                        minWidth: 220,
                        maxWidth: CGFloat(metrics.maxMiddleWidth),
                        palette: palette
                    )

                    if viewModel.userNodes.isEmpty {
                        emptyStageView
                    } else {
                        centerStageView(
                            useCompactTwoRowActions: metrics.useCompactTwoRowActions,
                            isCompactConnections: metrics.inspectorPlacement == .inline,
                            availableDetailWidth: geo.size.width
                        )

                        if metrics.inspectorPlacement == .inline {
                            Rectangle()
                                .fill(palette.hairline)
                                .flxFrame(width: 0.5)
                                .flxFlexFrame(maxHeight: .infinity)

                            ConnectNodeInspectorDrawer(
                                viewModel: viewModel,
                                palette: palette,
                                localeStore: localeStore,
                                drawerWidth: CGFloat(metrics.inspectorWidth),
                                onClose: closeInspector
                            )
                        }
                    }
                }

                if metrics.inspectorPlacement == .overlay {
                    Color.black.opacity(palette.isDark ? 0.28 : 0.10)
                        .ignoresSafeArea()
                        .onTapGesture(perform: closeInspector)

                    FlxHStack(spacing: 0) {
                        Rectangle()
                            .fill(palette.hairline)
                            .flxFrame(width: 0.5)
                            .flxFlexFrame(maxHeight: .infinity)

                        ConnectNodeInspectorDrawer(
                            viewModel: viewModel,
                            palette: palette,
                            localeStore: localeStore,
                            drawerWidth: CGFloat(metrics.inspectorWidth),
                            onClose: closeInspector
                        )
                    }
                    .shadow(
                        color: Color.black.opacity(palette.isDark ? 0.42 : 0.12),
                        radius: 14,
                        x: -4,
                        y: 0
                    )
                }
            }
        }
    }
    }

    private func centerStageView(
        useCompactTwoRowActions: Bool,
        isCompactConnections: Bool,
        availableDetailWidth: CGFloat
    ) -> some View {
        FlxZStack(alignment: .topTrailing) {
            FlxScroll(.vertical, showsIndicators: false) {
                FlxVStack(alignment: .leading, spacing: 12) {
                    ConnectGlobalControlCard(
                        viewModel: viewModel,
                        palette: palette,
                        localeStore: localeStore,
                        useCompactTwoRowActions: useCompactTwoRowActions
                    ) { mode in
                        flashModeFeedback(mode)
                        Task { await viewModel.setMode(mode) }
                    }

                    ConnectStatusCards(
                        viewModel: viewModel,
                        themeController: themeController,
                        localeStore: localeStore,
                        isDetailStripExpanded: $isDetailStripExpanded,
                        modeFeedbackText: modeFeedbackText
                    )

                    ConnectInspectorTabsView(
                        viewModel: viewModel,
                        themeController: themeController,
                        localeStore: localeStore,
                        isCompactConnections: isCompactConnections
                    )
                }
                .flxPad(.top, 38)
                .flxPad(.horizontal, 20)
                .flxPad(.bottom, 20)
            }
            .flxClip()
            .flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity)
            .flxFillBg(palette.stage)

            if !isInspectorPresented {
                let inspectedCount = viewModel.inspectedOutboundNode
                    .flatMap { viewModel.nodePolicy(for: $0.name)?.customConditionCount } ?? 0
                let inspectorFg = isInspectorBtnHovered ? palette.textPrimary : palette.textSecondary
                FlxBtn {
                    openInspector(availableDetailWidth: availableDetailWidth)
                } label: {
                    FlxHStack(spacing: 5) {
                        flxIcon("slider.horizontal.3", 11, .medium, inspectorFg)
                        flxText(localeStore.ui("inspector.node_rules_entry"), 11.5, .medium, inspectorFg)
                            .flxLineLimit(1)
                        if inspectedCount > 0 {
                            flxText("\(inspectedCount)", 10, .semibold, palette.accent, .monospaced)
                                .ltrTechnicalField()
                        }
                    }
                    .flxPad(.horizontal, 9)
                    .flxFrame(height: 24)
                    .craftBoxSurface(
                        fill: isInspectorBtnHovered ? palette.rowHoverFill : palette.cardSurface,
                        border: palette.cardBorder,
                        radius: 12
                    )
                }
                .flxHelp(localeStore.ui("inspector.toggle_help"))
                .flxHover { isInspectorBtnHovered = $0 }
                .flxPad(.top, 10)
                .flxPad(.trailing, 14)
            }
        }
    }

    private func openInspector(availableDetailWidth: CGFloat) {
        withAnimation(.easeInOut(duration: 0.16)) {
            if !isRailCollapsed && availableDetailWidth < 940 {
                isRailCollapsed = true
                didAutoCollapseRail = true
            }
            isInspectorPresented = true
        }
    }

    private func closeInspector() {
        withAnimation(.easeInOut(duration: 0.16)) {
            isInspectorPresented = false
            if didAutoCollapseRail {
                isRailCollapsed = false
                didAutoCollapseRail = false
            }
        }
    }

    private var emptyStageView: AnyView {
        AnyView(FlxVStack(spacing: 14) {
            flxIcon("globe", 20, .light, palette.textSecondary)
                .flxFrame(width: 48, height: 48)
                .craftBoxSurface(fill: palette.cardSurface, border: palette.cardBorder, radius: 12)

            FlxVStack(spacing: 4) {
                flxText(localeStore.ui("nodes.empty_title"), 16, .semibold, palette.textPrimary)
                flxText(localeStore.ui("nodes.empty_hint"), 12.5, .regular, palette.textSecondary)
                    .flxTextAlign(.center)
                    .flxFlexFrame(maxWidth: 320)
            }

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
            }
            .flxPad(.top, 2)
        }
        .flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity)
        .background(palette.stage))
    }

    private func flashModeFeedback(_ mode: RoutingMode) {
        modeFeedbackText = localeStore.ui("mode.summary.\(mode.rawValue)")
        Task {
            try? await Task.sleep(nanoseconds: 1_800_000_000)
            await MainActor.run {
                modeFeedbackText = nil
            }
        }
    }
}
