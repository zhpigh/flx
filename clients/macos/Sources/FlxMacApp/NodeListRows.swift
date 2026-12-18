// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// Pinned top "Auto Select" row in `NodeListSectionView`:
/// Clean borderless monochrome linear icon matching node list rows, humanized region subtitle,
/// and honest tabular latency readout (never green `0 ms`).
struct AutoSelectNodeRow: View {
    let isSelected: Bool
    let isActiveConnected: Bool
    var isTestingLatency: Bool = false
    let subtitle: String
    let latencyDisplay: NodeLatencyDisplay
    let palette: FlxCraftPalette
    @ObservedObject var localeStore: GlobalLocaleStore
    let onSelect: () -> Void
    let onSpeedTest: () -> Void

    @State private var isHovered: Bool = false

    var body: AnyView {
        let subItems: [AnyView] = [
            flxText(subtitle, 11, .regular, palette.textSecondary).flxLineLimit(1, trunc: .tail)
        ]

        return _flxPlainBtn(
            flxHL(9, [
                flxIcon("bolt", 12, .medium, isSelected ? palette.textPrimary : palette.textSecondary)
                    .flxFrame(width: 18, alignment: .center),
                flxVL(2, [
                    flxHList(spacing: 5, [
                        flxText(localeStore.ui("nodes.auto_select_title"), 13, isSelected ? .semibold : .medium, palette.textPrimary).flxLineLimit(1),
                        flxUi(localeStore, "nodes.auto_select_badge", 9.5, .medium, palette.textSecondary)
                            .flxPadH(5).flxFrame(height: 15).craftCapsuleBg(palette.badgeFill).flxLineLimit(1)
                    ]),
                    flxHList(spacing: 5, subItems)
                ]),
                flxSpacer(4),
                isTestingLatency
                    ? flxUi(localeStore, "action.testing", 11, .regular, palette.textSecondary)
                        .flxLineLimit(1).flxNoWrap()
                    : flxNumericText(
                        latencyText(for: latencyDisplay, localeStore: localeStore),
                        11.5, .regular,
                        craftLatencyColor(for: latencyDisplay, palette: palette)
                    ).ltrTechnicalField()
            ])
            .flxPad(9, 8)
            .craftBoxSurface(
                fill: isSelected ? palette.rowSelectedFill : (isHovered ? palette.rowHoverFill : .clear),
                border: isSelected ? palette.cardBorder : .clear,
                radius: 8,
                lineWidth: 0.5
            )
            .flxShapeRR(8),
            action: onSelect
        )
        .flxHover { isHovered = $0 }
        .flxContextMenu([
            .item(localeStore.ui("nodes.auto_select_title"), icon: "bolt", disabled: isSelected, action: onSelect),
            .item(localeStore.ui("nodes.ctx_test_auto"), icon: "gauge.with.needle", action: onSpeedTest)
        ])
    }
}

/// Clean node row:
/// - Unboxed signal bars matching Auto Select linear rhythm
/// - Clean humanized node name (raw protocol stays in right Node Details pane)
/// - Tabular sans-serif latency (neutral gray `—` when untested, restrained tone on timeout)
struct MasterNodeRow: View {
    let node: OutboundNode
    let isSelected: Bool
    var isMultiSelected: Bool = false
    let isDefaultExit: Bool
    let isActiveConnected: Bool
    var isTestingLatency: Bool = false
    let overridePolicy: NodeOverridePolicy
    let exclusiveRuleCount: Int
    let latencyDisplay: NodeLatencyDisplay
    var customGroups: [OutboundGroupView] = []
    let palette: FlxCraftPalette
    @ObservedObject var localeStore: GlobalLocaleStore
    let onSelect: () -> Void
    var onToggleMultiSelect: () -> Void = {}
    var onAddToGroup: (OutboundGroupView) -> Void = { _ in }
    var onCreateGroupWithNode: () -> Void = {}
    let onSetDefault: () -> Void
    let onTestLatency: () -> Void
    let onInspect: () -> Void
    let onDelete: () -> Void

    @State private var isHovered: Bool = false
    @State private var isMenuHovered: Bool = false

