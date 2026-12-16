// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

enum NodeListSortMode: String, CaseIterable, Identifiable {
    case defaultOrder
    case fastestFirst

    var id: String { rawValue }
}

/// Middle master node list column (`220...340 pt`):
/// - Top header: `Nodes · N` + speed-test, subscriptions/cleanup manager, and `+` add buttons
/// - Compact search bar with inline single-dimension sort menu (`Default Order` / `Fastest First`)
/// - Pinned top "Auto Select (Fastest)" row + collapsible subscription group headers
struct NodeListSectionView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore
    var onOpenInspectorForNode: (() -> Void)? = nil

    @State private var sortMode: NodeListSortMode = .defaultOrder
    @State private var collapsedGroups: Set<String> = []
    @State private var draggingSubscriptionGroup: String?
    @State private var dropTargetGroup: String?
    @State private var isRefreshHovered: Bool = false
    @State private var isSubsHovered: Bool = false
    @State private var isAddHovered: Bool = false
    @State private var isSortHovered: Bool = false

    private var palette: FlxCraftPalette {
        FlxCraftPalette.resolve(themeController.resolvedTheme)
    }

    var body: some View {
        VStack(spacing: 0) {
            headerBar
            searchAndSortBar
            nodeGroupsScrollView

            flxDivider(palette.hairline)

            footerStatusBar
        }
        .background(palette.listColumn)
    }

    private var headerBar: AnyView {
        AnyView(HStack(spacing: 5) {
            flxText(localeStore.ui("nav.nodes"), 12.5, .medium, palette.textSecondary)
            flxText("·", 12.5, .medium, palette.textTertiary)
            flxText("\(viewModel.routableUserNodes.count)", 12.5, .semibold, viewModel.routableUserNodes.isEmpty ? palette.textTertiary : palette.statusGreen, .monospaced)
            Spacer()
            headerIconButton(symbol: "arrow.clockwise", help: localeStore.ui("help.speed_test"), disabled: viewModel.routableUserNodes.isEmpty || viewModel.isTestingLatency, isHovered: $isRefreshHovered) {
                Task { await viewModel.testLatency() }
            }
            headerIconButton(symbol: "rectangle.stack", help: localeStore.ui("subs.manage"), isHovered: $isSubsHovered) {
                viewModel.isSubManagerSheetPresented = true
            }
            headerIconButton(symbol: "plus", symbolSize: 13.5, help: localeStore.ui("add.title"), isHovered: $isAddHovered, action: openAddNodeSheet)
        }
        .padding(.top, 16).padding(.horizontal, 14).padding(.bottom, 10))
    }

    private var searchAndSortBar: AnyView {
        AnyView(HStack(spacing: 6) {
            HStack(spacing: 6) {
                Image(systemName: "magnifyingglass").font(flxFont(11.5)).foregroundColor(palette.textTertiary)
                TextField(localeStore.ui("nodes.search_placeholder"), text: $viewModel.nodeSearchQuery)
                    .textFieldStyle(.plain).font(flxFont(12)).foregroundColor(palette.textPrimary)
                if !viewModel.nodeSearchQuery.isEmpty {
                    Button { viewModel.nodeSearchQuery = "" } label: {
                        Image(systemName: "xmark.circle.fill").font(flxFont(11)).foregroundColor(palette.textTertiary)
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(.horizontal, 9).frame(height: 30)
            .craftBoxSurface(fill: palette.inputFill, border: palette.hairline, radius: 8)

            Menu {
                ForEach(NodeListSortMode.allCases) { mode in
                    Button {
                        sortMode = mode
                    } label: {
                        let title = localeStore.ui(mode == .defaultOrder ? "nodes.sort_default" : "nodes.sort_latency")
                        if sortMode == mode {
                            Label(title, systemImage: "checkmark")
                        } else {
                            Text(title)
                        }
                    }
                }
            } label: {
                let isLatencySort = sortMode == .fastestFirst
                flxIcon("arrow.up.arrow.down", 11, .medium, isLatencySort ? palette.accent : (isSortHovered ? palette.textPrimary : palette.textSecondary))
                    .frame(width: 28, height: 30)
                    .craftBoxSurface(
                        fill: isLatencySort
                            ? palette.accent.opacity(palette.isDark ? 0.14 : 0.09)
                            : (isSortHovered ? palette.rowHoverFill : palette.inputFill),
                        border: isLatencySort ? palette.accent.opacity(0.35) : palette.hairline,
                        radius: 8
                    )
            }
            .menuStyle(.borderlessButton)
            .menuIndicator(.hidden)
            .fixedSize()
            .help(localeStore.ui("nodes.sort_help"))
            .onHover { isSortHovered = $0 }
        }
        .padding(.horizontal, 12).padding(.bottom, 8))
    }

    private var shouldShowAutoSelectRow: Bool {
        guard !viewModel.routableUserNodes.isEmpty else { return false }
        let query = viewModel.nodeSearchQuery.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        if query.isEmpty { return true }
        return localeStore.ui("nodes.auto_select_title").lowercased().contains(query) || query.contains("auto")
    }

    private var nodeGroupsScrollView: AnyView {
        AnyView(ScrollView(.vertical, showsIndicators: false) {
            let groups = displayedGroups
            if groups.isEmpty && !shouldShowAutoSelectRow {
                VStack(spacing: 6) {
                    flxText(localeStore.ui("nodes.empty_title"), 12.5, .medium, palette.textSecondary)
                    flxText(localeStore.ui("nodes.empty_hint"), 11, .regular, palette.textTertiary)
                        .multilineTextAlignment(.center)
                }
                .frame(maxWidth: .infinity)
                .padding(flxEdge(16, 36))
            } else {
                LazyVStack(spacing: 2) {
                    if shouldShowAutoSelectRow {
                        let fastestNode = viewModel.autoSelectFastestNode
                        AutoSelectNodeRow(
                            isSelected: viewModel.isAutoSelectOutbound,
                            isActiveConnected: viewModel.isProtectedActive && viewModel.isAutoSelectOutbound,
                            subtitle: viewModel.autoSelectRowSubtitle(),
                            latencyDisplay: fastestNode.map { viewModel.latencyDisplay(for: $0) } ?? .untested,
                            palette: palette,
                            localeStore: localeStore,
                            onSelect: { Task { _ = await viewModel.selectAutoFastest() } },
                            onSpeedTest: { Task { await viewModel.testLatency() } }
                        )
                        if !groups.isEmpty {
                            flxDivider(palette.hairline)
                                .padding(flxEdge(8, 6))
                        }
                    }

                    ForEach(Array(groups.enumerated()), id: \.element.id) { index, section in
                        if index > 0 {
                            flxDivider(palette.hairline)
                                .padding(.horizontal, 8)
                                .padding(.top, 9)
                                .padding(.bottom, 5)
                        }

                        let isCollapsed = collapsedGroups.contains(section.id)
                        let activeNodeName = viewModel.effectiveDefaultExitNode?.name ?? viewModel.status?.selectedOutbound
                        let containsActive = activeNodeName.map { activeName in
                            section.nodes.contains { $0.name == activeName }
                        } ?? false
                        let routableNames = section.nodes.map(\.name)
                        let refreshAction: (() -> Void)? = section.isRealSubscription
                            ? { Task { await viewModel.refreshSingleSubscription(group: section.rawGroup) } }
                            : nil

                        let infoSubtitle = PlaceholderNodeDetector.formatInfoBannerSummary(
                            from: section.infoNodes,
                            locale: localeStore.activeLocale
                        )

                        SubscriptionGroupHeader(
                            title: section.title,
                            count: section.nodes.count,
                            subscription: section.subscription,
                            infoBannerSubtitle: infoSubtitle,
                            isManualGroup: section.isManualGroup,
                            isRealSubscription: section.isRealSubscription,
                            isCollapsed: isCollapsed,
                            containsActiveOutbound: containsActive,
                            isDropTargeted: dropTargetGroup == section.rawGroup && section.isRealSubscription,
                            isBusy: viewModel.isTestingLatency || viewModel.isRefreshingSubscriptions || viewModel.isMutatingSubscription,
                            hasRoutableNodes: !routableNames.isEmpty,
                            hasTimedOutNodes: !viewModel.timedOutUserNodes.isEmpty,
                            palette: palette,
                            localeStore: localeStore,
                            onToggle: {
                                withAnimation(.easeInOut(duration: 0.14)) {
                                    if isCollapsed { collapsedGroups.remove(section.id) } else { collapsedGroups.insert(section.id) }
                                }
                            },
                            onRefreshSubscription: refreshAction,
                            onTestGroup: {
                                guard !routableNames.isEmpty else { return }
                                Task { await viewModel.testLatency(names: routableNames) }
                            },
                            onManageSubscriptions: { viewModel.isSubManagerSheetPresented = true },
                            onAddNode: openAddNodeSheet,
                            onCleanTimedOut: { Task { _ = await viewModel.cleanTimedOutNodes() } },
                            onDeleteGroup: { confirmAndDeleteSection(section) }
                        )
                        .subscriptionGroupReorderable(
                            enabled: section.isRealSubscription,
                            group: section.rawGroup,
                            draggingGroup: $draggingSubscriptionGroup,
                            dropTargetGroup: $dropTargetGroup
                        ) { source, target in
                            withAnimation(.easeInOut(duration: 0.16)) {
                                _ = viewModel.moveSubscriptionGroup(source, to: target)
                            }
                        }

                        if !isCollapsed {
                            ForEach(section.nodes) { node in
                                let nodePolicy = viewModel.overridePolicy(for: node.name)
                                let isDefaultExit = !viewModel.isAutoSelectOutbound && viewModel.status?.selectedOutbound == node.name
                                MasterNodeRow(
                                    node: node,
                                    isSelected: isDefaultExit || viewModel.inspectedNodeName == node.name,
                                    isDefaultExit: isDefaultExit,
                                    isActiveConnected: viewModel.isProtectedActive && (activeNodeName == node.name),
                                    overridePolicy: nodePolicy,
                                    exclusiveRuleCount: viewModel.nodePolicy(for: node.name)?.customConditionCount ?? 0,
                                    latencyDisplay: viewModel.latencyDisplay(for: node),
                                    palette: palette,
                                    localeStore: localeStore,
                                    onSelect: {
                                        viewModel.inspectedNodeName = node.name
                                        onOpenInspectorForNode?()
                                        Task { await viewModel.selectNode(node.name) }
                                    },
                                    onSetDefault: {
                                        if nodePolicy == .ruleOnly { onOpenInspectorForNode?() }
                                        Task { await viewModel.selectNode(node.name) }
                                    },
                                    onTestLatency: { Task { await viewModel.testLatency(names: [node.name]) } },
                                    onInspect: {
                                        viewModel.inspectedNodeName = node.name
                                        onOpenInspectorForNode?()
                                    },
                                    onDelete: { Task { await viewModel.removeNode(name: node.name) } }
                                )
                            }
                        }
                    }
                }
                .padding(.top, 2)
                .padding(.horizontal, 8)
                .padding(.bottom, 12)
            }
        }
        .clipped())
    }

    private var footerStatusBar: AnyView {
        AnyView(HStack(spacing: 6) {
            CraftStatusDot(
                color: craftConnectionDotColor(
                    phase: viewModel.connectionPhase,
                    isSysProxyEnabled: viewModel.isSysProxyEnabled,
                    palette: palette
                ),
                size: 6
            )
            Text(
                localeStore.ui(
                    viewModel.isProtectedActive ? "status.connected" : "status.disconnected"
                )
            )
            .font(flxFont(11.5))
            .foregroundColor(palette.textSecondary)

            Spacer()

            flxText(localeStore.ui("mode.\((viewModel.status?.mode ?? .rule).rawValue)"), 11.5, .regular, palette.textTertiary)
        }
        .padding(.horizontal, 14)
        .frame(height: 36))
    }

    private var displayedGroups: [NodeGroupSection] {
        let sections = viewModel.groupedUserNodes(
            defaultGroupTitle: localeStore.ui("nodes.default_group")
        )
        guard sortMode == .fastestFirst else { return sections }
        return sections.map { section in
            let sorted = section.nodes.sorted { lhs, rhs in
                sortRank(lhs) < sortRank(rhs)
            }
            return NodeGroupSection(
                title: section.title,
                rawGroup: section.rawGroup,
                nodes: sorted,
                infoNodes: section.infoNodes,
                subscription: section.subscription
            )
        }
    }

    private func confirmAndDeleteSection(_ section: NodeGroupSection) {
        let title = localeStore.ui(
            section.isManualGroup ? "subs.clear_manual_confirm_title" : "subs.delete_confirm_title"
        )
        let message = section.isManualGroup
            ? localeStore.ui("subs.clear_manual_confirm_body", params: ["count": "\(section.nodes.count)"])
            : localeStore.ui("subs.delete_confirm_body", params: ["group": section.title, "count": "\(section.nodes.count)"])
        let confirmTitle = localeStore.ui(section.isManualGroup ? "subs.clear_manual" : "subs.delete")
        if CraftConfirmDialog.confirmDestructive(
            title: title,
            message: message,
            confirmTitle: confirmTitle,
            cancelTitle: localeStore.ui("add.cancel")
        ) {
            let rawGroup = section.rawGroup
            Task { _ = await viewModel.removeSubscription(group: rawGroup, removeNodes: true) }
        }
    }

    private func openAddNodeSheet() {
        viewModel.lastAddError = nil
        viewModel.lastSubFetchResult = nil
        viewModel.lastImportResult = nil
        viewModel.isAddSheetPresented = true
    }

    private func headerIconButton(
        symbol: String,
        symbolSize: CGFloat = 12,
        help: String,
        disabled: Bool = false,
        isHovered: Binding<Bool>,
        action: @escaping () -> Void
    ) -> some View {
        Button(action: action) {
            flxIcon(symbol, symbolSize, .medium, isHovered.wrappedValue ? palette.textPrimary : palette.textSecondary)
                .frame(width: 24, height: 24)
                .craftBg(isHovered.wrappedValue ? palette.rowHoverFill : .clear, radius: 6)
        }
        .buttonStyle(.plain)
        .disabled(disabled)
        .help(help)
        .onHover { isHovered.wrappedValue = $0 }
    }

    private func sortRank(_ node: OutboundNode) -> UInt64 {
        switch viewModel.latencyDisplay(for: node) {
        case .measured(let ms): return ms
        case .untested: return UInt64.max - 2
        case .timeout: return UInt64.max - 1
        }
    }
}
