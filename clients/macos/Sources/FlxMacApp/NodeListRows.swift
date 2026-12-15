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
                    RoundedRectangle(cornerRadius: 7, style: .continuous)
                        .fill(isSelected ? palette.accent.opacity(palette.isDark ? 0.16 : 0.10) : palette.cardSurface)
                        .frame(width: 26, height: 26)
                        .overlay {
                            RoundedRectangle(cornerRadius: 7, style: .continuous)
                                .strokeBorder(
                                    isSelected ? palette.accent.opacity(0.40) : palette.cardBorder,
                                    lineWidth: 0.5
                                )
                        }
                    Image(systemName: "bolt.fill")
                        .font(.system(size: 11.5, weight: .medium))
                        .foregroundStyle(isSelected ? palette.accent : palette.textSecondary)
                }

                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 5) {
                        Text(localeStore.ui("nodes.auto_select_title"))
                            .font(.system(size: 13, weight: isSelected ? .semibold : .medium))
                            .foregroundStyle(palette.textPrimary)
                            .lineLimit(1)

                        Text(localeStore.ui("nodes.auto_select_badge"))
                            .font(.system(size: 9.5, weight: .medium))
                            .foregroundStyle(isSelected ? palette.accent : palette.textSecondary)
                            .padding(.horizontal, 5)
                            .frame(height: 15)
                            .background(palette.badgeFill, in: Capsule())
                            .lineLimit(1)
                    }

                    HStack(spacing: 5) {
                        if isActiveConnected {
                            CraftStatusDot(color: palette.statusGreen, size: 5.5)
                        }
                        Text(subtitle)
                            .font(.system(size: 10.5))
                            .foregroundStyle(palette.textSecondary)
                            .lineLimit(1)
                            .truncationMode(.tail)
                    }
                }

                Spacer(minLength: 4)

                Text(latencyText(for: latencyDisplay, localeStore: localeStore))
                    .font(.system(size: 11.5, weight: .regular, design: .monospaced))
                    .foregroundStyle(craftLatencyColor(for: latencyDisplay, palette: palette))
                    .ltrTechnicalField()
            }
            .padding(.horizontal, 9)
            .padding(.vertical, 8)
            .background {
                if isSelected {
                    RoundedRectangle(cornerRadius: 8, style: .continuous)
                        .fill(palette.rowSelectedFill)
                } else if isHovered {
                    RoundedRectangle(cornerRadius: 8, style: .continuous)
                        .fill(palette.rowHoverFill)
                }
            }
            .overlay {
                if isSelected {
                    RoundedRectangle(cornerRadius: 8, style: .continuous)
                        .strokeBorder(palette.accent.opacity(0.28), lineWidth: 0.5)
                }
            }
            .contentShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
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
                        RoundedRectangle(cornerRadius: 7, style: .continuous)
                            .fill(palette.cardSurface)
                            .frame(width: 26, height: 26)
                            .overlay {
                                RoundedRectangle(cornerRadius: 7, style: .continuous)
                                    .strokeBorder(palette.cardBorder, lineWidth: 0.5)
                            }
                        if isInfoPlaceholder {
                            Image(systemName: "info.circle")
                                .font(.system(size: 12, weight: .regular))
                                .foregroundStyle(palette.textTertiary)
                        } else {
                            SignalStrengthBars(display: latencyDisplay, palette: palette, compact: true)
                        }
                    }

                    VStack(alignment: .leading, spacing: 2) {
                        Text(node.name)
                            .font(.system(size: 13, weight: isSelected ? .semibold : .medium))
                            .foregroundStyle(isInfoPlaceholder ? palette.textSecondary : palette.textPrimary)
                            .lineLimit(1)

                        HStack(spacing: 5) {
                            if isActiveConnected && !isInfoPlaceholder {
                                CraftStatusDot(color: palette.statusGreen, size: 5.5)
                            }
                            Text(node.protocolShortBadge)
                                .font(.system(size: 10.5, weight: .regular, design: .monospaced))
                                .foregroundStyle(palette.textTertiary)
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
                        Text("—")
                            .font(.system(size: 11.5, weight: .regular, design: .monospaced))
                            .foregroundStyle(palette.textTertiary)
                    } else {
                        Text(latencyText(for: latencyDisplay, localeStore: localeStore))
                            .font(.system(size: 11.5, weight: .regular, design: .monospaced))
                            .foregroundStyle(craftLatencyColor(for: latencyDisplay, palette: palette))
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
                    Image(systemName: "ellipsis")
                        .font(.system(size: 11, weight: .medium))
                        .foregroundStyle(isMenuHovered ? palette.textPrimary : palette.textSecondary)
                        .frame(width: 20, height: 20)
                        .background(
                            isMenuHovered ? palette.rowSelectedFill : .clear,
                            in: RoundedRectangle(cornerRadius: 5, style: .continuous)
                        )
                }
                .menuStyle(.borderlessButton)
                .menuIndicator(.hidden)
                .fixedSize()
                .onHover { isMenuHovered = $0 }
            }
        }
        .padding(.horizontal, 9)
        .padding(.vertical, 7)
        .opacity(isInfoPlaceholder ? 0.72 : 1.0)
        .background {
            if isSelected {
                RoundedRectangle(cornerRadius: 8, style: .continuous)
                    .fill(palette.rowSelectedFill)
            } else if isHovered {
                RoundedRectangle(cornerRadius: 8, style: .continuous)
                    .fill(palette.rowHoverFill)
            }
        }
        .contentShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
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
        Text(text)
            .font(.system(size: 9.5, weight: .medium))
            .foregroundStyle(accent ? palette.accent : palette.textSecondary)
            .padding(.horizontal, 5)
            .frame(height: 15)
            .background(palette.badgeFill, in: Capsule())
            .lineLimit(1)
    }
}
