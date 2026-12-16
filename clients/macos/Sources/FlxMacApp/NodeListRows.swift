// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// Pinned top "Auto Select (Fastest)" row in `NodeListSectionView`:
/// Always skips informational placeholder nodes and `.ruleOnly` nodes, displaying
/// the currently selected fastest healthy node and its live RTT.
struct AutoSelectNodeRow: View {
    let isSelected: Bool
    let isActiveConnected: Bool
    let subtitle: String
    let latencyDisplay: NodeLatencyDisplay
    let palette: FlxCraftPalette
    let localeStore: GlobalLocaleStore
    let onSelect: () -> Void
    let onSpeedTest: () -> Void

    @State private var isHovered: Bool = false

    var body: AnyView {
        FlxBtn(action: onSelect) {
            FlxHStack(alignment: .center, spacing: 10) {
                FlxZStack {
                    flxRR(7)
                        .fill(isSelected ? palette.accent.opacity(palette.isDark ? 0.16 : 0.10) : palette.cardSurface)
                        .flxFrame(width: 26, height: 26)
                        .overlay {
                            flxRR(7)
                                .strokeBorder(
                                    isSelected ? palette.accent.opacity(0.40) : palette.cardBorder,
                                    lineWidth: 0.5
                                )
                        }
                    flxIcon("bolt.fill", 11.5, .medium, isSelected ? palette.accent : palette.textSecondary)
                }

                FlxVStack(alignment: .leading, spacing: 2) {
                    FlxHStack(spacing: 5) {
                        flxText(localeStore.ui("nodes.auto_select_title"), 13, isSelected ? .semibold : .medium, palette.textPrimary)
                            .flxLineLimit(1)

                        flxText(localeStore.ui("nodes.auto_select_badge"), 9.5, .medium, isSelected ? palette.accent : palette.textSecondary)
                            .flxPad(.horizontal, 5)
                            .flxFrame(height: 15)
                            .craftCapsuleBg(palette.badgeFill)
                            .flxLineLimit(1)
                    }

                    FlxHStack(spacing: 5) {
                        if isActiveConnected {
                            CraftStatusDot(color: palette.statusGreen, size: 5.5)
                        }
                        flxText(subtitle, 10.5, .regular, palette.textSecondary)
                            .flxLineLimit(1, trunc: .tail)
                    }
                }

                Spacer(minLength: 4)

                flxText(latencyText(for: latencyDisplay, localeStore: localeStore), 11.5, .regular, craftLatencyColor(for: latencyDisplay, palette: palette), .monospaced)
                    .ltrTechnicalField()
            }
            .flxPad(flxEdge(9, 8))
            .craftBoxSurface(
                fill: isSelected ? palette.rowSelectedFill : (isHovered ? palette.rowHoverFill : .clear),
                border: isSelected ? palette.accent.opacity(0.28) : .clear,
                radius: 8,
                lineWidth: 0.5
            )
            .flxShapeRR(8)
        }
        .flxHover { isHovered = $0 }
        .contextMenu {
            Button(action: onSelect) {
                Label(localeStore.ui("nodes.auto_select_title"), systemImage: "bolt.fill")
            }
            .flxDisabled(isSelected)

            Button(action: onSpeedTest) {
                Label(localeStore.ui("nodes.ctx_test_auto"), systemImage: "gauge.with.needle")
            }
        }
        .flxAny()
    }
}

