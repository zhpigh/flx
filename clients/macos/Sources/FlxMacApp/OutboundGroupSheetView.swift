// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Wave 31B modal for creating or editing a custom outbound exit group / constrained multi-select pool.
struct OutboundGroupSheetView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore

    @State private var name: String = ""
    @State private var selectedNodes: Set<String> = []
    @State private var strategy: OutboundGroupStrategy = .fastest
    @State private var outagePolicy: OutagePolicy = .strictHold

    private var palette: FlxCraftPalette {
        FlxCraftPalette.resolve(themeController.resolvedTheme)
    }

    private var editing: OutboundGroupView? { viewModel.wave3031.editingGroup }
    private var canSave: Bool {
        !name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && !selectedNodes.isEmpty && !viewModel.wave3031.isMutatingGroup
    }

    var body: AnyView {
        flxErase {
            FlxVStack(alignment: .leading, spacing: 14) {
                FlxHStack {
                    flxText(localeStore.ui(editing == nil ? "w31.new_group" : "w31.edit_group"), 17, .semibold, palette.textPrimary)
                        .flxTrack(-0.25)
                    Spacer()
                    FlxBtn { viewModel.wave3031.isGroupSheetPresented = false } label: {
                        flxIcon("xmark", 11.5, .semibold, palette.textSecondary)
                            .flxFrame(width: 26, height: 26)
                            .craftBg(palette.inputFill, radius: 7)
                    }
                }

                TextField(localeStore.ui("w31.group_name_placeholder"), text: $name)
                    .flxPlainTextField()
                    .flxSetFont(flxFont(13))
                    .flxFg(palette.textPrimary)
                    .flxPad(flxEdge(10, 8))
                    .craftBoxSurface(fill: palette.inputFill, border: palette.cardBorder, radius: 8)

                FlxVStack(alignment: .leading, spacing: 6) {
                    flxText(localeStore.ui("w31.group_nodes_label"), 12, .medium, palette.textSecondary)
                    FlxScroll(.vertical, showsIndicators: true) {
                        flxVList(alignment: .leading, spacing: 3, viewModel.routableUserNodes.map { node in
                            let checked = selectedNodes.contains(node.name)
                            return FlxBtn {
                                if checked { selectedNodes.remove(node.name) } else { selectedNodes.insert(node.name) }
                            } label: {
                                FlxHStack(spacing: 8) {
                                    FlxZStack {
                                        flxRR(4)
                                            .fill(checked ? palette.accent : palette.inputFill)
                                            .flxFrame(width: 15, height: 15)
                                            .overlay { flxRR(4).strokeBorder(checked ? palette.accent : palette.cardBorder, lineWidth: 1) }
                                        if checked { flxIcon("checkmark", 9, .bold, palette.textOnAccent) }
                                    }
                                    flxText(node.name, 12.5, checked ? .semibold : .regular, palette.textPrimary)
                                        .flxLineLimit(1)
                                    Spacer(minLength: 4)
                                    flxText(node.protocolShortBadge, 10, .regular, palette.textTertiary, .monospaced)
                                        .ltrTechnicalField()
                                }
                                .flxPad(flxEdge(9, 6))
                                .craftBg(checked ? palette.rowSelectedFill : .clear, radius: 7)
                                .flxShapeRR(7)
                            }
                        })
                        .flxPad(6)
                    }
                    .flxFrame(height: 150)
                    .craftBoxSurface(fill: palette.inputFill, border: palette.hairline, radius: 9)

                    if !selectedNodes.isEmpty {
                        FlxHStack(spacing: 6) {
                            CraftStatusDot(color: palette.statusGreen, size: 5.5)
                            flxText(
                                localeStore.ui("w31.pool_lock_hint", params: ["count": "\(selectedNodes.count)"]),
                                11.5, .regular, palette.textSecondary
                            )
                            .flxFixed(horizontal: false, vertical: true)
                        }
                    }
                }

                FlxVStack(alignment: .leading, spacing: 6) {
                    flxText(localeStore.ui("w31.strategy_label"), 12, .medium, palette.textSecondary)
                    CraftSegmentedControl(
                        options: OutboundGroupStrategy.allCases,
                        selection: strategy,
                        label: { localeStore.ui("w31.strategy.\($0.rawValue)") },
                        palette: palette,
                        equalWidth: true
                    ) { strategy = $0 }
                }

                FlxVStack(alignment: .leading, spacing: 6) {
                    flxText(localeStore.ui("w31.outage_label"), 12, .medium, palette.textSecondary)
                    CraftSegmentedControl(
                        options: OutagePolicy.allCases,
                        selection: outagePolicy,
                        label: { localeStore.ui("w31.outage.\($0.rawValue)") },
                        palette: palette,
                        equalWidth: true
                    ) { outagePolicy = $0 }
                }

                flxDivider(palette.hairline)

                FlxHStack(spacing: 8) {
                    if let editing {
                        CraftBorderedButton(
                            title: localeStore.ui("w31.group_delete"),
                            destructive: true,
                            height: 30,
                            horizontalPadding: 10,
                            palette: palette
                        ) {
                            Task {
                                _ = await viewModel.deleteOutboundGroup(groupId: editing.groupId)
                                viewModel.wave3031.isGroupSheetPresented = false
                            }
                        }
                    }
                    Spacer()
                    CraftBorderedButton(
                        title: localeStore.ui("add.cancel"),
                        height: 30,
                        horizontalPadding: 12,
                        palette: palette
                    ) {
                        viewModel.wave3031.isGroupSheetPresented = false
                    }
                    CraftPrimaryButton(
                        title: localeStore.ui("w31.save"),
                        height: 30,
                        horizontalPadding: 14,
                        fontSize: 12,
                        palette: palette,
                        disabled: !canSave
                    ) {
                        let ordered = viewModel.routableUserNodes.map(\.name).filter { selectedNodes.contains($0) }
                        let finalNodes = ordered.isEmpty ? Array(selectedNodes).sorted() : ordered
                        Task {
                            _ = await viewModel.saveOutboundGroup(
                                groupId: editing?.groupId,
                                name: name,
                                enabled: editing?.enabled ?? true,
                                nodeIds: finalNodes,
                                strategy: strategy,
                                outagePolicy: outagePolicy,
                                bindings: editing?.bindings ?? []
                            )
                        }
                    }
                }
            }
            .flxPad(20)
            .flxFrame(width: 460)
            .flxFillBg(palette.cardSurface)
            .preferredColorScheme(themeController.preference.preferredColorScheme)
            .flxOnAppear {
                if let g = editing {
                    name = g.name
                    selectedNodes = Set(g.nodeIds)
                    strategy = g.strategy
                    outagePolicy = g.outagePolicy
                } else {
                    name = ""
                    selectedNodes = Set(viewModel.wave3031.draftGroupNodeIds)
                    strategy = .fastest
                    outagePolicy = .strictHold
                }
            }
        }
    }
}

