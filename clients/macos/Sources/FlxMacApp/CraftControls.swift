// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// Crisp tactile Strategy B pure-monochrome switch rendering consistently in live windows and offscreen captures:
/// - Dark ON: solid `#EFEFEF` track + crisp `#0A0A0A` circular knob (`3pt` inset, zero stroke/halo)
/// - Dark OFF: matte `#2A2A2A` track + soft `#9A9A9A` circular knob (never glaring `#FFFFFF`)
/// - Light ON/OFF: neutral `#141414` / `#D8D8D8` track + `#FFFFFF` circular knob (`R=G=B`)
@inline(never)
func CraftToggleSwitch(
    isOn: Bool,
    activeColor: Color,
    palette: FlxCraftPalette,
    compact: Bool = false,
    disabled: Bool = false,
    accessibilityLabel: String = "",
    onToggle: @escaping (Bool) -> Void
) -> AnyView {
    let _ = activeColor
    let trackW: CGFloat = compact ? 36 : 40
    let trackH: CGFloat = compact ? 20 : 22
    let knob: CGFloat = compact ? 14 : 16
    let trackFill: Color = isOn
        ? (palette.isDark ? Color(hex: 0xEFEFEF) : Color(hex: 0x141414))
        : (palette.isDark ? Color(hex: 0x2A2A2A) : Color(hex: 0xD8D8D8))
    let knobColor: Color = isOn
        ? (palette.isDark ? Color(hex: 0x0A0A0A) : Color.white)
        : (palette.isDark ? Color(hex: 0x9A9A9A) : Color.white)
    let knobShadow: Color = (palette.isDark && isOn) ? .clear : Color.black.opacity(0.14)
    let trackStroke: Color = (palette.isDark && !isOn) ? Color.white.opacity(0.08) : .clear
    return _flxPlainBtn(
        flxZList(alignment: isOn ? .trailing : .leading, [
            Capsule()
                .fill(trackFill)
                .overlay { Capsule().strokeBorder(trackStroke, lineWidth: 0.5) }
                .flxFrame(width: trackW, height: trackH),
            Circle()
                .fill(knobColor)
                .flxFrame(width: knob, height: knob)
                .shadow(color: knobShadow, radius: 1.2, x: 0, y: 0.6)
                .flxPad(3)
        ])
        .animation(.easeInOut(duration: 0.16), value: isOn)
        .flxOpacity(disabled ? 0.45 : 1.0)
        .contentShape(Capsule()).flxAny()
    ) { onToggle(!isOn) }
    .flxDisabled(disabled)
    .flxA11yToggle(accessibilityLabel, isOn: isOn)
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
                    .flxNoWrap()
                    .flxPadH(compact ? 8 : 11)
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
                                .strokeBorder(palette.isDark ? Color.white.opacity(0.06) : Color.black.opacity(0.08), lineWidth: 0.5)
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
        .craftBoxSurface(fill: palette.trackFill, border: palette.hairline, radius: 8)
    }
}

/// Crisp light-bordered secondary button (`height: 28`, concentric `cornerRadius: 8`, `0.5 pt` border, `>= 12 pt` horizontal padding).
@MainActor @inline(never)
func CraftBorderedButton(
    title: String,
    height: CGFloat = 28,
    horizontalPadding: CGFloat = 12,
    palette: FlxCraftPalette,
    action: @escaping () -> Void
) -> AnyView {
    CraftBorderedButton(title: title, systemImage: nil, destructive: false, height: height, horizontalPadding: horizontalPadding, palette: palette, disabled: false, action: action)
}

