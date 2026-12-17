// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Static zero-struct `AnyView` helpers for Wave 31B custom outbound groups, StrictHold alerts,
/// multi-select pool bar, and Home concurrent exit capsule.
enum Wave31NodeGroupViews {
    @MainActor @inline(never)
    static func customGroupsRows(viewModel: AppViewModel, palette: FlxCraftPalette, localeStore: GlobalLocaleStore) -> [AnyView] {
        let groups = viewModel.wave3031.outboundGroups
        guard !groups.isEmpty else { return [] }
        let outageIds = Set(viewModel.strictHoldOutageGroups.map(\.groupId))
        var rows: [AnyView] = [
            flxHList(spacing: 6, [
                flxText(localeStore.ui("w31.groups_title"), 11, .semibold, palette.textSecondary),
                flxText("\(groups.count)", 10.5, .medium, palette.textTertiary, .monospaced).ltrTechnicalField(),
                flxSpacer(),
                _flxPlainBtn(flxIcon("plus", 10.5, .semibold, palette.textSecondary).flxFrame(width: 20, height: 20)) { viewModel.openGroupSheet() }
                    .flxHelp(localeStore.ui("w31.new_group"))
            ]).flxPad(.horizontal, 8).flxPad(.top, 4).flxPad(.bottom, 2)
        ]
        for group in groups {
            let isOutage = group.enabled && outageIds.contains(group.groupId)
            let subtitle: String = group.enabled
                ? "\(localeStore.ui("w31.strategy.\(group.strategy.rawValue)")) · \(localeStore.ui("w31.pool_lock_hint", params: ["count": "\(group.nodeIds.count)"]))"
                : localeStore.ui("w31.group_paused_hint")
            var items: [AnyView] = [
                flxHList(alignment: .center, spacing: 8, [
                    _flxPlainBtn(flxVList(alignment: .leading, spacing: 2, [
                        flxHList(spacing: 5, [
                            CraftStatusDot(color: isOutage ? palette.statusAmber : (group.enabled ? palette.statusGreen : palette.textTertiary), size: 5.5),
                            flxText(group.name, 12.5, .semibold, group.enabled ? palette.textPrimary : palette.textSecondary).flxLineLimit(1)
                        ]),
                        flxText(subtitle, 10.5, .regular, palette.textTertiary).flxLineLimit(1, trunc: .tail)
                    ]).flxFlexFrame(maxWidth: .infinity, alignment: .leading).flxShapeRect()) { viewModel.openGroupSheet(editing: group) },
                    CraftToggleSwitch(isOn: group.enabled, activeColor: palette.accent, palette: palette, compact: true, disabled: viewModel.wave3031.isMutatingGroup) { next in
                        flxTask { _ = await viewModel.toggleOutboundGroup(groupId: group.groupId, enabled: next) }
                    }
                ])
            ]
            if isOutage {
                items.append(flxHList(spacing: 6, [
                    flxText(localeStore.ui("w31.strict_hold_alert", params: ["name": group.name]), 10.5, .medium, palette.statusAmber).flxFixed(horizontal: false, vertical: true),
                    flxSpacer(4),
                    CraftBorderedButton(title: localeStore.ui("w31.switch_default_temp"), height: 22, horizontalPadding: 8, palette: palette) {
                        flxTask { await viewModel.temporarilyFallbackGroupToDefault(groupId: group.groupId) }
                    }
                ]))
            }
            rows.append(flxVList(alignment: .leading, spacing: 5, items)
                .flxPad(flxEdge(9, 7))
                .craftBoxSurface(fill: palette.cardSurface, border: isOutage ? palette.statusAmber.opacity(0.45) : palette.hairline, radius: 8, lineWidth: 0.5)
                .contextMenu {
                    Button { viewModel.openGroupSheet(editing: group) } label: { Label(localeStore.ui("w31.edit_group"), systemImage: "pencil") }
                    Button(role: .destructive) { flxTask { _ = await viewModel.deleteOutboundGroup(groupId: group.groupId) } } label: { Label(localeStore.ui("w31.group_delete"), systemImage: "trash") }
                }.flxAny())
        }
        rows.append(flxDivider(palette.hairline).flxPad(flxEdge(8, 6)))
        return rows
    }

