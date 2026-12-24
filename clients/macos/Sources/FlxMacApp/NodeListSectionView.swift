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
@MainActor @inline(never)
func NodeListSectionView(
    viewModel: AppViewModel,
    themeController: ThemeController,
    localeStore: GlobalLocaleStore,
    onOpenRulesForNode: (() -> Void)? = nil
) -> AnyView {
    let palette = FlxCraftPalette.resolve(themeController.resolvedTheme)
    let openAddNodeSheet: @MainActor () -> Void = {
        viewModel.lastAddError = nil
        viewModel.lastSubFetchResult = nil
        viewModel.lastImportResult = nil
        viewModel.isAddSheetPresented = true
    }

    return _flxBagState { bag in
        let b = bag.wrappedValue
        let sortMode: NodeListSortMode = (b.i & 1) != 0 ? .originalOrder : .healthFirst
        let isAddHovered = (b.i & 2) != 0
        let isSortHovered = (b.i & 4) != 0
        let draggingBinding = Binding<String?>(
            get: { bag.wrappedValue.s0.isEmpty ? nil : bag.wrappedValue.s0 },
            set: { bag.wrappedValue.s0 = $0 ?? "" }
        )
        let dropBinding = Binding<String?>(
            get: { bag.wrappedValue.s1.isEmpty ? nil : bag.wrappedValue.s1 },
            set: { bag.wrappedValue.s1 = $0 ?? "" }
        )
        let searchBinding = Binding<String>(
            get: { viewModel.nodeSearchQuery },
            set: { viewModel.nodeSearchQuery = $0 }
        )

        let headerBar = flxH5(5, palette.u(localeStore, _Uk.nav_nodes, _fs(25, 1, 22)), palette.t("·", _fs(25, 1, 23)), flxNumericText(
                "\(viewModel.routableUserNodes.count)", 12.5, .semibold,
                viewModel.routableUserNodes.isEmpty ? palette.textTertiary : palette.neutralMeta
            ), flxSpacer(), flxMenu([
                .item(localeStore.ui(_Uk.add_title), icon: "plus.circle", action: openAddNodeSheet),
                .item(localeStore.ui(_Uk.w31_new_group), icon: "rectangle.3.group") {
                    viewModel.openGroupSheet(preselectedNodes: flxSortStrings(Array(viewModel.wave3031.selectedNodeIdsForPool)))
                }
            ], label: flxIcon("plus", 13.5, .medium, isAddHovered ? palette.textPrimary : palette.textSecondary)
                .flxFrame(width: 24, height: 24).craftBg(isAddHovered ? palette.rowHoverFill : .clear, radius: 6), fixed: true)
            .flxHelp(localeStore.ui(_Uk.add_title)).flxHover { h in bag.wrappedValue.i = h ? (bag.wrappedValue.i | 2) : (bag.wrappedValue.i & ~2) })
            .flxPad(.top, 16).flxPadH(14).flxPad(.bottom, 10)

        var searchItems: [AnyView] = [
            palette.ic("magnifyingglass", _fs(23, 0, 23)),
            flxTextField(localeStore.ui(_Uk.nodes_search_placeholder), text: searchBinding, color: palette.textPrimary)
        ]
        if !viewModel.nodeSearchQuery.isEmpty {
            searchItems.append(_flxPlainBtn(palette.ic("xmark.circle.fill", _fs(22, 0, 23))) { viewModel.nodeSearchQuery = "" })
        }
        let isOriginalSort = (sortMode == .originalOrder)
        let searchAndSortBar = flxH2(6, flxHL(6, searchItems).flxPadH(9).flxFrame(height: 30).flxBox(palette, 9, 6, 8), flxMenu(NodeListSortMode.allCases.map { mode in
                .item(localeStore.ui(mode == .healthFirst ? _Uk.nodes_sort_health : _Uk.nodes_sort_original), icon: sortMode == mode ? "checkmark" : nil) {
                    bag.wrappedValue.i = mode == .originalOrder ? (bag.wrappedValue.i | 1) : (bag.wrappedValue.i & ~1)
                }
            }, label: flxIcon("arrow.up.arrow.down", 11, .medium, isOriginalSort ? palette.textPrimary : (isSortHovered ? palette.textPrimary : palette.textSecondary))
                .flxFrame(width: 28, height: 30).craftBoxSurface(fill: isSortHovered ? palette.rowHoverFill : palette.inputFill, border: palette.hairline, radius: 8), fixed: true)
            .flxHelp(localeStore.ui(_Uk.nodes_sort_help)).flxHover { h in bag.wrappedValue.i = h ? (bag.wrappedValue.i | 4) : (bag.wrappedValue.i & ~4) })
            .flxPadH(12).flxPad(.bottom, 8)

        let query = _flxTrimLow(viewModel.nodeSearchQuery)
        let shouldShowAuto = !viewModel.routableUserNodes.isEmpty && (query.isEmpty || localeStore.ui(_Uk.nodes_auto_select_title).lowercased().contains(query) || query.contains("auto"))
        let groups = viewModel.groupedUserNodes(defaultGroupTitle: localeStore.ui(_Uk.nodes_default_group), preserveOriginalOrder: isOriginalSort)

        let inner: AnyView
        if groups.isEmpty && !shouldShowAuto {
            var emptyItems: [AnyView] = [
                palette.u(localeStore, _Uk.nodes_empty_title, _fs(25, 1, 22)),
                palette.u(localeStore, _Uk.nodes_empty_hint, _fs(22, 0, 23)).flxTextAlign(.center)
            ]
            if query.isEmpty {
                emptyItems.append(palette.upb(localeStore, _Uk.home_switch_hint_import_cta, "plus", _bf(28, 12, 23, false, false), openAddNodeSheet).flxPad(.top, 6))
            }
            inner = flxVC(6, emptyItems).flxFlexFrame(maxWidth: .infinity).flxPad(16, 36)
        } else {
            let rows = _buildNodeListRows(
                groups: groups, shouldShowAuto: shouldShowAuto, bag: bag,
                draggingGroup: draggingBinding, dropTargetGroup: dropBinding,
                viewModel: viewModel, palette: palette, localeStore: localeStore,
                openAddNodeSheet: openAddNodeSheet, onOpenRulesForNode: onOpenRulesForNode
            )
            inner = flxLazyVList(spacing: 2, rows).flxPad(.top, 2).flxPadH(8).flxPad(.bottom, 16)
        }
        return flxVC(0, [
            headerBar,
            searchAndSortBar,
            Wave31NodeGroupViews.multiSelectBar(viewModel: viewModel, palette: palette, localeStore: localeStore),
            flxScroll(.vertical, indicators: false, inner).flxClip()
        ]).flxFillBg(palette.listColumn)
    }
}