/// Static zero-struct `AnyView` helpers for Wave 31B custom outbound groups, StrictHold alerts,
/// multi-select pool bar, and Home concurrent exit capsule (keeps Swift metadata minimal).
enum Wave31NodeGroupViews {
    @MainActor
    static func customGroupsRows(
        viewModel: AppViewModel,
        palette: FlxCraftPalette,
        localeStore: GlobalLocaleStore
    ) -> [AnyView] {
        let groups = viewModel.wave3031.outboundGroups
        guard !groups.isEmpty else { return [] }
        let outageIds = Set(viewModel.strictHoldOutageGroups.map(\.groupId))

        var rows: [AnyView] = []
        rows.append(
            FlxHStack(spacing: 6) {
                flxText(localeStore.ui("w31.groups_title"), 11, .semibold, palette.textSecondary)
                flxText("\(groups.count)", 10.5, .medium, palette.textTertiary, .monospaced)
                    .ltrTechnicalField()
                Spacer()
                FlxBtn { viewModel.openGroupSheet() } label: {
                    flxIcon("plus", 10.5, .semibold, palette.textSecondary)
                        .flxFrame(width: 20, height: 20)
                }
                .flxHelp(localeStore.ui("w31.new_group"))
            }
            .flxPad(.horizontal, 8)
            .flxPad(.top, 4)
            .flxPad(.bottom, 2)
        )

        for group in groups {
            let isOutage = group.enabled && outageIds.contains(group.groupId)
            let subtitle: String = group.enabled
                ? "\(localeStore.ui("w31.strategy.\(group.strategy.rawValue)")) · \(localeStore.ui("w31.pool_lock_hint", params: ["count": "\(group.nodeIds.count)"]))"
                : localeStore.ui("w31.group_paused_hint")

            rows.append(
                FlxVStack(alignment: .leading, spacing: 5) {
                    FlxHStack(alignment: .center, spacing: 8) {
                        FlxBtn { viewModel.openGroupSheet(editing: group) } label: {
                            FlxVStack(alignment: .leading, spacing: 2) {
                                FlxHStack(spacing: 5) {
                                    CraftStatusDot(
                                        color: isOutage ? palette.statusAmber : (group.enabled ? palette.statusGreen : palette.textTertiary),
                                        size: 5.5
                                    )
                                    flxText(group.name, 12.5, .semibold, group.enabled ? palette.textPrimary : palette.textSecondary)
                                        .flxLineLimit(1)
                                }
                                flxText(subtitle, 10.5, .regular, palette.textTertiary)
                                    .flxLineLimit(1, trunc: .tail)
                            }
                            .flxFlexFrame(maxWidth: .infinity, alignment: .leading)
                            .flxShapeRect()
                        }

                        CraftToggleSwitch(
                            isOn: group.enabled,
                            activeColor: palette.accent,
                            palette: palette,
                            compact: true,
                            disabled: viewModel.wave3031.isMutatingGroup
                        ) { next in
                            Task { _ = await viewModel.toggleOutboundGroup(groupId: group.groupId, enabled: next) }
                        }
                    }

                    if isOutage {
                        FlxHStack(spacing: 6) {
                            flxText(localeStore.ui("w31.strict_hold_alert", params: ["name": group.name]), 10.5, .medium, palette.statusAmber)
                                .flxFixed(horizontal: false, vertical: true)
                            Spacer(minLength: 4)
                            CraftBorderedButton(
                                title: localeStore.ui("w31.switch_default_temp"),
                                height: 22,
                                horizontalPadding: 8,
                                palette: palette
                            ) {
                                Task { await viewModel.temporarilyFallbackGroupToDefault(groupId: group.groupId) }
                            }
                        }
                    }
                }
                .flxPad(flxEdge(9, 7))
                .craftBoxSurface(fill: palette.cardSurface, border: isOutage ? palette.statusAmber.opacity(0.45) : palette.hairline, radius: 8, lineWidth: 0.5)
                .contextMenu {
                    Button { viewModel.openGroupSheet(editing: group) } label: {
                        Label(localeStore.ui("w31.edit_group"), systemImage: "pencil")
                    }
                    Button(role: .destructive) {
                        Task { _ = await viewModel.deleteOutboundGroup(groupId: group.groupId) }
                    } label: {
                        Label(localeStore.ui("w31.group_delete"), systemImage: "trash")
                    }
                }
                .flxAny()
            )
        }
        rows.append(flxDivider(palette.hairline).flxPad(flxEdge(8, 6)))
        return rows
    }

