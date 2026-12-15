// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Clean dual-line node row:
/// Line 1: concise node name; Line 2: faint uppercase protocol (`VLESS` / `HY2` / `ANYTLS`);
/// Right: crisp monospaced colored latency (`28 ms`).
/// Informational placeholder nodes are gently muted and tagged with an Info pill.
struct MasterNodeRow: View {
    let node: OutboundNode
    let isSelected: Bool
    let isDefaultExit: Bool
    let isActiveConnected: Bool
    let overridePolicy: NodeOverridePolicy
    let latencyDisplay: NodeLatencyDisplay
    let palette: FlxCraftPalette
    let localeStore: GlobalLocaleStore
    let onSelect: () -> Void
    let onSetDefault: () -> Void
    let onTestLatency: () -> Void
    let onInspect: () -> Void
    let onDelete: () -> Void

    @State private var isHovered: Bool = false

    private var isInfoPlaceholder: Bool {
        node.isInfoPlaceholder
    }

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
                            Text(localeStore.ui("nodes.info_badge"))
                                .font(.system(size: 9.5, weight: .medium))
                                .foregroundStyle(palette.textTertiary)
                                .padding(.horizontal, 5)
                                .frame(height: 15)
                                .background(palette.badgeFill, in: Capsule())
                                .lineLimit(1)
                        } else if overridePolicy != .followGlobal {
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
        }
        .buttonStyle(.plain)
        .onHover { isHovered = $0 }
        .contextMenu {
            if !isInfoPlaceholder {
                Button(action: onSetDefault) {
                    Label(localeStore.ui("nodes.ctx_set_default"), systemImage: "checkmark.circle")
                }
                .disabled(isDefaultExit)

                Button(action: onTestLatency) {
                    Label(localeStore.ui("nodes.ctx_test"), systemImage: "gauge.with.needle")
                }
            }

            Button(action: onInspect) {
                Label(localeStore.ui("nodes.ctx_inspect"), systemImage: "sidebar.right")
            }

            Divider()

            Button(role: .destructive, action: onDelete) {
                Label(localeStore.ui("nodes.ctx_delete"), systemImage: "trash")
            }
        }
    }
}
