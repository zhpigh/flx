// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Page 1 (`Nodes`): 3-column master-detail workbench modeled after mgo + Magpie + emo:
/// - Resizable middle `220...340 pt` node list column (`NodeListSectionView`) dynamically clamped
///   via `ConnectLayoutMetrics` so narrow windows (`780 pt`) and open right inspector drawers never overflow
/// - Right stage: Top control card (responsive 1-row / 2-row action bar) + `ConnectStatusCards` + `ConnectInspectorTabsView`
struct ConnectView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore
    @Binding var middleColumnWidth: CGFloat
    @Binding var isRailCollapsed: Bool

    @State private var isDetailStripExpanded: Bool
    @State private var isInspectorPresented: Bool = false
    @State private var didAutoCollapseRail: Bool = false
    @State private var isInspectorBtnHovered: Bool = false
    @State private var modeFeedbackText: String?

    init(
        viewModel: AppViewModel,
        themeController: ThemeController,
        localeStore: GlobalLocaleStore,
        middleColumnWidth: Binding<CGFloat>,
        isRailCollapsed: Binding<Bool> = .constant(false),
        initialDetailStripExpanded: Bool = false
    ) {
        self.viewModel = viewModel
        self.themeController = themeController
        self.localeStore = localeStore
        self._middleColumnWidth = middleColumnWidth
        self._isRailCollapsed = isRailCollapsed
        self._isDetailStripExpanded = State(initialValue: initialDetailStripExpanded)
    }

    private var palette: FlxCraftPalette {
        FlxCraftPalette.resolve(themeController.resolvedTheme)
    }

    private var currentMode: RoutingMode {
        viewModel.status?.mode ?? .rule
    }

    var body: some View {
        GeometryReader { geo in
            let metrics = ConnectLayoutMetrics.solve(
                detailWidth: Double(geo.size.width),
                requestedMiddleWidth: Double(middleColumnWidth),
                inspectorRequested: isInspectorPresented && !viewModel.userNodes.isEmpty
            )

            ZStack(alignment: .trailing) {
                HStack(spacing: 0) {
                    NodeListSectionView(
                        viewModel: viewModel,
                        themeController: themeController,
                        localeStore: localeStore
                    )
                    .frame(width: CGFloat(metrics.effectiveMiddleWidth))
                    .frame(maxHeight: .infinity)
                    .clipped()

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
                            availableDetailWidth: geo.size.width
                        )

                        if metrics.inspectorPlacement == .inline {
                            Rectangle()
                                .fill(palette.hairline)
                                .frame(width: 0.5)
                                .frame(maxHeight: .infinity)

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

                    HStack(spacing: 0) {
                        Rectangle()
                            .fill(palette.hairline)
                            .frame(width: 0.5)
                            .frame(maxHeight: .infinity)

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

    private func centerStageView(
        useCompactTwoRowActions: Bool,
        availableDetailWidth: CGFloat
    ) -> some View {
        ZStack(alignment: .topTrailing) {
            ScrollView(.vertical, showsIndicators: false) {
                VStack(alignment: .leading, spacing: 12) {
                    topNodeControlCard(useCompactTwoRowActions: useCompactTwoRowActions)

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
                        localeStore: localeStore
                    )
                }
                .padding(.top, 38)
                .padding(.horizontal, 20)
                .padding(.bottom, 20)
            }
            .clipped()
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(palette.stage)

            if !isInspectorPresented {
                Button {
                    openInspector(availableDetailWidth: availableDetailWidth)
                } label: {
                    Image(systemName: "sidebar.right")
                        .font(.system(size: 13, weight: .regular))
                        .foregroundStyle(isInspectorBtnHovered ? palette.textPrimary : palette.textSecondary)
                        .frame(width: 26, height: 26)
                        .background(
                            isInspectorBtnHovered ? palette.rowHoverFill : .clear,
                            in: RoundedRectangle(cornerRadius: 6, style: .continuous)
                        )
                }
                .buttonStyle(.plain)
                .help(localeStore.ui("inspector.toggle_help"))
                .onHover { isInspectorBtnHovered = $0 }
                .padding(.top, 10)
                .padding(.trailing, 14)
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

    private func topNodeControlCard(useCompactTwoRowActions: Bool) -> some View {
        let isConnected = viewModel.isProtectedActive
        let activeNode = viewModel.activeOutboundNode
        let dotColor = craftConnectionDotColor(
            phase: viewModel.connectionPhase,
            isSysProxyEnabled: viewModel.isSysProxyEnabled,
            palette: palette
        )

        return VStack(alignment: .leading, spacing: 12) {
            HStack(alignment: .center, spacing: 8) {
                Text(currentNodeHeadline)
                    .font(.system(size: 20, weight: .semibold))
                    .tracking(-0.35)
                    .foregroundStyle(palette.textPrimary)
                    .lineLimit(1)

                CraftStatusDot(color: dotColor, size: 6)

                if let activeNode, !activeNode.isBuiltin {
                    CraftProtocolBadge(label: activeNode.protocolShortBadge, palette: palette)
                }

                Spacer(minLength: 8)

                CraftToggleSwitch(
                    isOn: viewModel.isSysProxyEnabled,
                    activeColor: palette.accent,
                    palette: palette,
                    disabled: viewModel.isTogglingSysProxy || viewModel.connectionPhase == .offline
                ) { next in
                    Task { await viewModel.setMasterSwitch(next) }
                }
                .help(localeStore.ui("help.master_switch"))
            }

            HStack(spacing: 8) {
                if let group = activeNode?.group, !group.isEmpty {
                    Text(group)
                    Text("·").foregroundStyle(palette.textTertiary)
                }

                if let activeNode {
                    let lat = viewModel.latencyDisplay(for: activeNode)
                    Text(latencyText(for: lat, localeStore: localeStore))
                        .font(.system(size: 12, design: .monospaced))
                        .foregroundStyle(craftLatencyColor(for: lat, palette: palette))
                        .ltrTechnicalField()
                    Text("·").foregroundStyle(palette.textTertiary)
                }

                Text(localeStore.ui("mode.summary.\(currentMode.rawValue)"))
                    .foregroundStyle(palette.textSecondary)

                Spacer(minLength: 4)

                Text(
                    "↑ \(TrafficFormatter.formatSpeed(viewModel.trafficStats.upBps))  ↓ \(TrafficFormatter.formatSpeed(viewModel.trafficStats.downBps))"
                )
                .font(.system(size: 11.5, design: .monospaced))
                .foregroundStyle(isConnected ? palette.textSecondary : palette.textTertiary)
                .ltrTechnicalField()
                .layoutPriority(1)
            }
            .font(.system(size: 12))
            .foregroundStyle(palette.textSecondary)
            .lineLimit(1)

            Rectangle()
                .fill(palette.hairline)
                .frame(height: 0.5)

            if useCompactTwoRowActions {
                VStack(alignment: .leading, spacing: 8) {
                    HStack(spacing: 8) {
                        actionButtons(activeNode: activeNode)
                        Spacer(minLength: 0)
                    }
                    modeSegmentedControl
                }
            } else {
                HStack(spacing: 8) {
                    actionButtons(activeNode: activeNode)
                    Spacer(minLength: 8)
                    modeSegmentedControl
                }
            }
        }
        .padding(16)
        .clipped()
        .craftElevatedCard(palette: palette, cornerRadius: 12)
    }

    @ViewBuilder
    private func actionButtons(activeNode: OutboundNode?) -> some View {
        CraftBorderedButton(
            title: localeStore.ui(viewModel.isTestingLatency ? "action.testing" : "action.speed_test"),
            systemImage: viewModel.isTestingLatency ? "hourglass" : "speedometer",
            palette: palette,
            disabled: viewModel.userNodes.isEmpty || viewModel.isTestingLatency
        ) {
            Task { await viewModel.testLatency() }
        }
        .help(localeStore.ui("help.speed_test"))

        if let activeNode, !activeNode.isBuiltin {
            CraftBorderedButton(
                title: localeStore.ui("nodes.ctx_delete"),
                systemImage: "trash",
                destructive: true,
                palette: palette
            ) {
                Task { await viewModel.removeNode(name: activeNode.name) }
            }
        }
    }

    private var modeSegmentedControl: some View {
        CraftSegmentedControl(
            options: RoutingMode.allCases,
            selection: currentMode,
            label: { localeStore.ui("mode.\($0.rawValue)") },
            helpText: { localeStore.ui("help.mode.\($0.rawValue)") },
            palette: palette
        ) { mode in
            flashModeFeedback(mode)
            Task { await viewModel.setMode(mode) }
        }
    }

    private var emptyStageView: some View {
        VStack(spacing: 14) {
            ZStack {
                RoundedRectangle(cornerRadius: 12, style: .continuous)
                    .fill(palette.cardSurface)
                    .frame(width: 48, height: 48)
                    .overlay {
                        RoundedRectangle(cornerRadius: 12, style: .continuous)
                            .strokeBorder(palette.cardBorder, lineWidth: 0.5)
                    }
                Image(systemName: "globe")
                    .font(.system(size: 20, weight: .light))
                    .foregroundStyle(palette.textSecondary)
            }

            VStack(spacing: 4) {
                Text(localeStore.ui("nodes.empty_title"))
                    .font(.system(size: 16, weight: .semibold))
                    .foregroundStyle(palette.textPrimary)
                Text(localeStore.ui("nodes.empty_hint"))
                    .font(.system(size: 12.5))
                    .foregroundStyle(palette.textSecondary)
                    .multilineTextAlignment(.center)
                    .frame(maxWidth: 320)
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
            .padding(.top, 2)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(palette.stage)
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

    private var currentNodeHeadline: String {
        if let selected = viewModel.status?.selectedOutbound, !selected.isEmpty {
            if selected.lowercased() == "direct" {
                return localeStore.ui("mode.direct")
            }
            return selected
        }
        return localeStore.ui("status.disconnected")
    }
}
