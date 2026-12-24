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
            flxH4(6, palette.u(localeStore, _Uk.w31_groups_title, _fs(22, 2, 22)), palette.m("\(groups.count)", _fs(21, 1, 23, 4)), flxSpacer(), _flxPlainBtn(palette.ic("plus", _fs(21, 2, 22)).flxFrame(width: 20, height: 20)) { viewModel.openGroupSheet() }
                    .flxHelp(localeStore.ui(_Uk.w31_new_group))).flxPadH(8).flxPad(.top, 4).flxPad(.bottom, 2)
        ]
        for group in groups {
            let isOutage = group.enabled && outageIds.contains(group.groupId)
            let subtitle: String = group.enabled
                ? "\(localeStore.ui("w31.strategy.\(group.strategy.rawValue)")) · \(localeStore.ui(_Uk.w31_pool_lock_hint, "count", "\(group.nodeIds.count)"))"
                : localeStore.ui(_Uk.w31_group_paused_hint)
            var items: [AnyView] = [
                flxH2(8, _flxPlainBtn(flxV2(2, flxH2(5, CraftStatusDot(color: isOutage ? palette.statusAmber : (group.enabled ? palette.statusGreen : palette.textTertiary), size: 5.5), flxText(group.name, 12.5, .semibold, group.enabled ? palette.textPrimary : palette.textSecondary).flxLineLimit(1)), palette.t(subtitle, _fs(21, 0, 23)).flxLineLimit(1, trunc: .tail)).flxFillWLead().flxShapeRect()) { viewModel.openGroupSheet(editing: group) }, CraftToggleSwitch(isOn: group.enabled, activeColor: palette.accent, palette: palette, compact: true, disabled: viewModel.wave3031.isMutatingGroup) { next in
                        flxTask { _ = await viewModel.toggleOutboundGroup(groupId: group.groupId, enabled: next) }
                    })
            ]
            if isOutage {
                items.append(flxH3(6, palette.t(localeStore.ui(_Uk.w31_strict_hold_alert, "name", group.name), _fs(21, 1, 29, 2)), flxSpacer(4), palette.ubt(localeStore, _Uk.w31_switch_default_temp, nil, _bf(22, 8, 24, false, false)) { await viewModel.temporarilyFallbackGroupToDefault(groupId: group.groupId) }))
            }
            rows.append(flxVL(5, items)
                .flxPad(9, 7)
                .craftBoxSurface(fill: palette.cardSurface, border: isOutage ? palette.statusAmber.opacity(0.45) : palette.hairline, radius: 8, lineWidth: 0.5)
                .flxContextMenu([
                    .item(localeStore.ui(_Uk.w31_edit_group), icon: "pencil") { viewModel.openGroupSheet(editing: group) },
                    .item(localeStore.ui(_Uk.w31_group_delete), icon: "trash", destructive: true) { flxTask { _ = await viewModel.deleteOutboundGroup(groupId: group.groupId) } }
                ]))
        }
        rows.append(palette.div().flxPad(8, 6))
        return rows
    }

    @MainActor @inline(never)
    static func multiSelectBar(viewModel: AppViewModel, palette: FlxCraftPalette, localeStore: GlobalLocaleStore) -> AnyView {
        let count = viewModel.wave3031.selectedNodeIdsForPool.count
        guard count > 0 else { return AnyView(EmptyView()) }
        return flxH4(6, palette.t(localeStore.ui(_Uk.w31_pool_selected_bar, "count", "\(count)"), _fs(22, 1, 21)).flxLineLimit(1, trunc: .tail), flxSpacer(4), palette.ub(localeStore, _Uk.w31_clear_pool, nil, _bf(22, 7, 24, false, false)) { viewModel.wave3031.selectedNodeIdsForPool.removeAll() }, palette.upb(localeStore, _Uk.w31_create_from_pool, nil, _bf(22, 8, 22, false, false)) {
                viewModel.openGroupSheet(preselectedNodes: flxSortStrings(Array(viewModel.wave3031.selectedNodeIdsForPool)))
            }).flxPad(10, 6).flxBox(palette, 3, 5, 8).flxPadH(10).flxPad(.bottom, 6)
    }

    @MainActor @inline(never)
    static func strictHoldStageStrip(viewModel: AppViewModel, palette: FlxCraftPalette, localeStore: GlobalLocaleStore) -> AnyView {
        guard let first = viewModel.strictHoldOutageGroups.first else { return AnyView(EmptyView()) }
        return flxH4(8, palette.dot(29), palette.t(localeStore.ui(_Uk.w31_strict_hold_alert, "name", first.name), _fs(24, 1, 21)).flxLineLimit(2), flxSpacer(6), palette.ubt(localeStore, _Uk.w31_switch_default_temp, nil, _bf(26, 10, 24, false, false)) { await viewModel.temporarilyFallbackGroupToDefault(groupId: first.groupId) }).flxPadH(14).flxFrame(height: 40).craftElevatedCard(palette: palette, cornerRadius: 10)
    }

    @MainActor @inline(never)
    static func homeConcurrentCapsule(viewModel: AppViewModel, palette: FlxCraftPalette, localeStore: GlobalLocaleStore, isExpanded: Bool, onToggle: @escaping () -> Void) -> AnyView {
        guard viewModel.shouldShowConcurrentExitCapsule else { return AnyView(EmptyView()) }
        let summary = viewModel.wave3031.activeExits
        var parts: [String] = []
        if summary.activeGroupCount > 0 { parts.append(localeStore.ui(_Uk.w31_home_capsule_groups, "count", "\(summary.activeGroupCount)")) }
        if let firstCircle = summary.borrowedCircles.first {
            parts.append(localeStore.ui(_Uk.w31_home_capsule_borrowed, "name", firstCircle.displayName))
            if summary.borrowedCircles.count > 1 { parts.append(localeStore.ui(_Uk.w31_home_capsule_more, "count", "\(summary.borrowedCircles.count)")) }
        }
        var items: [AnyView] = [
            _flxPlainBtn(flxH4(6, CraftStatusDot(color: viewModel.strictHoldOutageGroups.isEmpty ? palette.statusGreen : palette.statusAmber, size: 5.5), palette.t(parts.joined(separator: " · "), _fs(23, 1, 21)).flxLineLimit(1, trunc: .tail), flxSpacer(4), palette.ic(isExpanded ? "chevron.down" : "chevron.right", _fs(18, 2, 23))).flxPadH(10).flxFrame(height: 26).craftCapsuleSurface(fill: palette.inputFill, border: palette.hairline, lineWidth: 0.5), action: onToggle)
        ]
        if isExpanded {
            items.append(flxV2(4, flxVL(3, summary.activeGroups.map { g in
                    flxH4(6, CraftStatusDot(color: g.healthyCount > 0 ? palette.statusGreen : palette.statusAmber, size: 5), palette.t(g.name, _fs(23, 1, 21)), palette.m("\(localeStore.ui("w31.strategy.\(g.strategy.rawValue)")) · \(g.healthyCount)/\(g.poolSize)", _fs(21, 0, 23, 4)), flxSpacer())
                }), flxVL(3, summary.borrowedCircles.map { c in
                    flxH3(6, palette.ic("person.2", _fs(20, 0, 22)), palette.t(localeStore.ui(_Uk.w31_home_capsule_borrowed, "name", c.displayName), _fs(22, 0, 22)), flxSpacer())
                })).flxPad(10, 7).flxBox(palette, 9, 6, 8))
        }
        return flxVL(6, items)
    }
}
