// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Shadowrocket-inspired collapsible subscription group header with per-group refresh icon.
struct SubscriptionGroupHeader: View {
    let title: String
    let count: Int
    let isCollapsed: Bool
    let isTesting: Bool
    let palette: FlxCraftPalette
    let refreshHelp: String
    let onToggle: () -> Void
    let onRefreshGroup: () -> Void

    @State private var isHeaderHovered: Bool = false
    @State private var isRefreshHovered: Bool = false

    var body: some View {
        HStack(spacing: 4) {
            Button(action: onToggle) {
                HStack(spacing: 5) {
                    Image(systemName: isCollapsed ? "chevron.right" : "chevron.down")
                        .font(.system(size: 9, weight: .semibold))
                        .foregroundStyle(palette.textTertiary)
                        .frame(width: 10)

                    Text(title)
                        .font(.system(size: 11.5, weight: .medium))
                        .foregroundStyle(isHeaderHovered ? palette.textPrimary : palette.textSecondary)
                        .lineLimit(1)

                    Text("\(count)")
                        .font(.system(size: 10.5, design: .monospaced))
                        .foregroundStyle(palette.textTertiary)

                    Spacer(minLength: 4)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)

            Button(action: onRefreshGroup) {
                Image(systemName: "arrow.clockwise")
                    .font(.system(size: 10.5, weight: .medium))
                    .foregroundStyle(isRefreshHovered ? palette.textPrimary : palette.textTertiary)
                    .frame(width: 22, height: 22)
                    .background(
                        isRefreshHovered ? palette.rowHoverFill : .clear,
                        in: RoundedRectangle(cornerRadius: 5, style: .continuous)
                    )
            }
            .buttonStyle(.plain)
            .disabled(isTesting)
            .help(refreshHelp)
            .onHover { isRefreshHovered = $0 }
        }
        .padding(.horizontal, 6)
        .padding(.top, 6)
        .padding(.bottom, 2)
        .onHover { isHeaderHovered = $0 }
    }
}

/// Ultra-clean Shadowrocket dual-line node row:
/// Line 1: concise node name; Line 2: faint uppercase protocol (`VLESS` / `HY2` / `ANYTLS`);
/// Right: crisp monospaced colored latency (`28 ms`).
struct MasterNodeRow: View {
    let node: OutboundNode
    let isSelected: Bool
    let isActiveConnected: Bool
    let overridePolicy: NodeOverridePolicy
    let latencyDisplay: NodeLatencyDisplay
    let palette: FlxCraftPalette
    let localeStore: GlobalLocaleStore
    let onSelect: () -> Void
    let onTestLatency: () -> Void
    let onDelete: () -> Void

    @State private var isHovered: Bool = false

    var body: some View {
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
                    SignalStrengthBars(display: latencyDisplay, palette: palette, compact: true)
                }

                VStack(alignment: .leading, spacing: 2) {
                    Text(node.name)
                        .font(.system(size: 13, weight: isSelected ? .semibold : .medium))
                        .foregroundStyle(palette.textPrimary)
                        .lineLimit(1)

                    HStack(spacing: 5) {
                        if isActiveConnected {
                            CraftStatusDot(color: palette.statusGreen, size: 5.5)
                        }
                        Text(node.protocolShortBadge)
                            .font(.system(size: 10.5, weight: .regular, design: .monospaced))
                            .foregroundStyle(palette.textTertiary)
                            .lineLimit(1)
                            .ltrTechnicalField()

                        if overridePolicy != .followGlobal {
                            Text(
                                localeStore.ui(
                                    overridePolicy == .forceGlobal
                                        ? "inspector.override_badge_global"
                                        : "inspector.override_badge_rule_only"
                                )
                            )
                            .font(.system(size: 9.5, weight: .medium))
                            .foregroundStyle(palette.textSecondary)
                            .padding(.horizontal, 5)
                            .frame(height: 15)
                            .background(palette.badgeFill, in: Capsule())
                            .lineLimit(1)
                        }
                    }
                }

                Spacer(minLength: 4)

                Text(latencyText(for: latencyDisplay, localeStore: localeStore))
                    .font(.system(size: 11.5, weight: .regular, design: .monospaced))
                    .foregroundStyle(craftLatencyColor(for: latencyDisplay, palette: palette))
                    .ltrTechnicalField()
            }
            .padding(.horizontal, 9)
            .padding(.vertical, 7)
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
        }
        .buttonStyle(.plain)
        .onHover { isHovered = $0 }
        .contextMenu {
            Button(localeStore.ui("nodes.ctx_test"), action: onTestLatency)
            Button(localeStore.ui("nodes.ctx_delete"), role: .destructive, action: onDelete)
        }
    }
}