    @MainActor
    static func multiSelectBar(
        viewModel: AppViewModel,
        palette: FlxCraftPalette,
        localeStore: GlobalLocaleStore
    ) -> AnyView {
        let count = viewModel.wave3031.selectedNodeIdsForPool.count
        guard count > 0 else { return AnyView(EmptyView()) }
        return FlxHStack(spacing: 6) {
            flxText(localeStore.ui("w31.pool_selected_bar", params: ["count": "\(count)"]), 11, .medium, palette.textPrimary)
                .flxLineLimit(1, trunc: .tail)
            Spacer(minLength: 4)
            CraftBorderedButton(title: localeStore.ui("w31.clear_pool"), height: 22, horizontalPadding: 7, palette: palette) {
                viewModel.wave3031.selectedNodeIdsForPool.removeAll()
            }
            CraftPrimaryButton(title: localeStore.ui("w31.create_from_pool"), height: 22, horizontalPadding: 8, fontSize: 11, palette: palette) {
                viewModel.openGroupSheet(preselectedNodes: Array(viewModel.wave3031.selectedNodeIdsForPool).sorted())
            }
        }
        .flxPad(flxEdge(10, 6))
        .craftBoxSurface(fill: palette.cardSurface, border: palette.cardBorder, radius: 8, lineWidth: 0.5)
        .flxPad(.horizontal, 10)
        .flxPad(.bottom, 6)
    }

