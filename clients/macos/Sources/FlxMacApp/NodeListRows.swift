// SPDX-License-Identifier: Apache-2.0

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

    var body: some View {
        Button(action: onSelect) {
            HStack(alignment: .center, spacing: 10) {
                ZStack {
                    flxRR(7)
                        .fill(isSelected ? palette.accent.opacity(palette.isDark ? 0.16 : 0.10) : palette.cardSurface)
                        .frame(width: 26, height: 26)
                        .overlay {
                            flxRR(7)
                                .strokeBorder(
                                    isSelected ? palette.accent.opacity(0.40) : palette.cardBorder,
                                    lineWidth: 0.5
                                )
                        }
                    flxIcon("bolt.fill", 11.5, .medium, isSelected ? palette.accent : palette.textSecondary)
                }

                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 5) {
                        flxText(localeStore.ui("nodes.auto_select_title"), 13, isSelected ? .semibold : .medium, palette.textPrimary)
                            .lineLimit(1)

                        flxText(localeStore.ui("nodes.auto_select_badge"), 9.5, .medium, isSelected ? palette.accent : palette.textSecondary)
                            .padding(.horizontal, 5)
                            .frame(height: 15)
                            .craftCapsuleBg(palette.badgeFill)
                            .lineLimit(1)
                    }

                    HStack(spacing: 5) {
                        if isActiveConnected {
                            CraftStatusDot(color: palette.statusGreen, size: 5.5)
                        }
                        flxText(subtitle, 10.5, .regular, palette.textSecondary)
                            .lineLimit(1)
                            .truncationMode(.tail)
                    }
                }

                Spacer(minLength: 4)

                flxText(latencyText(for: latencyDisplay, localeStore: localeStore), 11.5, .regular, craftLatencyColor(for: latencyDisplay, palette: palette), .monospaced)
                    .ltrTechnicalField()
            }
            .padding(flxEdge(9, 8))
            .background {
                if isSelected {
                    flxRR(8)
                        .fill(palette.rowSelectedFill)
                } else if isHovered {
                    flxRR(8)
                        .fill(palette.rowHoverFill)
                }
            }
            .overlay {
                if isSelected {
                    flxRR(8)
                        .strokeBorder(palette.accent.opacity(0.28), lineWidth: 0.5)
                }
            }
            .contentShape(flxRR(8))
        }
        .buttonStyle(.plain)
        .onHover { isHovered = $0 }
        .contextMenu {
            Button(action: onSelect) {
                Label(localeStore.ui("nodes.auto_select_title"), systemImage: "bolt.fill")
            }
            .disabled(isSelected)

            Button(action: onSpeedTest) {
                Label(localeStore.ui("nodes.ctx_test_auto"), systemImage: "gauge.with.needle")
            }
        }
    }
}

/// Clean dual-line node row:
/// - Line 1: concise node name; Line 2: faint uppercase protocol (`VLESS` / `HY2` / `ANYTLS`) + policy/exclusive badges
/// - Right: crisp monospaced colored latency (`28 ms`) + hover `···` menu (zero exposed trash buttons)
/// - Right-click `.contextMenu` provides direct `Node Exclusive Rules...` entry
struct MasterNodeRow: View {
    let node: OutboundNode
    let isSelected: Bool
    let isDefaultExit: Bool
    let isActiveConnected: Bool
    let overridePolicy: NodeOverridePolicy
    let exclusiveRuleCount: Int
    let latencyDisplay: NodeLatencyDisplay
    let palette: FlxCraftPalette
    let localeStore: GlobalLocaleStore
    let onSelect: () -> Void
    let onSetDefault: () -> Void
    let onTestLatency: () -> Void
    let onInspect: () -> Void
    let onDelete: () -> Void

    @State private var isHovered: Bool = false
    @State private var isMenuHovered: Bool = false

    private var isInfoPlaceholder: Bool {
        node.isInfoPlaceholder
    }

