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

    var body: AnyView {
        FlxVStack(spacing: 0) {
            headerBar
            searchAndSortBar
            Wave31NodeGroupViews.multiSelectBar(viewModel: viewModel, palette: palette, localeStore: localeStore)
            nodeGroupsScrollView

            flxDivider(palette.hairline)

            footerStatusBar
        }
        .flxFillBg(palette.listColumn)
    }

    private var headerBar: AnyView {
        FlxHStack(spacing: 5) {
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
            Menu {
                Button(action: openAddNodeSheet) {
                    Label(localeStore.ui("add.title"), systemImage: "plus.circle")
                }
                Button {
                    viewModel.openGroupSheet(preselectedNodes: Array(viewModel.wave3031.selectedNodeIdsForPool).sorted())
                } label: {
                    Label(localeStore.ui("w31.new_group"), systemImage: "rectangle.3.group")
                }
            } label: {
                flxIcon("plus", 13.5, .medium, isAddHovered ? palette.textPrimary : palette.textSecondary)
                    .flxFrame(width: 24, height: 24)
                    .craftBg(isAddHovered ? palette.rowHoverFill : .clear, radius: 6)
            }
            .flxBorderlessMenu(hiddenIndicator: true)
            .fixedSize()
            .flxHelp(localeStore.ui("add.title"))
            .flxHover { isAddHovered = $0 }
        }
        .flxPad(.top, 16).flxPad(.horizontal, 14).flxPad(.bottom, 10)
    }

    private var searchAndSortBar: AnyView {
        FlxHStack(spacing: 6) {
            FlxHStack(spacing: 6) {
                flxIcon("magnifyingglass", 11.5, .regular, palette.textTertiary)
                TextField(localeStore.ui("nodes.search_placeholder"), text: $viewModel.nodeSearchQuery)
                    .flxPlainTextField().flxSetFont(flxFont(12)).flxFg(palette.textPrimary)
                if !viewModel.nodeSearchQuery.isEmpty {
                    FlxBtn { viewModel.nodeSearchQuery = "" } label: {
                        flxIcon("xmark.circle.fill", 11, .regular, palette.textTertiary)
                    }
                }
            }
            .flxPad(.horizontal, 9).flxFrame(height: 30)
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
                    .flxFrame(width: 28, height: 30)
                    .craftBoxSurface(
                        fill: isLatencySort
                            ? palette.accent.opacity(palette.isDark ? 0.14 : 0.09)
                            : (isSortHovered ? palette.rowHoverFill : palette.inputFill),
                        border: isLatencySort ? palette.accent.opacity(0.35) : palette.hairline,
                        radius: 8
                    )
            }
            .flxBorderlessMenu(hiddenIndicator: true)
            .fixedSize()
            .flxHelp(localeStore.ui("nodes.sort_help"))
            .flxHover { isSortHovered = $0 }
        }
        .flxPad(.horizontal, 12).flxPad(.bottom, 8)
    }

    private var shouldShowAutoSelectRow: Bool {
        guard !viewModel.routableUserNodes.isEmpty else { return false }
        let query = viewModel.nodeSearchQuery.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        if query.isEmpty { return true }
        return localeStore.ui("nodes.auto_select_title").lowercased().contains(query) || query.contains("auto")
    }

    private var nodeGroupsScrollView: AnyView {
        FlxScroll(.vertical, showsIndicators: false) {
            let groups = displayedGroups
            if groups.isEmpty && !shouldShowAutoSelectRow {
                FlxVStack(spacing: 6) {
                    flxText(localeStore.ui("nodes.empty_title"), 12.5, .medium, palette.textSecondary)
                    flxText(localeStore.ui("nodes.empty_hint"), 11, .regular, palette.textTertiary)
                        .flxTextAlign(.center)
                }
                .flxFlexFrame(maxWidth: .infinity)
                .flxPad(flxEdge(16, 36))
            } else {
                flxLazyVList(spacing: 2, buildNodeListRows(groups: groups))
                    .flxPad(.top, 2)
                    .flxPad(.horizontal, 8)
                    .flxPad(.bottom, 12)
            }
        }
        .flxClip()
    }

    private func buildNodeListRows(groups: [NodeGroupSection]) -> [AnyView] {
        var rows: [AnyView] = []
        if shouldShowAutoSelectRow {
            let fastestNode = viewModel.autoSelectFastestNode
            rows.append(AnyView(AutoSelectNodeRow(
                isSelected: viewModel.isAutoSelectOutbound,
                isActiveConnected: viewModel.isProtectedActive && viewModel.isAutoSelectOutbound,
                subtitle: viewModel.autoSelectRowSubtitle(),
                latencyDisplay: fastestNode.map { viewModel.latencyDisplay(for: $0) } ?? .untested,
                palette: palette,
                localeStore: localeStore,
                onSelect: { Task { _ = await viewModel.selectAutoFastest() } },
                onSpeedTest: { Task { await viewModel.testLatency() } }
            )))
            if !groups.isEmpty {
                rows.append(flxDivider(palette.hairline).flxPad(flxEdge(8, 6)))
            }
        }
        rows.append(contentsOf: Wave31NodeGroupViews.customGroupsRows(viewModel: viewModel, palette: palette, localeStore: localeStore))
        let activeNodeName = viewModel.effectiveDefaultExitNode?.name ?? viewModel.status?.selectedOutbound
        for (index, section) in groups.enumerated() {
            if index > 0 {
                rows.append(flxDivider(palette.hairline).flxPad(.horizontal, 8).flxPad(.top, 9).flxPad(.bottom, 5))
            }
            let isCollapsed = collapsedGroups.contains(section.id)
            let containsActive = activeNodeName.map { activeName in section.nodes.contains { $0.name == activeName } } ?? false
            let routableNames = section.nodes.map(\.name)
            let refreshAction: (() -> Void)? = section.isRealSubscription
                ? { Task { await viewModel.refreshSingleSubscription(group: section.rawGroup) } }
                : nil
            let infoSubtitle = PlaceholderNodeDetector.formatInfoBannerSummary(from: section.infoNodes, locale: localeStore.activeLocale)
            rows.append(AnyView(SubscriptionGroupHeader(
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
            }))
            if !isCollapsed {
                for node in section.nodes {
                    let nodePolicy = viewModel.overridePolicy(for: node.name)
                    let isDefaultExit = !viewModel.isAutoSelectOutbound && viewModel.status?.selectedOutbound == node.name
                    rows.append(AnyView(MasterNodeRow(
                        node: node,
                        isSelected: isDefaultExit || viewModel.inspectedNodeName == node.name,
                        isMultiSelected: viewModel.wave3031.selectedNodeIdsForPool.contains(node.name),
                        isDefaultExit: isDefaultExit,
                        isActiveConnected: viewModel.isProtectedActive && (activeNodeName == node.name),
                        overridePolicy: nodePolicy,
                        exclusiveRuleCount: viewModel.nodePolicy(for: node.name)?.customConditionCount ?? 0,
                        latencyDisplay: viewModel.latencyDisplay(for: node),
                        customGroups: viewModel.wave3031.outboundGroups,
                        palette: palette,
                        localeStore: localeStore,
                        onSelect: {
                            viewModel.inspectedNodeName = node.name
                            onOpenInspectorForNode?()
                            Task { await viewModel.selectNode(node.name) }
                        },
                        onToggleMultiSelect: {
                            viewModel.toggleNodeMultiSelection(node.name)
                        },
                        onAddToGroup: { grp in
                            Task { await viewModel.addNode(node.name, toGroup: grp) }
                        },
                        onCreateGroupWithNode: {
                            var pool = viewModel.wave3031.selectedNodeIdsForPool
                            pool.insert(node.name)
                            viewModel.openGroupSheet(preselectedNodes: Array(pool).sorted())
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
                    )))
                }
            }
        }
        return rows
    }

    private var footerStatusBar: AnyView {
        FlxHStack(spacing: 6) {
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
            .flxSetFont(flxFont(11.5))
            .flxFg(palette.textSecondary)

            Spacer()

            flxText(localeStore.ui("mode.\((viewModel.status?.mode ?? .rule).rawValue)"), 11.5, .regular, palette.textTertiary)
        }
        .flxPad(.horizontal, 14)
        .flxFrame(height: 36)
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
        FlxBtn(action: action) {
            flxIcon(symbol, symbolSize, .medium, isHovered.wrappedValue ? palette.textPrimary : palette.textSecondary)
                .flxFrame(width: 24, height: 24)
                .craftBg(isHovered.wrappedValue ? palette.rowHoverFill : .clear, radius: 6)
        }
        .flxDisabled(disabled)
        .flxHelp(help)
        .flxHover { isHovered.wrappedValue = $0 }
    }

    private func sortRank(_ node: OutboundNode) -> UInt64 {
        switch viewModel.latencyDisplay(for: node) {
        case .measured(let ms): return ms
        case .untested: return UInt64.max - 2
        case .timeout: return UInt64.max - 1
        }
    }
}