    var body: AnyView {
        let isTimedOut = (latencyDisplay == .timeout)
        let iconPart: AnyView = isMultiSelected
            ? flxZList([
                flxRR(5).fill(palette.accent).flxFrame(width: 18, height: 18),
                flxIcon("checkmark", 9.5, .bold, palette.textOnAccent)
            ])
            : SignalStrengthBars(display: latencyDisplay, palette: palette, compact: true)
                .flxFrame(width: 18, alignment: .center)

        var subItems: [AnyView] = []
        if overridePolicy != .followGlobal {
            subItems.append(compactPill(localeStore.ui(overridePolicy == .forceGlobal ? "inspector.override_badge_global" : "inspector.override_badge_rule_only"), accent: false))
        }
        if exclusiveRuleCount > 0 {
            subItems.append(compactPill(localeStore.ui("nodes.exclusive_badge", params: ["count": "\(exclusiveRuleCount)"]), accent: true))
        }

        let nameColor: Color = isTimedOut && !isSelected ? palette.textSecondary : palette.textPrimary
        var titleItems: [AnyView] = []
        if isActiveConnected { titleItems.append(CraftStatusDot(color: palette.statusGreen, size: 5.5)) }
        titleItems.append(
            flxText(
                NodeDisplayFormatter.humanizedNodeLabel(for: node, localeStore: localeStore),
                13, isSelected ? .semibold : .medium, nameColor
            ).flxLineLimit(1, trunc: .tail)
        )
        var labelStack: [AnyView] = [flxHL(5, titleItems)]
        if !subItems.isEmpty { labelStack.append(flxHList(spacing: 5, subItems)) }

        var outer: [AnyView] = [
            _flxPlainBtn(flxHL(9, [
                iconPart,
                flxVL(3, labelStack),
                flxSpacer(4),
                isTestingLatency
                    ? flxUi(localeStore, "action.testing", 11, .regular, palette.textSecondary)
                        .flxLineLimit(1).flxNoWrap()
                    : flxNumericText(
                        latencyText(for: latencyDisplay, localeStore: localeStore),
                        11.5, .regular,
                        craftLatencyColor(for: latencyDisplay, palette: palette)
                    ).ltrTechnicalField()
            ]).flxShapeRect()) {
                if NSEvent.modifierFlags.contains(.command) { onToggleMultiSelect() } else { onSelect() }
            }
        ]
        let menuItems = buildNodeMenuItems()
        if isHovered || isMenuHovered {
            outer.append(flxMenu(menuItems, label: flxIcon("ellipsis", 11, .medium, isMenuHovered ? palette.textPrimary : palette.textSecondary)
                .flxFrame(width: 20, height: 20).craftBg(isMenuHovered ? palette.rowSelectedFill : .clear, radius: 5), fixed: true)
                .flxHover { isMenuHovered = $0 })
        }
        return flxHL(6, outer)
            .flxPad(9, 7)
            .craftBg(isMultiSelected || isSelected ? palette.rowSelectedFill : (isHovered ? palette.rowHoverFill : .clear), radius: 8)
            .flxShapeRR(8).flxHover { isHovered = $0 }.flxContextMenu(menuItems)
    }

    private func buildNodeMenuItems() -> [FlxMenuItem] {
        var grpItems: [FlxMenuItem] = customGroups.map { grp in
            .item(grp.name, icon: grp.nodeIds.contains(node.name) ? "checkmark" : nil) { onAddToGroup(grp) }
        }
        if !customGroups.isEmpty { grpItems.append(.divider) }
        grpItems.append(.item(localeStore.ui("w31.new_group"), icon: "plus", action: onCreateGroupWithNode))
        return [
            .item(localeStore.ui("nodes.ctx_set_default"), icon: "checkmark.circle", disabled: isDefaultExit, action: onSetDefault),
            .item(localeStore.ui("nodes.ctx_test"), icon: "gauge.with.needle", action: onTestLatency),
            .item(localeStore.ui("nodes.ctx_node_rules"), icon: "slider.horizontal.3", action: onInspect),
            .sub(localeStore.ui("w31.add_to_group"), icon: "rectangle.3.group", grpItems),
            .divider,
            .item(localeStore.ui("nodes.ctx_delete"), icon: "trash", destructive: true, action: onDelete)
        ]
    }

    @inline(never)
    private func compactPill(_ text: String, accent: Bool) -> AnyView {
        flxText(text, 9.5, .medium, accent ? palette.accent : palette.textSecondary)
            .flxPadH(5)
            .flxFrame(height: 15)
            .craftCapsuleBg(palette.badgeFill)
            .flxLineLimit(1)
    }
}