/// Clean dual-line node row:
/// - Line 1: concise node name; Line 2: faint uppercase protocol (`VLESS` / `HY2` / `ANYTLS`) + policy/exclusive badges
/// - Right: crisp monospaced colored latency (`28 ms`) + hover `···` menu (zero exposed trash buttons)
/// - Right-click `.contextMenu` provides direct `Node Exclusive Rules...` entry
struct MasterNodeRow: View {
    let node: OutboundNode
    let isSelected: Bool
    var isMultiSelected: Bool = false
    let isDefaultExit: Bool
    let isActiveConnected: Bool
    let overridePolicy: NodeOverridePolicy
    let exclusiveRuleCount: Int
    let latencyDisplay: NodeLatencyDisplay
    var customGroups: [OutboundGroupView] = []
    let palette: FlxCraftPalette
    let localeStore: GlobalLocaleStore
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
        FlxHStack(alignment: .center, spacing: 6) {
            FlxBtn {
                if NSEvent.modifierFlags.contains(.command) {
                    onToggleMultiSelect()
                } else {
                    onSelect()
                }
            } label: {
                FlxHStack(alignment: .center, spacing: 10) {
                    if isMultiSelected {
                        FlxZStack {
                            flxRR(7).fill(palette.accent).flxFrame(width: 26, height: 26)
                            flxIcon("checkmark", 11, .bold, palette.textOnAccent)
                        }
                    } else {
                        SignalStrengthBars(display: latencyDisplay, palette: palette, compact: true)
                            .flxFrame(width: 26, height: 26)
                            .craftBoxSurface(fill: palette.cardSurface, border: palette.cardBorder, radius: 7)
                    }

                    FlxVStack(alignment: .leading, spacing: 2) {
                        flxText(node.name, 13, isSelected ? .semibold : .medium, palette.textPrimary)
                            .flxLineLimit(1)

                        FlxHStack(spacing: 5) {
                            if isActiveConnected {
                                CraftStatusDot(color: palette.statusGreen, size: 5.5)
                            }
                            flxText(node.protocolShortBadge, 10.5, .regular, palette.textTertiary.opacity(palette.isDark ? 0.70 : 0.74), .monospaced)
                                .flxLineLimit(1)
                                .ltrTechnicalField()

                            if overridePolicy != .followGlobal {
                                compactPill(
                                    localeStore.ui(
                                        overridePolicy == .forceGlobal
                                            ? "inspector.override_badge_global"
                                            : "inspector.override_badge_rule_only"
                                    ),
                                    accent: false
                                )
                            }
                            if exclusiveRuleCount > 0 {
                                compactPill(
                                    localeStore.ui(
                                        "nodes.exclusive_badge",
                                        params: ["count": "\(exclusiveRuleCount)"]
                                    ),
                                    accent: true
                                )
                            }
                        }
                    }

                    Spacer(minLength: 4)

                    flxText(latencyText(for: latencyDisplay, localeStore: localeStore), 11.5, .regular, craftLatencyColor(for: latencyDisplay, palette: palette), .monospaced)
                        .ltrTechnicalField()
                }
                .flxShapeRect()
            }

            if isHovered || isMenuHovered {
                Menu {
                    nodeMenuItems
                } label: {
                    flxIcon("ellipsis", 11, .medium, isMenuHovered ? palette.textPrimary : palette.textSecondary)
                        .flxFrame(width: 20, height: 20)
                        .craftBg(isMenuHovered ? palette.rowSelectedFill : .clear, radius: 5)
                }
                .flxBorderlessMenu(hiddenIndicator: true)
                .fixedSize()
                .flxHover { isMenuHovered = $0 }
            }
        }
        .flxPad(flxEdge(9, 7))
        .craftBg(isMultiSelected || isSelected ? palette.rowSelectedFill : (isHovered ? palette.rowHoverFill : .clear), radius: 8)
        .flxShapeRR(8)
        .flxHover { isHovered = $0 }
        .contextMenu { nodeMenuItems }
        .flxAny()
    }

    @ViewBuilder
    private var nodeMenuItems: some View {
        Button(action: onInspect) {
            Label(localeStore.ui("nodes.ctx_node_rules"), systemImage: "slider.horizontal.3")
        }

        Button(action: onSetDefault) {
            Label(localeStore.ui("nodes.ctx_set_default"), systemImage: "checkmark.circle")
        }
        .flxDisabled(isDefaultExit)

        Button(action: onTestLatency) {
            Label(localeStore.ui("nodes.ctx_test"), systemImage: "gauge.with.needle")
        }

        Menu {
            ForEach(customGroups) { grp in
                Button {
                    onAddToGroup(grp)
                } label: {
                    if grp.nodeIds.contains(node.name) {
                        Label(grp.name, systemImage: "checkmark")
                    } else {
                        Text(grp.name)
                    }
                }
            }
            if !customGroups.isEmpty {
                Divider()
            }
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

    private func compactPill(_ text: String, accent: Bool) -> some View {
        flxText(text, 9.5, .medium, accent ? palette.accent : palette.textSecondary)
            .flxPad(.horizontal, 5)
            .flxFrame(height: 15)
            .craftCapsuleBg(palette.badgeFill)
            .flxLineLimit(1)
    }
}
