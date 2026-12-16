// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// Crisp tactile macOS-style switch rendering consistently in live windows and offscreen captures.
struct CraftToggleSwitch: View {
    let isOn: Bool
    var activeColor: Color
    let palette: FlxCraftPalette
    var compact: Bool = false
    var disabled: Bool = false
    let onToggle: (Bool) -> Void

    var body: some View {
        let trackW: CGFloat = compact ? 34 : 38
        let trackH: CGFloat = compact ? 20 : 22
        let knob: CGFloat = compact ? 16 : 18

        let knobColor: Color = isOn
            ? palette.textOnAccent
            : (palette.isDark ? Color(hex: 0xEFEFEF) : Color.white)

        Button {
            onToggle(!isOn)
        } label: {
            ZStack(alignment: isOn ? .trailing : .leading) {
                Capsule()
                    .fill(isOn ? activeColor : (palette.isDark ? Color(hex: 0x2A2A2A) : Color(hex: 0xD1D5DB)))
                    .frame(width: trackW, height: trackH)

                Circle()
                    .fill(knobColor)
                    .frame(width: knob, height: knob)
                    .shadow(color: Color.black.opacity(0.16), radius: 1.5, x: 0, y: 0.8)
                    .padding(2)
            }
            .opacity(disabled ? 0.45 : 1.0)
            .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .disabled(disabled)
    }
}

/// Clean segmented control (`8 pt` track, `6 pt` active thumb, zero `...` truncation).
struct CraftSegmentedControl<Option: Identifiable & Hashable>: View {
    let options: [Option]
    let selection: Option
    let label: (Option) -> String
    var helpText: ((Option) -> String)? = nil
    let palette: FlxCraftPalette
    var compact: Bool = false
    var equalWidth: Bool = false
    let onSelect: (Option) -> Void

    @State private var hoveredOption: Option?

    var body: some View {
        HStack(spacing: 2) {
            ForEach(options) { option in
                let isSelected = (option == selection)
                let isHovered = (hoveredOption == option)
                Button {
                    if !isSelected {
                        onSelect(option)
                    }
                } label: {
                    Text(label(option))
                        .font(flxFont(compact ? 11.5 : 12, isSelected ? .medium : .regular))
                        .foregroundColor(
                            isSelected
                                ? palette.textPrimary
                                : (isHovered ? palette.textPrimary : palette.textSecondary)
                        )
                        .lineLimit(1)
                        .fixedSize(horizontal: true, vertical: false)
                        .padding(.horizontal, compact ? 8 : 11)
                        .frame(maxWidth: equalWidth ? .infinity : nil)
                        .frame(height: compact ? 22 : 24)
                        .background {
                            if isSelected {
                                flxRR(6)
                                    .fill(palette.thumbFill)
                                    .shadow(
                                        color: palette.isDark ? .clear : Color.black.opacity(0.06),
                                        radius: 1.5,
                                        x: 0,
                                        y: 0.5
                                    )
                                    .overlay {
                                        flxRR(6)
                                            .strokeBorder(palette.cardBorder, lineWidth: 0.5)
                                    }
                            } else if isHovered {
                                flxRR(6)
                                    .fill(palette.rowHoverFill)
                            }
                        }
                        .contentShape(flxRR(6))
                }
                .buttonStyle(.plain)
                .help(helpText?(option) ?? "")
                .onHover { hovering in
                    hoveredOption = hovering ? option : (hoveredOption == option ? nil : hoveredOption)
                }
            }
        }
        .padding(3)
        .craftBoxSurface(fill: palette.trackFill, border: palette.hairline, radius: 8, lineWidth: 0.5)
    }
}

/// Crisp mgo-style light-bordered action button (`height: 30`, `cornerRadius: 7`, `0.5 pt` border).
struct CraftBorderedButton: View {
    let title: String
    var systemImage: String?
    var destructive: Bool = false
    var height: CGFloat = 30
    var horizontalPadding: CGFloat = 11
    let palette: FlxCraftPalette
    var disabled: Bool = false
    let action: () -> Void