    var body: some View {
        HStack(alignment: .center, spacing: 6) {
            Button(action: onSelect) {
                HStack(alignment: .center, spacing: 10) {
                    ZStack {
                        flxRR(7)
                            .fill(palette.cardSurface)
                            .frame(width: 26, height: 26)
                            .overlay {
                                flxRR(7)
                                    .strokeBorder(palette.cardBorder, lineWidth: 0.5)
                            }
                        if isInfoPlaceholder {
                            flxIcon("info.circle", 12, .regular, palette.textTertiary)
                        } else {
                            SignalStrengthBars(display: latencyDisplay, palette: palette, compact: true)
                        }
                    }

                    VStack(alignment: .leading, spacing: 2) {
                        flxText(node.name, 13, isSelected ? .semibold : .medium, isInfoPlaceholder ? palette.textSecondary : palette.textPrimary)
                            .lineLimit(1)

                        HStack(spacing: 5) {
                            if isActiveConnected && !isInfoPlaceholder {
                                CraftStatusDot(color: palette.statusGreen, size: 5.5)
                            }
                            flxText(node.protocolShortBadge, 10.5, .regular, palette.textTertiary, .monospaced)
                                .lineLimit(1)
                                .ltrTechnicalField()

                            if isInfoPlaceholder {
                                compactPill(localeStore.ui("nodes.info_badge"), accent: false)
                            } else {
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
                    }

                    Spacer(minLength: 4)

                    if isInfoPlaceholder {
                        flxText("—", 11.5, .regular, palette.textTertiary, .monospaced)
                    } else {
                        flxText(latencyText(for: latencyDisplay, localeStore: localeStore), 11.5, .regular, craftLatencyColor(for: latencyDisplay, palette: palette), .monospaced)
                            .ltrTechnicalField()
                    }
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)

            if isHovered || isMenuHovered {
                Menu {
                    nodeMenuItems
                } label: {
                    flxIcon("ellipsis", 11, .medium, isMenuHovered ? palette.textPrimary : palette.textSecondary)
                        .frame(width: 20, height: 20)
                        .craftBg(isMenuHovered ? palette.rowSelectedFill : .clear, radius: 5)
                }
                .menuStyle(.borderlessButton)
                .menuIndicator(.hidden)
                .fixedSize()
                .onHover { isMenuHovered = $0 }
            }
        }
        .padding(flxEdge(9, 7))
        .opacity(isInfoPlaceholder ? 0.72 : 1.0)
        .background {
            if isSelected {
                flxRR(8)
                    .fill(palette.rowSelectedFill)
            } else if isHovered {
                flxRR(8)
                    .fill(palette.rowHoverFill)
            }
        }
        .contentShape(flxRR(8))
        .onHover { isHovered = $0 }
        .contextMenu { nodeMenuItems }
    }

    @ViewBuilder
    private var nodeMenuItems: some View {
        if !isInfoPlaceholder {
            Button(action: onInspect) {
                Label(localeStore.ui("nodes.ctx_node_rules"), systemImage: "slider.horizontal.3")
            }

            Button(action: onSetDefault) {
                Label(localeStore.ui("nodes.ctx_set_default"), systemImage: "checkmark.circle")
            }
            .disabled(isDefaultExit)

            Button(action: onTestLatency) {
                Label(localeStore.ui("nodes.ctx_test"), systemImage: "gauge.with.needle")
            }
        } else {
            Button(action: onInspect) {
                Label(localeStore.ui("nodes.ctx_inspect"), systemImage: "sidebar.right")
            }
        }

        Divider()

        Button(role: .destructive, action: onDelete) {
            Label(localeStore.ui("nodes.ctx_delete"), systemImage: "trash")
        }
    }

    private func compactPill(_ text: String, accent: Bool) -> some View {
        flxText(text, 9.5, .medium, accent ? palette.accent : palette.textSecondary)
            .padding(.horizontal, 5)
            .frame(height: 15)
            .craftCapsuleBg(palette.badgeFill)
            .lineLimit(1)
    }
}