@MainActor @inline(never)
private func _buildNodeListRows(
    groups: [NodeGroupSection],
    shouldShowAuto: Bool,
    bag: Binding<_FlxBag>,
    draggingGroup: Binding<String?>,
    dropTargetGroup: Binding<String?>,
    viewModel: AppViewModel,
    palette: FlxCraftPalette,
    localeStore: GlobalLocaleStore,
    openAddNodeSheet: @escaping @MainActor () -> Void,
    onOpenRulesForNode: (() -> Void)?
) -> [AnyView] {
    var rows: [AnyView] = []
    if shouldShowAuto {
        let fastestNode = viewModel.autoSelectFastestNode
        let autoSelected = viewModel.isAutoSelectOutbound && viewModel.inspectedNodeName == nil
        rows.append(AnyView(AutoSelectNodeRow(
            isSelected: autoSelected,
            isActiveConnected: viewModel.isProtectedActive && viewModel.isAutoSelectOutbound,
            isTestingLatency: viewModel.isTestingLatency,
            subtitle: viewModel.autoSelectRowSubtitle(),
            latencyDisplay: fastestNode.map { viewModel.latencyDisplay(for: $0) } ?? .untested,
            palette: palette, localeStore: localeStore,
            onSelect: { viewModel.inspectedNodeName = nil; flxTask { _ = await viewModel.selectAutoFastest() } },
            onSpeedTest: { flxTask { await viewModel.testLatency() } }
        )))
        if viewModel.allRoutableNodesTimedOut && !viewModel.isTestingLatency {
            rows.append(flxV2(6, palette.u(localeStore, _Uk.nodes_all_timeout_hint, _fs(22, 0, 22)).flxLineLimit(2).flxWrap(), flxH3(6,
                palette.ubt(localeStore, _Uk.nodes_retest_cta, "speedometer", _bf(24, 8, 24, false, viewModel.isTestingLatency || viewModel.connectionPhase == .offline)) { await viewModel.testLatency() },
                palette.ub(localeStore, _Uk.home_switch_hint_import_cta, "plus", _bf(24, 8, 24, false, false), openAddNodeSheet),
                flxSpacer(2)
            )).flxPad(9, 8).flxBox(palette, 4, 6, 8).flxPad(.vertical, 4))
        }
        if !groups.isEmpty { rows.append(palette.div().flxPad(8, 6)) }
    }
    rows.append(contentsOf: Wave31NodeGroupViews.customGroupsRows(viewModel: viewModel, palette: palette, localeStore: localeStore))
    let activeNodeName = viewModel.effectiveDefaultExitNode?.name ?? viewModel.status?.selectedOutbound
    for (index, section) in groups.enumerated() {
        if index > 0 { rows.append(palette.div().flxPadH(8).flxPad(.top, 9).flxPad(.bottom, 5)) }
        let isCollapsed = bag.wrappedValue.set.contains(section.id)
        let containsActive = activeNodeName.map { a in section.nodes.contains { $0.name == a } } ?? false
        let routableNames = section.nodes.map(\.name)
        let refreshAction: (() -> Void)? = section.isRealSubscription ? { flxTask { await viewModel.refreshSingleSubscription(group: section.rawGroup) } } : nil
        rows.append(SubscriptionGroupHeader(
            title: section.title, count: section.nodes.count, subscription: section.subscription, infoNodes: section.infoNodes,
            isManualGroup: section.isManualGroup, isRealSubscription: section.isRealSubscription, isCollapsed: isCollapsed,
            containsActiveOutbound: containsActive, isDropTargeted: dropTargetGroup.wrappedValue == section.rawGroup && section.isRealSubscription,
            isBusy: viewModel.isTestingLatency || viewModel.isRefreshingSubscriptions || viewModel.isMutatingSubscription,
            hasRoutableNodes: !routableNames.isEmpty, hasTimedOutNodes: !viewModel.timedOutUserNodes.isEmpty,
            palette: palette, localeStore: localeStore,
            onToggle: {
                withAnimation(.easeInOut(duration: 0.14)) {
                    if isCollapsed { bag.wrappedValue.set.remove(section.id) } else { bag.wrappedValue.set.insert(section.id) }
                }
            },
            onRefreshSubscription: refreshAction,
            onTestGroup: { guard !routableNames.isEmpty else { return }; flxTask { await viewModel.testLatency(names: routableNames) } },
            onManageSubscriptions: { viewModel.isSubManagerSheetPresented = true },
            onAddNode: openAddNodeSheet,
            onCleanTimedOut: { flxTask { _ = await viewModel.cleanTimedOutNodes() } },
            onDeleteGroup: {
                let displayTitle = section.isManualGroup ? section.title : NodeDisplayFormatter.humanizedSubscriptionTitle(section.title, localeStore: localeStore)
                let title = localeStore.ui(section.isManualGroup ? _Uk.subs_clear_manual_confirm_title : _Uk.subs_delete_confirm_title)
                let msg = section.isManualGroup ? localeStore.ui(_Uk.subs_clear_manual_confirm_body, "count", "\(section.nodes.count)") : localeStore.ui(_Uk.subs_delete_confirm_body, "group", displayTitle, "count", "\(section.nodes.count)")
                if CraftConfirmDialog.confirmDestructive(title: title, message: msg, confirmTitle: localeStore.ui(section.isManualGroup ? _Uk.subs_clear_manual : _Uk.subs_delete), cancelTitle: localeStore.ui(_Uk.add_cancel)) {
                    let rawGroup = section.rawGroup
                    flxTask { _ = await viewModel.removeSubscription(group: rawGroup, removeNodes: true) }
                }
            }
        ).subscriptionGroupReorderable(enabled: section.isRealSubscription, group: section.rawGroup, draggingGroup: draggingGroup, dropTargetGroup: dropTargetGroup) { source, target in
            withAnimation(.easeInOut(duration: 0.16)) { _ = viewModel.moveSubscriptionGroup(source, to: target) }
        })
        if !isCollapsed {
            for node in section.nodes {
                let nodePolicy = viewModel.overridePolicy(for: node.name)
                let isDefaultExit = !viewModel.isAutoSelectOutbound && viewModel.status?.selectedOutbound == node.name
                let isRowSelected = (viewModel.inspectedNodeName == node.name) || (viewModel.inspectedNodeName == nil && isDefaultExit)
                rows.append(AnyView(MasterNodeRow(
                    node: node, isSelected: isRowSelected, isMultiSelected: viewModel.wave3031.selectedNodeIdsForPool.contains(node.name),
                    isDefaultExit: isDefaultExit, isActiveConnected: viewModel.isProtectedActive && (activeNodeName == node.name),
                    isTestingLatency: viewModel.isTestingLatency, overridePolicy: nodePolicy,
                    exclusiveRuleCount: viewModel.nodePolicy(for: node.name)?.customConditionCount ?? 0,
                    latencyDisplay: viewModel.latencyDisplay(for: node), customGroups: viewModel.wave3031.outboundGroups,
                    palette: palette, localeStore: localeStore,
                    onSelect: { viewModel.inspectedNodeName = node.name },
                    onToggleMultiSelect: { viewModel.toggleNodeMultiSelection(node.name) },
                    onAddToGroup: { grp in flxTask { await viewModel.addNode(node.name, toGroup: grp) } },
                    onCreateGroupWithNode: {
                        var pool = viewModel.wave3031.selectedNodeIdsForPool; pool.insert(node.name)
                        viewModel.openGroupSheet(preselectedNodes: flxSortStrings(Array(pool)))
                    },
                    onSetDefault: {
                        viewModel.inspectedNodeName = node.name
                        if nodePolicy == .ruleOnly { onOpenRulesForNode?() }
                        flxTask { await viewModel.selectNode(node.name) }
                    },
                    onTestLatency: { flxTask { await viewModel.testLatency(names: [node.name]) } },
                    onInspect: { viewModel.inspectedNodeName = node.name; onOpenRulesForNode?() },
                    onDelete: { flxTask { await viewModel.removeNode(name: node.name) } }
                )))
            }
        }
    }
    return rows
}
