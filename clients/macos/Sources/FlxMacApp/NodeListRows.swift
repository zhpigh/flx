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
            flxHList(alignment: .center, spacing: 9, [
                flxIcon("bolt", 12, .medium, isSelected ? palette.textPrimary : palette.textSecondary)
                    .flxFrame(width: 18, alignment: .center),
                flxVList(alignment: .leading, spacing: 2, [
                    flxHList(spacing: 5, [
                        flxText(localeStore.ui("nodes.auto_select_title"), 13, isSelected ? .semibold : .medium, palette.textPrimary).flxLineLimit(1),
                        flxText(localeStore.ui("nodes.auto_select_badge"), 9.5, .medium, palette.textSecondary)
                            .flxPad(.horizontal, 5).flxFrame(height: 15).craftCapsuleBg(palette.badgeFill).flxLineLimit(1)
                    ]),
                    flxHList(spacing: 5, subItems)
                ]),
                flxSpacer(4),
                isTestingLatency
                    ? flxText(localeStore.ui("action.testing"), 11, .regular, palette.textSecondary)
                        .flxLineLimit(1).flxFixed(horizontal: true, vertical: false)
                    : flxNumericText(
                        latencyText(for: latencyDisplay, localeStore: localeStore),
                        11.5, .regular,
                        craftLatencyColor(for: latencyDisplay, palette: palette)
                    ).ltrTechnicalField()
            ])
            .flxPad(flxEdge(9, 8))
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
        .contextMenu {
            Button(action: onSelect) { Label(localeStore.ui("nodes.auto_select_title"), systemImage: "bolt") }.flxDisabled(isSelected)
            Button(action: onSpeedTest) { Label(localeStore.ui("nodes.ctx_test_auto"), systemImage: "gauge.with.needle") }
        }.flxAny()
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
        var labelStack: [AnyView] = [flxHList(alignment: .center, spacing: 5, titleItems)]
        if !subItems.isEmpty { labelStack.append(flxHList(spacing: 5, subItems)) }

        var outer: [AnyView] = [
            _flxPlainBtn(flxHList(alignment: .center, spacing: 9, [
                iconPart,
                flxVList(alignment: .leading, spacing: 3, labelStack),
                flxSpacer(4),
                isTestingLatency
                    ? flxText(localeStore.ui("action.testing"), 11, .regular, palette.textSecondary)
                        .flxLineLimit(1).flxFixed(horizontal: true, vertical: false)
                    : flxNumericText(
                        latencyText(for: latencyDisplay, localeStore: localeStore),
                        11.5, .regular,
                        craftLatencyColor(for: latencyDisplay, palette: palette)
                    ).ltrTechnicalField()
            ]).flxShapeRect()) {
                if NSEvent.modifierFlags.contains(.command) { onToggleMultiSelect() } else { onSelect() }
            }
        ]
        if isHovered || isMenuHovered {
            outer.append(Menu { nodeMenuItems } label: {
                flxIcon("ellipsis", 11, .medium, isMenuHovered ? palette.textPrimary : palette.textSecondary)
                    .flxFrame(width: 20, height: 20).craftBg(isMenuHovered ? palette.rowSelectedFill : .clear, radius: 5)
            }.flxBorderlessMenu(hiddenIndicator: true).flxFixed(horizontal: true, vertical: true).flxHover { isMenuHovered = $0 })
        }
        return flxHList(alignment: .center, spacing: 6, outer)
            .flxPad(flxEdge(9, 7))
            .craftBg(isMultiSelected || isSelected ? palette.rowSelectedFill : (isHovered ? palette.rowHoverFill : .clear), radius: 8)
            .flxShapeRR(8).flxHover { isHovered = $0 }.contextMenu { nodeMenuItems }.flxAny()
    }

    @ViewBuilder
    private var nodeMenuItems: some View {
        Button(action: onSetDefault) {
            Label(localeStore.ui("nodes.ctx_set_default"), systemImage: "checkmark.circle")
        }
        .flxDisabled(isDefaultExit)

        Button(action: onTestLatency) {
            Label(localeStore.ui("nodes.ctx_test"), systemImage: "gauge.with.needle")
        }

        Button(action: onInspect) {
            Label(localeStore.ui("nodes.ctx_node_rules"), systemImage: "slider.horizontal.3")
        }

        Menu {
            ForEach(customGroups) { grp in
                Button { onAddToGroup(grp) } label: {
                    if grp.nodeIds.contains(node.name) {
                        Label(grp.name, systemImage: "checkmark")
                    } else {
                        Text(grp.name)
                    }
                }
            }
            if !customGroups.isEmpty { Divider() }
            Button(action: onCreateGroupWithNode) {
                Label(localeStore.ui("w31.new_group"), systemImage: "plus")
            }
        } label: {
            Label(localeStore.ui("w31.add_to_group"), systemImage: "rectangle.3.group")
        }

        Divider()

        Button(role: .destructive, action: onDelete) {
            Label(localeStore.ui("nodes.ctx_delete"), systemImage: "trash")
        }
    }

    @inline(never)
    private func compactPill(_ text: String, accent: Bool) -> AnyView {
        flxText(text, 9.5, .medium, accent ? palette.accent : palette.textSecondary)
            .flxPad(.horizontal, 5)
            .flxFrame(height: 15)
            .craftCapsuleBg(palette.badgeFill)
            .flxLineLimit(1)
    }
}
