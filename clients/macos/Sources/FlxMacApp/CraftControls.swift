// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// Crisp tactile macOS-style switch rendering consistently in live windows and offscreen captures.
@inline(never)
func CraftToggleSwitch(
    isOn: Bool,
    activeColor: Color,
    palette: FlxCraftPalette,
    compact: Bool = false,
    disabled: Bool = false,
    onToggle: @escaping (Bool) -> Void
) -> AnyView {
    let trackW: CGFloat = compact ? 34 : 38
    let trackH: CGFloat = compact ? 20 : 22
    let knob: CGFloat = compact ? 16 : 18
    let knobColor: Color = isOn
        ? palette.textOnAccent
        : (palette.isDark ? Color(hex: 0xEFEFEF) : Color.white)
    return _flxPlainBtn(
        flxZList(alignment: isOn ? .trailing : .leading, [
            Capsule()
                .fill(isOn ? activeColor : (palette.isDark ? Color(hex: 0x2A2A2A) : Color(hex: 0xD1D5DB)))
                .flxFrame(width: trackW, height: trackH),
            Circle()
                .fill(knobColor)
                .flxFrame(width: knob, height: knob)
                .shadow(color: Color.black.opacity(0.16), radius: 1.5, x: 0, y: 0.8)
                .flxPad(2)
        ])
        .flxOpacity(disabled ? 0.45 : 1.0)
        .contentShape(Capsule()).flxAny()
    ) { onToggle(!isOn) }.flxDisabled(disabled)
}

/// Non-generic segmented control entry point (zero generic specialization bloat).
@inline(never)
func flxSegmented(
    labels: [String],
    selected: Int,
    helps: [String] = [],
    palette: FlxCraftPalette,
    compact: Bool = false,
    equalWidth: Bool = false,
    onSelect: @escaping (Int) -> Void
) -> AnyView {
    let resolvedHelps = helps.count == labels.count ? helps : Array(repeating: "", count: labels.count)
    return AnyView(
        CraftSegmentedControlBody(
            labels: labels,
            helps: resolvedHelps,
            selectedIndex: selected,
            palette: palette,
            compact: compact,
            equalWidth: equalWidth,
            onSelectIndex: onSelect
        )
    )
}

private struct CraftSegmentedControlBody: View {
    let labels: [String]
    let helps: [String]
    let selectedIndex: Int
    let palette: FlxCraftPalette
    let compact: Bool
    let equalWidth: Bool
    let onSelectIndex: (Int) -> Void

    @State private var hoveredIdx: Int?

    var body: AnyView {
        flxHList(spacing: 2, labels.indices.map { idx in
            let isSelected = (idx == selectedIndex)
            let isHovered = (hoveredIdx == idx)
            return _flxPlainBtn(
                Text(labels[idx])
                    .flxSetFont(flxFont(compact ? 11.5 : 12, isSelected ? .semibold : .regular))
                    .flxFg(isSelected ? palette.textPrimary : (isHovered ? palette.textPrimary : palette.textSecondary))
                    .flxLineLimit(1)
                    .flxFixed(horizontal: true, vertical: false)
                    .flxPad(.horizontal, compact ? 8 : 11)
                    .flxFlexFrame(maxWidth: equalWidth ? .infinity : nil)
                    .flxFrame(height: compact ? 22 : 24)
                    .background {
                        if isSelected {
                            flxRR(6)
                                .fill(palette.thumbFill)
                                .shadow(color: Color.black.opacity(palette.isDark ? 0.28 : 0.07), radius: 2, x: 0, y: 1)
                        } else if isHovered {
                            flxRR(6).fill(palette.rowHoverFill)
                        }
                    }
                    .overlay {
                        if isSelected {
                            flxRR(6)
                                .strokeBorder(palette.isDark ? Color.white.opacity(0.08) : Color.black.opacity(0.08), lineWidth: 0.5)
                        }
                    }
                    .flxShapeRR(6)
            ) { if !isSelected { onSelectIndex(idx) } }
            .flxHelp(helps[idx])
            .flxHover { hovering in
                hoveredIdx = hovering ? idx : (hoveredIdx == idx ? nil : hoveredIdx)
            }
        })
        .flxPad(3)
        .craftBoxSurface(fill: palette.trackFill, border: palette.hairline, radius: 8, lineWidth: 0.5)
    }
}

/// Crisp mgo-style light-bordered action button (`height: 30`, `cornerRadius: 7`, `0.5 pt` border).
@MainActor @inline(never)
func CraftBorderedButton(
    title: String,
    systemImage: String? = nil,
    destructive: Bool = false,
    height: CGFloat = 30,
    horizontalPadding: CGFloat = 11,
    palette: FlxCraftPalette,
    disabled: Bool = false,
    action: @escaping () -> Void
) -> AnyView {
    AnyView(CraftButtonBody(
        isPrimary: false, title: title, systemImage: systemImage, shortcutBadge: nil,
        destructive: destructive, height: height, horizontalPadding: horizontalPadding,
        fontSize: 12, palette: palette, disabled: disabled, action: action
    ))
}