    @MainActor @inline(never)
    static func multiSelectBar(viewModel: AppViewModel, palette: FlxCraftPalette, localeStore: GlobalLocaleStore) -> AnyView {
        let count = viewModel.wave3031.selectedNodeIdsForPool.count
        guard count > 0 else { return AnyView(EmptyView()) }
        return flxHList(spacing: 6, [
            flxText(localeStore.ui("w31.pool_selected_bar", params: ["count": "\(count)"]), 11, .medium, palette.textPrimary).flxLineLimit(1, trunc: .tail),
            flxSpacer(4),
            CraftBorderedButton(title: localeStore.ui("w31.clear_pool"), height: 22, horizontalPadding: 7, palette: palette) { viewModel.wave3031.selectedNodeIdsForPool.removeAll() },
            CraftPrimaryButton(title: localeStore.ui("w31.create_from_pool"), height: 22, horizontalPadding: 8, fontSize: 11, palette: palette) {
                viewModel.openGroupSheet(preselectedNodes: flxSortStrings(Array(viewModel.wave3031.selectedNodeIdsForPool)))
            }
        ]).flxPad(flxEdge(10, 6)).craftBoxSurface(fill: palette.cardSurface, border: palette.cardBorder, radius: 8, lineWidth: 0.5).flxPad(.horizontal, 10).flxPad(.bottom, 6)
    }

    @MainActor @inline(never)
    static func strictHoldStageStrip(viewModel: AppViewModel, palette: FlxCraftPalette, localeStore: GlobalLocaleStore) -> AnyView {
        guard let first = viewModel.strictHoldOutageGroups.first else { return AnyView(EmptyView()) }
        return flxHList(spacing: 8, [
            CraftStatusDot(color: palette.statusAmber, size: 6),
            flxText(localeStore.ui("w31.strict_hold_alert", params: ["name": first.name]), 12, .medium, palette.textPrimary).flxLineLimit(2),
            flxSpacer(6),
            CraftBorderedButton(title: localeStore.ui("w31.switch_default_temp"), height: 26, horizontalPadding: 10, palette: palette) {
                flxTask { await viewModel.temporarilyFallbackGroupToDefault(groupId: first.groupId) }
            }
        ]).flxPad(.horizontal, 14).flxFrame(height: 40).craftElevatedCard(palette: palette, cornerRadius: 10)
    }

    @MainActor @inline(never)
    static func homeConcurrentCapsule(viewModel: AppViewModel, palette: FlxCraftPalette, localeStore: GlobalLocaleStore, isExpanded: Bool, onToggle: @escaping () -> Void) -> AnyView {
        guard viewModel.shouldShowConcurrentExitCapsule else { return AnyView(EmptyView()) }
        let summary = viewModel.wave3031.activeExits
        var parts: [String] = []
        if summary.activeGroupCount > 0 { parts.append(localeStore.ui("w31.home_capsule_groups", params: ["count": "\(summary.activeGroupCount)"])) }
        if let firstCircle = summary.borrowedCircles.first {
            parts.append(localeStore.ui("w31.home_capsule_borrowed", params: ["name": firstCircle.displayName]))
            if summary.borrowedCircles.count > 1 { parts.append(localeStore.ui("w31.home_capsule_more", params: ["count": "\(summary.borrowedCircles.count)"])) }
        }
        var items: [AnyView] = [
            _flxPlainBtn(flxHList(spacing: 6, [
                CraftStatusDot(color: viewModel.strictHoldOutageGroups.isEmpty ? palette.statusGreen : palette.statusAmber, size: 5.5),
                flxText(parts.joined(separator: " · "), 11.5, .medium, palette.textPrimary).flxLineLimit(1, trunc: .tail),
                flxSpacer(4),
                flxIcon(isExpanded ? "chevron.down" : "chevron.right", 9, .semibold, palette.textTertiary)
            ]).flxPad(.horizontal, 10).flxFrame(height: 26).craftCapsuleSurface(fill: palette.inputFill, border: palette.hairline, lineWidth: 0.5), action: onToggle)
        ]
        if isExpanded {
            items.append(flxVList(alignment: .leading, spacing: 4, [
                flxVList(alignment: .leading, spacing: 3, summary.activeGroups.map { g in
                    flxHList(spacing: 6, [
                        CraftStatusDot(color: g.healthyCount > 0 ? palette.statusGreen : palette.statusAmber, size: 5),
                        flxText(g.name, 11.5, .medium, palette.textPrimary),
                        flxText("\(localeStore.ui("w31.strategy.\(g.strategy.rawValue)")) · \(g.healthyCount)/\(g.poolSize)", 10.5, .regular, palette.textTertiary, .monospaced).ltrTechnicalField(),
                        flxSpacer()
                    ])
                }),
                flxVList(alignment: .leading, spacing: 3, summary.borrowedCircles.map { c in
                    flxHList(spacing: 6, [
                        flxIcon("person.2", 10, .regular, palette.textSecondary),
                        flxText(localeStore.ui("w31.home_capsule_borrowed", params: ["name": c.displayName]), 11, .regular, palette.textSecondary),
                        flxSpacer()
                    ])
                })
            ]).flxPad(flxEdge(10, 7)).craftBoxSurface(fill: palette.inputFill, border: palette.hairline, radius: 8, lineWidth: 0.5))
        }
        return flxVList(alignment: .leading, spacing: 6, items)
    }
}
