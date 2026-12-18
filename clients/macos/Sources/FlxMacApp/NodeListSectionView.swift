// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

enum NodeListSortMode: String, CaseIterable, Identifiable {
    case healthFirst
    case originalOrder

    var id: String { rawValue }
}

/// Middle master node list column (`220...340 pt`):
/// - Clean top header: `Nodes · N` + `+` add menu (no duplicate unlabeled refresh/stack icons)
/// - Compact search bar + sort toggle (defaults to Healthy First: low-latency -> untested -> timed-out bottom)
/// - Pinned "Auto Select" row + collapsible subscription groups (no duplicate bottom status footer)
struct NodeListSectionView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore
    var onOpenRulesForNode: (() -> Void)? = nil

    @State private var sortMode: NodeListSortMode = .healthFirst
    @State private var collapsedGroups: Set<String> = []
    @State private var draggingSubscriptionGroup: String?
    @State private var dropTargetGroup: String?
    @State private var isAddHovered: Bool = false
    @State private var isSortHovered: Bool = false

    private var palette: FlxCraftPalette {
        FlxCraftPalette.resolve(themeController.resolvedTheme)
    }

    var body: AnyView {
        flxVList(spacing: 0, [
            headerBar,
            searchAndSortBar,
            Wave31NodeGroupViews.multiSelectBar(viewModel: viewModel, palette: palette, localeStore: localeStore),
            nodeGroupsScrollView
        ]).flxFillBg(palette.listColumn)
    }

    private var headerBar: AnyView {
        flxHList(spacing: 5, [
            flxText(localeStore.ui("nav.nodes"), 12.5, .medium, palette.textSecondary),
            flxText("·", 12.5, .medium, palette.textTertiary),
            flxNumericText(
                "\(viewModel.routableUserNodes.count)",
                12.5, .semibold,
                viewModel.routableUserNodes.isEmpty ? palette.textTertiary : palette.neutralMeta
            ),
            flxSpacer(),
            Menu {
                Button(action: openAddNodeSheet) { Label(localeStore.ui("add.title"), systemImage: "plus.circle") }
                Button {
                    viewModel.openGroupSheet(
                        preselectedNodes: flxSortStrings(Array(viewModel.wave3031.selectedNodeIdsForPool))
                    )
                } label: {
                    Label(localeStore.ui("w31.new_group"), systemImage: "rectangle.3.group")
                }
            } label: {
                flxIcon("plus", 13.5, .medium, isAddHovered ? palette.textPrimary : palette.textSecondary)
                    .flxFrame(width: 24, height: 24).craftBg(isAddHovered ? palette.rowHoverFill : .clear, radius: 6)
            }
            .flxBorderlessMenu(hiddenIndicator: true).flxFixed(horizontal: true, vertical: true)
            .flxHelp(localeStore.ui("add.title")).flxHover { isAddHovered = $0 }
        ]).flxPad(.top, 16).flxPad(.horizontal, 14).flxPad(.bottom, 10)
    }

    private var searchAndSortBar: AnyView {
        var searchItems: [AnyView] = [
            flxIcon("magnifyingglass", 11.5, .regular, palette.textTertiary),
            TextField(localeStore.ui("nodes.search_placeholder"), text: $viewModel.nodeSearchQuery)
                .flxPlainTextField().flxSetFont(flxFont(12)).flxFg(palette.textPrimary)
        ]
        if !viewModel.nodeSearchQuery.isEmpty {
            searchItems.append(_flxPlainBtn(flxIcon("xmark.circle.fill", 11, .regular, palette.textTertiary)) {
                viewModel.nodeSearchQuery = ""
            })
        }
        let isOriginalSort = (sortMode == .originalOrder)
        return flxHList(spacing: 6, [
            flxHList(spacing: 6, searchItems)
                .flxPad(.horizontal, 9).flxFrame(height: 30)
                .craftBoxSurface(fill: palette.inputFill, border: palette.hairline, radius: 8),
            Menu {
                ForEach(NodeListSortMode.allCases) { mode in
                    Button { sortMode = mode } label: {
                        let title = localeStore.ui(mode == .healthFirst ? "nodes.sort_health" : "nodes.sort_original")
                        if sortMode == mode { Label(title, systemImage: "checkmark") } else { Text(title) }
                    }
                }
            } label: {
                flxIcon(
                    "arrow.up.arrow.down", 11, .medium,
                    isOriginalSort ? palette.textPrimary : (isSortHovered ? palette.textPrimary : palette.textSecondary)
                )
                .flxFrame(width: 28, height: 30)
                .craftBoxSurface(
                    fill: isSortHovered ? palette.rowHoverFill : palette.inputFill,
                    border: palette.hairline,
                    radius: 8
                )
            }
            .flxBorderlessMenu(hiddenIndicator: true).flxFixed(horizontal: true, vertical: true)
            .flxHelp(localeStore.ui("nodes.sort_help")).flxHover { isSortHovered = $0 }
        ]).flxPad(.horizontal, 12).flxPad(.bottom, 8)
    }

    private var shouldShowAutoSelectRow: Bool {
        guard !viewModel.routableUserNodes.isEmpty else { return false }
        let query = viewModel.nodeSearchQuery.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        return query.isEmpty || localeStore.ui("nodes.auto_select_title").lowercased().contains(query) || query.contains("auto")
    }

    private var nodeGroupsScrollView: AnyView {
        let groups = displayedGroups
        let isSearchEmpty = viewModel.nodeSearchQuery.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        var emptyItems: [AnyView] = [
            flxText(localeStore.ui("nodes.empty_title"), 12.5, .medium, palette.textSecondary),
            flxText(localeStore.ui("nodes.empty_hint"), 11, .regular, palette.textTertiary).flxTextAlign(.center)
        ]
        if isSearchEmpty {
            emptyItems.append(
                CraftPrimaryButton(
                    title: localeStore.ui("home.switch_hint_import_cta"),
                    systemImage: "plus",
                    height: 28,
                    horizontalPadding: 12,
                    fontSize: 11.5,
                    palette: palette,
                    action: openAddNodeSheet
                ).flxPad(.top, 6)
            )
        }
        let inner: AnyView = (groups.isEmpty && !shouldShowAutoSelectRow)
            ? flxVList(spacing: 6, emptyItems).flxFlexFrame(maxWidth: .infinity).flxPad(flxEdge(16, 36))
            : flxLazyVList(spacing: 2, buildNodeListRows(groups: groups)).flxPad(.top, 2).flxPad(.horizontal, 8).flxPad(.bottom, 16)
        return flxScroll(.vertical, indicators: false, inner).flxClip()
    }

    private func buildNodeListRows(groups: [NodeGroupSection]) -> [AnyView] {
        var rows: [AnyView] = []
        if shouldShowAutoSelectRow {
            let fastestNode = viewModel.autoSelectFastestNode
            let autoSelected = viewModel.isAutoSelectOutbound && viewModel.inspectedNodeName == nil
            rows.append(AnyView(AutoSelectNodeRow(
                isSelected: autoSelected,
                isActiveConnected: viewModel.isProtectedActive && viewModel.isAutoSelectOutbound,
                isTestingLatency: viewModel.isTestingLatency,
                subtitle: viewModel.autoSelectRowSubtitle(),
                latencyDisplay: fastestNode.map { viewModel.latencyDisplay(for: $0) } ?? .untested,
                palette: palette,
                localeStore: localeStore,
                onSelect: {
                    viewModel.inspectedNodeName = nil
                    flxTask { _ = await viewModel.selectAutoFastest() }
                },
                onSpeedTest: { flxTask { await viewModel.testLatency() } }
            )))
            if viewModel.allRoutableNodesTimedOut && !viewModel.isTestingLatency {
                rows.append(allTimedOutListRecoveryStrip)
            }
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
                ? { flxTask { await viewModel.refreshSingleSubscription(group: section.rawGroup) } }
                : nil
            rows.append(AnyView(SubscriptionGroupHeader(
                title: section.title,
                count: section.nodes.count,
                subscription: section.subscription,
                infoNodes: section.infoNodes,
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
                    flxTask { await viewModel.testLatency(names: routableNames) }
                },
                onManageSubscriptions: { viewModel.isSubManagerSheetPresented = true },
                onAddNode: openAddNodeSheet,
                onCleanTimedOut: { flxTask { _ = await viewModel.cleanTimedOutNodes() } },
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
                    let isRowSelected = (viewModel.inspectedNodeName == node.name)
                        || (viewModel.inspectedNodeName == nil && isDefaultExit)
                    rows.append(AnyView(MasterNodeRow(
                        node: node,
                        isSelected: isRowSelected,
                        isMultiSelected: viewModel.wave3031.selectedNodeIdsForPool.contains(node.name),
                        isDefaultExit: isDefaultExit,
                        isActiveConnected: viewModel.isProtectedActive && (activeNodeName == node.name),
                        isTestingLatency: viewModel.isTestingLatency,
                        overridePolicy: nodePolicy,
                        exclusiveRuleCount: viewModel.nodePolicy(for: node.name)?.customConditionCount ?? 0,
                        latencyDisplay: viewModel.latencyDisplay(for: node),
                        customGroups: viewModel.wave3031.outboundGroups,
                        palette: palette,
                        localeStore: localeStore,
                        onSelect: { viewModel.inspectedNodeName = node.name },
                        onToggleMultiSelect: { viewModel.toggleNodeMultiSelection(node.name) },
                        onAddToGroup: { grp in flxTask { await viewModel.addNode(node.name, toGroup: grp) } },
                        onCreateGroupWithNode: {
                            var pool = viewModel.wave3031.selectedNodeIdsForPool
                            pool.insert(node.name)
                            viewModel.openGroupSheet(preselectedNodes: flxSortStrings(Array(pool)))
                        },
                        onSetDefault: {
                            viewModel.inspectedNodeName = node.name
                            if nodePolicy == .ruleOnly { onOpenRulesForNode?() }
                            flxTask { await viewModel.selectNode(node.name) }
                        },
                        onTestLatency: { flxTask { await viewModel.testLatency(names: [node.name]) } },
                        onInspect: {
                            viewModel.inspectedNodeName = node.name
                            onOpenRulesForNode?()
                        },
                        onDelete: { flxTask { await viewModel.removeNode(name: node.name) } }
                    )))
                }
            }
        }
        return rows
    }

    private var displayedGroups: [NodeGroupSection] {
        viewModel.groupedUserNodes(
            defaultGroupTitle: localeStore.ui("nodes.default_group"),
            preserveOriginalOrder: sortMode == .originalOrder
        )
    }

    private func confirmAndDeleteSection(_ section: NodeGroupSection) {
        let displayTitle = section.isManualGroup
            ? section.title
            : NodeDisplayFormatter.humanizedSubscriptionTitle(section.title, localeStore: localeStore)
        let title = localeStore.ui(
            section.isManualGroup ? "subs.clear_manual_confirm_title" : "subs.delete_confirm_title"
        )
        let message = section.isManualGroup
            ? localeStore.ui("subs.clear_manual_confirm_body", params: ["count": "\(section.nodes.count)"])
            : localeStore.ui("subs.delete_confirm_body", params: ["group": displayTitle, "count": "\(section.nodes.count)"])
        let confirmTitle = localeStore.ui(section.isManualGroup ? "subs.clear_manual" : "subs.delete")
        if CraftConfirmDialog.confirmDestructive(
            title: title,
            message: message,
            confirmTitle: confirmTitle,
            cancelTitle: localeStore.ui("add.cancel")
        ) {
            let rawGroup = section.rawGroup
            flxTask { _ = await viewModel.removeSubscription(group: rawGroup, removeNodes: true) }
        }
    }

    private var allTimedOutListRecoveryStrip: AnyView {
        flxVList(alignment: .leading, spacing: 6, [
            flxText(localeStore.ui("nodes.all_timeout_hint"), 11, .regular, palette.textSecondary)
                .flxLineLimit(2).flxFixed(horizontal: false, vertical: true),
            flxHList(spacing: 6, [
                CraftBorderedButton(
                    title: localeStore.ui("nodes.retest_cta"),
                    systemImage: "speedometer",
                    height: 24,
                    horizontalPadding: 8,
                    palette: palette,
                    disabled: viewModel.isTestingLatency || viewModel.connectionPhase == .offline
                ) {
                    flxTask { await viewModel.testLatency() }
                },
                CraftBorderedButton(
                    title: localeStore.ui("home.switch_hint_import_cta"),
                    systemImage: "plus",
                    height: 24,
                    horizontalPadding: 8,
                    palette: palette,
                    action: openAddNodeSheet
                ),
                flxSpacer(2)
            ])
        ])
        .flxPad(flxEdge(9, 8))
        .craftBoxSurface(fill: palette.cardSecondary, border: palette.hairline, radius: 8, lineWidth: 0.5)
        .flxPad(.vertical, 4)
    }

    private func openAddNodeSheet() {
        viewModel.lastAddError = nil
        viewModel.lastSubFetchResult = nil
        viewModel.lastImportResult = nil
        viewModel.isAddSheetPresented = true
    }
}