    @State private var isHovered: Bool = false

    var body: some View {
        let fg: Color = disabled
            ? (palette.isDark ? palette.textTertiary : Color(hex: 0x64748B))
            : (destructive
                ? (isHovered ? palette.statusRed : palette.textSecondary)
                : palette.textPrimary)
        let iconFg: Color = disabled
            ? fg
            : (destructive ? fg : palette.textSecondary)
        let bg: Color = disabled
            ? (palette.isDark ? palette.cardSurface.opacity(0.75) : Color(hex: 0xF8FAFC))
            : (isHovered ? palette.rowHoverFill : palette.cardSurface)
        let borderColor: Color = disabled
            ? (palette.isDark ? palette.cardBorder.opacity(0.85) : Color(hex: 0xCBD5E1))
            : palette.cardBorder

        Button(action: action) {
            HStack(spacing: 6) {
                if let systemImage {
                    flxIcon(systemImage, 12, .regular, iconFg)
                }
                flxText(title, 12, .medium, fg)
                    .lineLimit(1)
                    .fixedSize(horizontal: true, vertical: false)
            }
            .padding(.horizontal, horizontalPadding)
            .frame(height: height)
            .craftBoxSurface(fill: bg, border: borderColor, radius: 7, lineWidth: disabled && !palette.isDark ? 0.75 : 0.5)
            .contentShape(flxRR(7))
        }
        .buttonStyle(.plain)
        .disabled(disabled)
        .onHover { isHovered = $0 }
    }
}

/// Strategy B high-contrast monochrome primary button (`#141414` / `#FFFFFF` in light; `#EFEFEF` / `#0A0A0A` in dark).
struct CraftPrimaryButton: View {
    let title: String
    var systemImage: String?
    var height: CGFloat = 32
    var horizontalPadding: CGFloat = 14
    var fontSize: CGFloat = 12.5
    let palette: FlxCraftPalette
    var disabled: Bool = false
    let action: () -> Void

    @State private var isHovered: Bool = false

    var body: some View {
        Button(action: action) {
            HStack(spacing: 6) {
                if let systemImage {
                    Image(systemName: systemImage)
                        .font(flxFont(fontSize - 1, .semibold))
                }
                Text(title)
                    .font(flxFont(fontSize, .medium))
                    .lineLimit(1)
                    .fixedSize(horizontal: true, vertical: false)
            }
            .foregroundColor(palette.textOnAccent)
            .padding(.horizontal, horizontalPadding)
            .frame(height: height)
            .craftBg(isHovered && !disabled ? palette.accentHover : palette.accent, radius: 8)
            .opacity(disabled ? 0.45 : 1.0)
            .contentShape(flxRR(8))
        }
        .buttonStyle(.plain)
        .disabled(disabled)
        .onHover { isHovered = $0 }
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

    var body: some View {
        ZStack {
            Rectangle()
                .fill(isHovering ? palette.accent.opacity(0.45) : palette.hairline)
                .frame(width: isHovering ? 1.5 : 0.5)
        }
        .frame(width: 6)
        .frame(maxHeight: .infinity)
        .contentShape(Rectangle())
        .onHover { hovering in
            isHovering = hovering
            if hovering {
                if !cursorPushed {
                    NSCursor.resizeLeftRight.push()
                    cursorPushed = true
                }
            } else if cursorPushed {
                NSCursor.pop()
                cursorPushed = false
            }
        }
        .onDisappear {
            isHovering = false
            if cursorPushed {
                NSCursor.pop()
                cursorPushed = false
            }
        }
        .gesture(
            DragGesture(minimumDistance: 1, coordinateSpace: .global)
                .onChanged { value in
                    if dragStartWidth == nil {
                        dragStartWidth = width
                    }
                    let proposed = (dragStartWidth ?? width) + value.translation.width
                    width = min(maxWidth, max(minWidth, proposed))
                }
                .onEnded { _ in
                    dragStartWidth = nil
                }
        )
    }
}