@MainActor @inline(never)
func CraftBorderedButton(
    title: String,
    systemImage: String? = nil,
    destructive: Bool = false,
    height: CGFloat = 28,
    horizontalPadding: CGFloat = 12,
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
            let priFg: Color = disabled
                ? (palette.isDark ? Color(hex: 0x8A8A8A) : Color(hex: 0x8C8C8C))
                : palette.textOnAccent
            let priBg: Color = disabled
                ? (palette.isDark ? Color(hex: 0x262626) : Color(hex: 0xEDEDED))
                : (isHovered ? palette.accentHover : palette.accent)
            let priBorder: Color = disabled
                ? (palette.isDark ? Color.white.opacity(0.09) : Color(hex: 0xE0E0E0))
                : .clear
            var items: [AnyView] = []
            if let systemImage { items.append(flxIcon(systemImage, fontSize - 1, .semibold, priFg)) }
            items.append(flxText(title, fontSize, .medium, priFg).flxLineLimit(1).flxNoWrap())
            if let badge = shortcutBadge {
                items.append(flxText(badge, 10, .medium, priFg.opacity(0.82), .monospaced)
                    .flxPadH(4.5).flxFrame(height: 16).craftBg(priFg.opacity(0.16), radius: 4).ltrTechnicalField())
            }
            return _flxPlainBtn(
                flxHList(spacing: 6, items)
                    .flxPadH(horizontalPadding).flxFrame(height: height)
                    .craftBoxSurface(fill: priBg, border: priBorder, radius: 8)
                    .flxShapeRR(8),
                action: action
            ).flxDisabled(disabled).flxA11yLabel(title).flxHover { isHovered = $0 }
        }
        let fg: Color = disabled
            ? (palette.isDark ? palette.textTertiary : Color(hex: 0x737373))
            : (destructive ? (isHovered ? palette.statusRed : palette.textSecondary) : palette.textPrimary)
        let iconFg: Color = disabled ? fg : (destructive ? fg : palette.textSecondary)
        let bg: Color = disabled
            ? (palette.isDark ? palette.cardSurface.opacity(0.75) : Color(hex: 0xF7F7F7))
            : (isHovered ? palette.rowHoverFill : palette.cardSurface)
        let borderColor: Color = disabled
            ? (palette.isDark ? palette.cardBorder.opacity(0.85) : Color(hex: 0xDCDCDC))
            : palette.cardBorder
        var items: [AnyView] = []
        if let systemImage { items.append(flxIcon(systemImage, 12, .regular, iconFg)) }
        items.append(flxText(title, 12, .medium, fg).flxLineLimit(1).flxNoWrap())
        return _flxPlainBtn(
            flxHList(spacing: 6, items)
                .flxPadH(horizontalPadding).flxFrame(height: height)
                .craftBoxSurface(fill: bg, border: borderColor, radius: 8)
                .flxShapeRR(8),
            action: action
        ).flxDisabled(disabled).flxA11yLabel(title).flxHover { isHovered = $0 }
    }
}

/// Draggable `0.5 pt` vertical hairline divider with `0 px` adjacent panel gap:
/// the `8 pt` transparent drag hot-zone sits in a centered overlay (`.zIndex(10)`)
/// so it NEVER pushes adjacent panels apart or exposes any background seam.
struct CraftResizableSplitDivider: View {
    @Binding var width: CGFloat
    var minWidth: CGFloat = 220
    var maxWidth: CGFloat = 340
    let palette: FlxCraftPalette

    @State private var dragStartWidth: CGFloat?
    @State private var isHovering: Bool = false
    @State private var cursorPushed: Bool = false

    var body: AnyView {
        Rectangle()
            .fill(palette.hairline)
            .flxFrame(width: 0.5)
            .flxFlexFrame(maxHeight: .infinity)
            .overlay {
                ZStack {
                    Color.clear
                    if isHovering {
                        Rectangle()
                            .fill(palette.accent.opacity(0.45))
                            .frame(width: 1.5)
                    }
                }
                .frame(width: 8)
                .frame(maxHeight: .infinity)
                .contentShape(Rectangle())
                .onHover { hovering in
                    isHovering = hovering
                    if hovering {
                        if !cursorPushed { NSCursor.resizeLeftRight.push(); cursorPushed = true }
                    } else if cursorPushed { NSCursor.pop(); cursorPushed = false }
                }
                .gesture(
                    DragGesture(minimumDistance: 1, coordinateSpace: .global)
                        .onChanged { value in
                            if dragStartWidth == nil { dragStartWidth = width }
                            width = min(maxWidth, max(minWidth, (dragStartWidth ?? width) + value.translation.width))
                        }
                        .onEnded { _ in dragStartWidth = nil }
                )
            }
            .zIndex(10)
            .onDisappear {
                isHovering = false
                if cursorPushed { NSCursor.pop(); cursorPushed = false }
            }
            .flxAny()
    }
}