    @MainActor
    static func strictHoldStageStrip(
        viewModel: AppViewModel,
        palette: FlxCraftPalette,
        localeStore: GlobalLocaleStore
    ) -> AnyView {
        guard let first = viewModel.strictHoldOutageGroups.first else { return AnyView(EmptyView()) }
        return FlxHStack(spacing: 8) {
            CraftStatusDot(color: palette.statusAmber, size: 6)
            flxText(localeStore.ui("w31.strict_hold_alert", params: ["name": first.name]), 12, .medium, palette.textPrimary)
                .flxLineLimit(2)
            Spacer(minLength: 6)
            CraftBorderedButton(title: localeStore.ui("w31.switch_default_temp"), height: 26, horizontalPadding: 10, palette: palette) {
                Task { await viewModel.temporarilyFallbackGroupToDefault(groupId: first.groupId) }
            }
        }
        .flxPad(.horizontal, 14)
        .flxFrame(height: 40)
        .craftElevatedCard(palette: palette, cornerRadius: 10)
    }

    @MainActor
    static func homeConcurrentCapsule(
        viewModel: AppViewModel,
        palette: FlxCraftPalette,
        localeStore: GlobalLocaleStore,
        isExpanded: Bool,
        onToggle: @escaping () -> Void
    ) -> AnyView {
        guard viewModel.shouldShowConcurrentExitCapsule else { return AnyView(EmptyView()) }
        let summary = viewModel.wave3031.activeExits
        var parts: [String] = []
        if summary.activeGroupCount > 0 {
            parts.append(localeStore.ui("w31.home_capsule_groups", params: ["count": "\(summary.activeGroupCount)"]))
        }
        if let firstCircle = summary.borrowedCircles.first {
            parts.append(localeStore.ui("w31.home_capsule_borrowed", params: ["name": firstCircle.displayName]))
            if summary.borrowedCircles.count > 1 {
                parts.append(localeStore.ui("w31.home_capsule_more", params: ["count": "\(summary.borrowedCircles.count)"]))
            }
        }
        let headline = parts.joined(separator: " · ")

        return FlxVStack(alignment: .leading, spacing: 6) {
            FlxBtn(action: onToggle) {
                FlxHStack(spacing: 6) {
                    CraftStatusDot(color: viewModel.strictHoldOutageGroups.isEmpty ? palette.statusGreen : palette.statusAmber, size: 5.5)
                    flxText(headline, 11.5, .medium, palette.textPrimary)
                        .flxLineLimit(1, trunc: .tail)
                    Spacer(minLength: 4)
                    flxIcon(isExpanded ? "chevron.down" : "chevron.right", 9, .semibold, palette.textTertiary)
                }
                .flxPad(.horizontal, 10)
                .flxFrame(height: 26)
                .craftCapsuleSurface(fill: palette.inputFill, border: palette.hairline, lineWidth: 0.5)
            }

            if isExpanded {
                FlxVStack(alignment: .leading, spacing: 4) {
                    flxVList(alignment: .leading, spacing: 3, summary.activeGroups.map { g in
                        FlxHStack(spacing: 6) {
                            CraftStatusDot(color: g.healthyCount > 0 ? palette.statusGreen : palette.statusAmber, size: 5)
                            flxText(g.name, 11.5, .medium, palette.textPrimary)
                            flxText("\(localeStore.ui("w31.strategy.\(g.strategy.rawValue)")) · \(g.healthyCount)/\(g.poolSize)", 10.5, .regular, palette.textTertiary, .monospaced)
                                .ltrTechnicalField()
                            Spacer()
                        }
                    })
                    flxVList(alignment: .leading, spacing: 3, summary.borrowedCircles.map { c in
                        FlxHStack(spacing: 6) {
                            flxIcon("person.2", 10, .regular, palette.textSecondary)
                            flxText(localeStore.ui("w31.home_capsule_borrowed", params: ["name": c.displayName]), 11, .regular, palette.textSecondary)
                            Spacer()
                        }
                    })
                }
                .flxPad(flxEdge(10, 7))
                .craftBoxSurface(fill: palette.inputFill, border: palette.hairline, radius: 8, lineWidth: 0.5)
            }
        }
    }
}
