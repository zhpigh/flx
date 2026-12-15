// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

enum NodeListFilterMode: String, CaseIterable, Identifiable {
    case all
    case fastest

    var id: String { rawValue }
}

/// Middle master node list column (`220...340 pt`):
/// - Top header: `Nodes · N` + speed-test, subscriptions/cleanup manager, and `+` add buttons
/// - Compact search bar + `All` / `Fastest` filter pills (info placeholder nodes always demoted)
/// - Collapsible subscription group headers with quota/expiry, per-sub refresh & delete
///   (manual/ungrouped nodes omit the refresh button and offer clear-manual instead)
struct NodeListSectionView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore
    var onOpenInspectorForNode: (() -> Void)? = nil

    @State private var filterMode: NodeListFilterMode = .all
    @State private var collapsedGroups: Set<String> = []
    @State private var isRefreshHovered: Bool = false
    @State private var isSubsHovered: Bool = false
    @State private var isAddHovered: Bool = false

    private var palette: FlxCraftPalette {
        FlxCraftPalette.resolve(themeController.resolvedTheme)
    }

    var body: some View {
        VStack(spacing: 0) {
            headerBar
            searchBar
            filterPillsBar
            nodeGroupsScrollView

            Rectangle()
                .fill(palette.hairline)
                .frame(height: 0.5)

            footerStatusBar
        }
        .background(palette.listColumn)
    }

    private var headerBar: some View {
        HStack(spacing: 5) {
            Text(localeStore.ui("nav.nodes"))
                .font(.system(size: 12.5, weight: .medium))
                .foregroundStyle(palette.textSecondary)

            Text("·")
                .font(.system(size: 12.5, weight: .medium))
                .foregroundStyle(palette.textTertiary)

            Text("\(viewModel.routableUserNodes.count)")
                .font(.system(size: 12.5, weight: .semibold, design: .monospaced))
                .foregroundStyle(
                    viewModel.routableUserNodes.isEmpty ? palette.textTertiary : palette.statusGreen
                )

            Spacer()

            Button {
                Task { await viewModel.testLatency() }
            } label: {
                Image(systemName: "arrow.clockwise")
                    .font(.system(size: 12, weight: .medium))
                    .foregroundStyle(isRefreshHovered ? palette.textPrimary : palette.textSecondary)
                    .frame(width: 24, height: 24)
                    .background(
                        isRefreshHovered ? palette.rowHoverFill : .clear,
                        in: RoundedRectangle(cornerRadius: 6, style: .continuous)
                    )
            }
            .buttonStyle(.plain)
            .disabled(viewModel.routableUserNodes.isEmpty || viewModel.isTestingLatency)
            .help(localeStore.ui("help.speed_test"))
            .onHover { isRefreshHovered = $0 }

            Button {
                viewModel.isSubManagerSheetPresented = true
            } label: {
                Image(systemName: "rectangle.stack")
                    .font(.system(size: 12, weight: .medium))
                    .foregroundStyle(isSubsHovered ? palette.textPrimary : palette.textSecondary)
                    .frame(width: 24, height: 24)
                    .background(
                        isSubsHovered ? palette.rowHoverFill : .clear,
                        in: RoundedRectangle(cornerRadius: 6, style: .continuous)
                    )
            }
            .buttonStyle(.plain)
            .help(localeStore.ui("subs.manage"))
            .onHover { isSubsHovered = $0 }

            Button {
                viewModel.lastAddError = nil
                viewModel.lastSubFetchResult = nil
                viewModel.lastImportResult = nil
                viewModel.isAddSheetPresented = true
            } label: {
                Image(systemName: "plus")
                    .font(.system(size: 13.5, weight: .medium))
                    .foregroundStyle(isAddHovered ? palette.textPrimary : palette.textSecondary)
                    .frame(width: 24, height: 24)
                    .background(
                        isAddHovered ? palette.rowHoverFill : .clear,
                        in: RoundedRectangle(cornerRadius: 6, style: .continuous)
                    )
            }
            .buttonStyle(.plain)
            .help(localeStore.ui("add.title"))
            .onHover { isAddHovered = $0 }
        }
        .padding(.top, 16)
        .padding(.horizontal, 14)
        .padding(.bottom, 10)
    }

    private var searchBar: some View {
        HStack(spacing: 6) {
            Image(systemName: "magnifyingglass")
                .font(.system(size: 11.5))
                .foregroundStyle(palette.textTertiary)

            TextField(
                localeStore.ui("nodes.search_placeholder"),
                text: $viewModel.nodeSearchQuery
            )
            .textFieldStyle(.plain)
            .font(.system(size: 12))
            .foregroundStyle(palette.textPrimary)

            if !viewModel.nodeSearchQuery.isEmpty {
                Button {
                    viewModel.nodeSearchQuery = ""
                } label: {
                    Image(systemName: "xmark.circle.fill")
                        .font(.system(size: 11))
                        .foregroundStyle(palette.textTertiary)
                }
                .buttonStyle(.plain)
            }
        }
        .padding(.horizontal, 9)
        .frame(height: 30)
        .background(palette.inputFill, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
        .overlay {
            RoundedRectangle(cornerRadius: 8, style: .continuous)
                .strokeBorder(palette.hairline, lineWidth: 0.5)
        }
        .padding(.horizontal, 12)
        .padding(.bottom, 8)
    }

    private var filterPillsBar: some View {
        HStack(spacing: 6) {
            ForEach(NodeListFilterMode.allCases) { mode in
                let active = filterMode == mode
                Button {
                    filterMode = mode
                } label: {
                    Text(localeStore.ui(mode == .all ? "connect.filter_all" : "connect.filter_fastest"))
                        .font(.system(size: 11.5, weight: active ? .medium : .regular))
                        .foregroundStyle(active ? palette.chipActiveText : palette.textSecondary)
                        .padding(.horizontal, 10)
                        .frame(height: 24)
                        .background(
                            active ? palette.chipActiveFill : palette.chipInactiveFill,
                            in: Capsule()
                        )
                }
                .buttonStyle(.plain)
            }
            Spacer()
        }
        .padding(.horizontal, 12)
        .padding(.bottom, 8)
    }

    private var nodeGroupsScrollView: some View {
        ScrollView(.vertical, showsIndicators: false) {
            let groups = displayedGroups
            if groups.isEmpty {
                VStack(spacing: 6) {
                    Text(localeStore.ui("nodes.empty_title"))
                        .font(.system(size: 12.5, weight: .medium))
                        .foregroundStyle(palette.textSecondary)
                    Text(localeStore.ui("nodes.empty_hint"))
                        .font(.system(size: 11))
                        .foregroundStyle(palette.textTertiary)
                        .multilineTextAlignment(.center)
                }
                .frame(maxWidth: .infinity)
                .padding(.horizontal, 16)
                .padding(.vertical, 36)
            } else {
                LazyVStack(spacing: 4) {
                    ForEach(groups) { section in
                        let isCollapsed = collapsedGroups.contains(section.id)
                        let refreshAction: (() -> Void)? = section.isRealSubscription
                            ? { Task { await viewModel.refreshSingleSubscription(group: section.rawGroup) } }
                            : nil
                        SubscriptionGroupHeader(
                            title: section.title,
                            count: section.nodes.count,
                            subscription: section.subscription,
                            isManualGroup: section.isManualGroup,
                            isCollapsed: isCollapsed,
                            isBusy: viewModel.isTestingLatency
                                || viewModel.isRefreshingSubscriptions
                                || viewModel.isMutatingSubscription,
                            palette: palette,
                            refreshHelp: localeStore.ui("subs.refresh_one"),
                            deleteHelp: localeStore.ui(
                                section.isManualGroup ? "subs.clear_manual" : "subs.delete"
                            ),
                            onToggle: {
                                withAnimation(.easeInOut(duration: 0.14)) {
                                    if isCollapsed {
                                        collapsedGroups.remove(section.id)
                                    } else {
                                        collapsedGroups.insert(section.id)
                                    }
                                }
                            },
                            onRefreshSubscription: refreshAction,
                            onDeleteGroup: { confirmAndDeleteSection(section) }
                        )

                        if !isCollapsed {
                            ForEach(section.nodes) { node in
                                let nodePolicy = viewModel.overridePolicy(for: node.name)
                                MasterNodeRow(
                                    node: node,
                                    isSelected: viewModel.status?.selectedOutbound == node.name
                                        || viewModel.inspectedNodeName == node.name,
                                    isActiveConnected: viewModel.isProtectedActive
                                        && viewModel.status?.selectedOutbound == node.name,
                                    overridePolicy: nodePolicy,
                                    latencyDisplay: viewModel.latencyDisplay(for: node),
                                    palette: palette,
                                    localeStore: localeStore,
                                    onSelect: {
                                        if node.isInfoPlaceholder {
                                            viewModel.inspectedNodeName = node.name
                                            onOpenInspectorForNode?()
                                            return
                                        }
                                        if nodePolicy == .ruleOnly {
                                            onOpenInspectorForNode?()
                                        }
                                        Task { await viewModel.selectNode(node.name) }
                                    },
                                    onTestLatency: { Task { await viewModel.testLatency(names: [node.name]) } },
                                    onDelete: { Task { await viewModel.removeNode(name: node.name) } }
                                )
                            }
                        }
                    }
                }
                .padding(.horizontal, 8)
                .padding(.bottom, 12)
            }
        }
        .clipped()
    }

    private var footerStatusBar: some View {
        HStack(spacing: 6) {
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
            .font(.system(size: 11.5))
            .foregroundStyle(palette.textSecondary)

            Spacer()

            Text(localeStore.ui("mode.\((viewModel.status?.mode ?? .rule).rawValue)"))
                .font(.system(size: 11.5))
                .foregroundStyle(palette.textTertiary)
        }
        .padding(.horizontal, 14)
        .frame(height: 36)
    }

    private var displayedGroups: [NodeGroupSection] {
        let sections = viewModel.groupedUserNodes(
            defaultGroupTitle: localeStore.ui("nodes.default_group")
        )
        guard filterMode == .fastest else { return sections }
        return sections.map { section in
            let sorted = section.nodes.sorted { lhs, rhs in
                sortRank(lhs) < sortRank(rhs)
            }
            return NodeGroupSection(
                title: section.title,
                rawGroup: section.rawGroup,
                nodes: sorted,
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

    private func sortRank(_ node: OutboundNode) -> UInt64 {
        if node.isInfoPlaceholder {
            return UInt64.max
        }
        switch viewModel.latencyDisplay(for: node) {
        case .measured(let ms): return ms
        case .untested: return UInt64.max - 2
        case .timeout: return UInt64.max - 1
        }
    }
}
