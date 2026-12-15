// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

enum NodeListFilterMode: String, CaseIterable, Identifiable {
    case all
    case fastest

    var id: String { rawValue }
}

/// Middle master node list column (`220...340 pt`, `#FAFAFB` light / `#111316` dark) uniting
/// `mgo` + `emo` + `Shadowrocket` details:
/// - Top header: `Nodes · N` + minimal speed-test & `+` add icon buttons
/// - Compact search bar + emo-style `All` / `Fastest` micro-filter pills
/// - Collapsible subscription group headers (`v / >` arrow + group name + count + per-group refresh)
/// - Ultra-clean Shadowrocket dual-line node rows (node name + faint protocol label + colored ms)
struct NodeListSectionView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore
    var onOpenInspectorForNode: (() -> Void)? = nil

    @State private var filterMode: NodeListFilterMode = .all
    @State private var collapsedGroups: Set<String> = []
    @State private var isRefreshHovered: Bool = false
    @State private var isAddHovered: Bool = false

    private var palette: FlxCraftPalette {
        FlxCraftPalette.resolve(themeController.resolvedTheme)
    }

    var body: some View {
        VStack(spacing: 0) {
            // Header row: `节点 · 7` + speed-test & `+` icons (mgo style)
            HStack(spacing: 6) {
                Text(localeStore.ui("nav.nodes"))
                    .font(.system(size: 12.5, weight: .medium))
                    .foregroundStyle(palette.textSecondary)

                Text("·")
                    .font(.system(size: 12.5, weight: .medium))
                    .foregroundStyle(palette.textTertiary)

                Text("\(viewModel.userNodes.count)")
                    .font(.system(size: 12.5, weight: .semibold, design: .monospaced))
                    .foregroundStyle(
                        viewModel.userNodes.isEmpty ? palette.textTertiary : palette.statusGreen
                    )

                Spacer()

                Button {
                    Task { await viewModel.testLatency() }
                } label: {
                    Image(systemName: "arrow.clockwise")
                        .font(.system(size: 12.5, weight: .medium))
                        .foregroundStyle(isRefreshHovered ? palette.textPrimary : palette.textSecondary)
                        .frame(width: 26, height: 26)
                        .background(
                            isRefreshHovered ? palette.rowHoverFill : .clear,
                            in: RoundedRectangle(cornerRadius: 6, style: .continuous)
                        )
                }
                .buttonStyle(.plain)
                .disabled(viewModel.userNodes.isEmpty || viewModel.isTestingLatency)
                .help(localeStore.ui("help.speed_test"))
                .onHover { isRefreshHovered = $0 }

                Button {
                    viewModel.lastAddError = nil
                    viewModel.lastSubFetchResult = nil
                    viewModel.lastImportResult = nil
                    viewModel.isAddSheetPresented = true
                } label: {
                    Image(systemName: "plus")
                        .font(.system(size: 13.5, weight: .medium))
                        .foregroundStyle(isAddHovered ? palette.textPrimary : palette.textSecondary)
                        .frame(width: 26, height: 26)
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

            // Compact search field (emo style)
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

            // Compact emo-style filter pills: `全部` / `速度优先`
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

            // Scrollable collapsible subscription groups + dual-line rows (strictly clipped)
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
                            let isCollapsed = collapsedGroups.contains(section.title)
                            SubscriptionGroupHeader(
                                title: section.title,
                                count: section.nodes.count,
                                isCollapsed: isCollapsed,
                                isTesting: viewModel.isTestingLatency,
                                palette: palette,
                                refreshHelp: localeStore.ui("help.group_test"),
                                onToggle: {
                                    withAnimation(.easeInOut(duration: 0.14)) {
                                        if isCollapsed {
                                            collapsedGroups.remove(section.title)
                                        } else {
                                            collapsedGroups.insert(section.title)
                                        }
                                    }
                                },
                                onRefreshGroup: {
                                    let names = section.nodes.map(\.name)
                                    Task { await viewModel.testLatency(names: names) }
                                }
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

            // Quiet bottom status anchor matching mgo's bottom column footer
            Rectangle()
                .fill(palette.hairline)
                .frame(height: 0.5)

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
        .background(palette.listColumn)
    }

    private var displayedGroups: [NodeGroupSection] {
        let sections = viewModel.groupedUserNodes(
            defaultGroupTitle: localeStore.ui("nodes.default_group")
        )
        guard filterMode == .fastest else { return sections }
        return sections.map { section in
            let sorted = section.nodes.sorted { lhs, rhs in
                sortRank(viewModel.latencyDisplay(for: lhs)) < sortRank(viewModel.latencyDisplay(for: rhs))
            }
            return NodeGroupSection(title: section.title, nodes: sorted)
        }
    }

    private func sortRank(_ display: NodeLatencyDisplay) -> UInt64 {
        switch display {
        case .measured(let ms): return ms
        case .untested: return UInt64.max - 1
        case .timeout: return UInt64.max
        }
    }
}