/// Strategy B high-contrast monochrome primary button (`#141414` / `#FFFFFF` in light; `#EFEFEF` / `#0A0A0A` in dark).
@MainActor @inline(never)
func CraftPrimaryButton(
    title: String,
    systemImage: String? = nil,
    shortcutBadge: String? = nil,
    height: CGFloat = 32,
    horizontalPadding: CGFloat = 14,
    fontSize: CGFloat = 12.5,
    palette: FlxCraftPalette,
    disabled: Bool = false,
    action: @escaping () -> Void
) -> AnyView {
    AnyView(CraftButtonBody(
        isPrimary: true, title: title, systemImage: systemImage, shortcutBadge: shortcutBadge,
        destructive: false, height: height, horizontalPadding: horizontalPadding,
        fontSize: fontSize, palette: palette, disabled: disabled, action: action
    ))
}

private struct CraftButtonBody: View {
    let isPrimary: Bool
    let title: String
    let systemImage: String?
    let shortcutBadge: String?
    let destructive: Bool
    let height: CGFloat
    let horizontalPadding: CGFloat
    let fontSize: CGFloat
    let palette: FlxCraftPalette
    let disabled: Bool
    let action: () -> Void

    @State private var isHovered: Bool = false

    var body: AnyView {
        if isPrimary {
            var items: [AnyView] = []
            if let systemImage { items.append(flxIcon(systemImage, fontSize - 1, .semibold, palette.textOnAccent)) }
            items.append(flxText(title, fontSize, .medium, palette.textOnAccent).flxLineLimit(1).flxFixed(horizontal: true, vertical: false))
            if let badge = shortcutBadge {
                items.append(flxText(badge, 10, .medium, palette.textOnAccent.opacity(0.82), .monospaced)
                    .flxPad(.horizontal, 4.5).flxFrame(height: 16).craftBg(palette.textOnAccent.opacity(0.16), radius: 4).ltrTechnicalField())
            }
            return _flxPlainBtn(
                flxHList(spacing: 6, items)
                    .flxPad(.horizontal, horizontalPadding).flxFrame(height: height)
                    .craftBg(isHovered && !disabled ? palette.accentHover : palette.accent, radius: 8)
                    .flxOpacity(disabled ? 0.45 : 1.0).flxShapeRR(8),
                action: action
            ).flxDisabled(disabled).flxHover { isHovered = $0 }
        }
        let fg: Color = disabled
            ? (palette.isDark ? palette.textTertiary : Color(hex: 0x64748B))
            : (destructive ? (isHovered ? palette.statusRed : palette.textSecondary) : palette.textPrimary)
        let iconFg: Color = disabled ? fg : (destructive ? fg : palette.textSecondary)
        let bg: Color = disabled
            ? (palette.isDark ? palette.cardSurface.opacity(0.75) : Color(hex: 0xF8FAFC))
            : (isHovered ? palette.rowHoverFill : palette.cardSurface)
        let borderColor: Color = disabled
            ? (palette.isDark ? palette.cardBorder.opacity(0.85) : Color(hex: 0xCBD5E1))
            : palette.cardBorder
        var items: [AnyView] = []
        if let systemImage { items.append(flxIcon(systemImage, 12, .regular, iconFg)) }
        items.append(flxText(title, 12, .medium, fg).flxLineLimit(1).flxFixed(horizontal: true, vertical: false))
        return _flxPlainBtn(
            flxHList(spacing: 6, items)
                .flxPad(.horizontal, horizontalPadding).flxFrame(height: height)
                .craftBoxSurface(fill: bg, border: borderColor, radius: 7, lineWidth: disabled && !palette.isDark ? 0.75 : 0.5)
                .flxShapeRR(7),
            action: action
        ).flxDisabled(disabled).flxHover { isHovered = $0 }
    }
}

/// Draggable `0.5 pt` vertical hairline divider with a `6 pt` transparent drag hot-zone
/// and native macOS `resizeLeftRight` cursor for smooth middle-column resizing (`220...340 pt`).
struct CraftResizableSplitDivider: View {
    @Binding var width: CGFloat
    var minWidth: CGFloat = 220
    var maxWidth: CGFloat = 340
    let palette: FlxCraftPalette

    @State private var dragStartWidth: CGFloat?
    @State private var isHovering: Bool = false
    @State private var cursorPushed: Bool = false

    var body: AnyView {
        flxZList([
            Rectangle()
                .fill(isHovering ? palette.accent.opacity(0.45) : palette.hairline)
                .flxFrame(width: isHovering ? 1.5 : 0.5)
        ])
        .flxFrame(width: 6)
        .flxFlexFrame(maxHeight: .infinity)
        .flxShapeRect()
        .flxHover { hovering in
            isHovering = hovering
            if hovering {
                if !cursorPushed { NSCursor.resizeLeftRight.push(); cursorPushed = true }
            } else if cursorPushed { NSCursor.pop(); cursorPushed = false }
        }
        .onDisappear {
            isHovering = false
            if cursorPushed { NSCursor.pop(); cursorPushed = false }
        }
        .gesture(
            DragGesture(minimumDistance: 1, coordinateSpace: .global)
                .onChanged { value in
                    if dragStartWidth == nil { dragStartWidth = width }
                    width = min(maxWidth, max(minWidth, (dragStartWidth ?? width) + value.translation.width))
                }
                .onEnded { _ in dragStartWidth = nil }
        ).flxAny()
    }
}
