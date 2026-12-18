// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

extension SolidTheme {
    var nsAppearanceName: NSAppearance.Name {
        colorScheme == .light ? .aqua : .darkAqua
    }

    var nsAppearance: NSAppearance? {
        NSAppearance(named: nsAppearanceName)
    }
}

extension ThemePreference {
    /// SwiftUI `.preferredColorScheme(_:)` target; `nil` preserves live macOS appearance for `.system`.
    var preferredColorScheme: ColorScheme? {
        switch self {
        case .system: return nil
        case .light: return .light
        case .dark: return .dark
        }
    }

    /// AppKit `NSWindow.appearance` / `NSApp.appearance` target (`nil` follows macOS System Appearance).
    var windowAppearance: NSAppearance? {
        switch self {
        case .system: return nil
        case .light: return SolidTheme.light.nsAppearance
        case .dark: return SolidTheme.dark.nsAppearance
        }
    }
}

/// Exact `lux-ui-design` obsidian charcoal dark palette (`#0A0A0A` -> `#212121`, R=G=B, |B-R|==0)
/// + pure neutral studio light palette (`#F7F7F7` rail, `#FAFAFA` list, `#FFFFFF` stage & cards, R=G=B, |B-R|==0).
final class FlxCraftPalette {
    let isDark: Bool
    let rail: Color
    let listColumn: Color
    let stage: Color
    let stageNSColor: NSColor
    let cardSurface: Color
    let cardSecondary: Color
    let cardBorder: Color
    let hairline: Color
    let rowSelectedFill: Color
    let rowHoverFill: Color
    let inputFill: Color
    let chipInactiveFill: Color
    let chipActiveFill: Color
    let chipActiveText: Color
    let sidebarSelectedFill: Color
    let sidebarSelectedText: Color
    let tileSelectedFill: Color
    let tileSelectedBorder: Color
    let badgeFill: Color
    let badgeBorder: Color
    let trackFill: Color
    let thumbFill: Color
    let textPrimary: Color
    let textSecondary: Color
    let textTertiary: Color
    let neutralMeta: Color
    let accent: Color
    let accentHover: Color
    let textOnAccent: Color
    let statusGreen: Color
    let statusAmber: Color
    let statusRed: Color
    let timeoutText: Color
    let chartStroke: Color
    let popoverSurface: Color

    init(
        isDark: Bool, rail: Color, listColumn: Color, stage: Color, stageNSColor: NSColor,
        cardSurface: Color, cardSecondary: Color, cardBorder: Color, hairline: Color,
        rowSelectedFill: Color, rowHoverFill: Color, inputFill: Color,
        chipInactiveFill: Color, chipActiveFill: Color, chipActiveText: Color,
        sidebarSelectedFill: Color, sidebarSelectedText: Color,
        tileSelectedFill: Color, tileSelectedBorder: Color,
        badgeFill: Color, badgeBorder: Color, trackFill: Color, thumbFill: Color,
        textPrimary: Color, textSecondary: Color, textTertiary: Color, neutralMeta: Color,
        accent: Color, accentHover: Color, textOnAccent: Color,
        statusGreen: Color, statusAmber: Color, statusRed: Color, timeoutText: Color,
        chartStroke: Color, popoverSurface: Color
    ) {
        self.isDark = isDark; self.rail = rail; self.listColumn = listColumn; self.stage = stage
        self.stageNSColor = stageNSColor; self.cardSurface = cardSurface; self.cardSecondary = cardSecondary
        self.cardBorder = cardBorder; self.hairline = hairline; self.rowSelectedFill = rowSelectedFill
        self.rowHoverFill = rowHoverFill; self.inputFill = inputFill; self.chipInactiveFill = chipInactiveFill
        self.chipActiveFill = chipActiveFill; self.chipActiveText = chipActiveText
        self.sidebarSelectedFill = sidebarSelectedFill; self.sidebarSelectedText = sidebarSelectedText
        self.tileSelectedFill = tileSelectedFill; self.tileSelectedBorder = tileSelectedBorder
        self.badgeFill = badgeFill
        self.badgeBorder = badgeBorder; self.trackFill = trackFill; self.thumbFill = thumbFill
        self.textPrimary = textPrimary; self.textSecondary = textSecondary; self.textTertiary = textTertiary
        self.neutralMeta = neutralMeta; self.accent = accent; self.accentHover = accentHover
        self.textOnAccent = textOnAccent; self.statusGreen = statusGreen; self.statusAmber = statusAmber
        self.statusRed = statusRed; self.timeoutText = timeoutText; self.chartStroke = chartStroke; self.popoverSurface = popoverSurface
    }

    static let dark = FlxCraftPalette(
        isDark: true,
        rail: Color(hex: 0x0F0F0F),
        listColumn: Color(hex: 0x141414),
        stage: Color(hex: 0x0A0A0A),
        stageNSColor: NSColor(srgbRed: 10 / 255, green: 10 / 255, blue: 10 / 255, alpha: 1),
        cardSurface: Color(hex: 0x161616),
        cardSecondary: Color(hex: 0x1A1A1A),
        cardBorder: Color.white.opacity(0.06),
        hairline: Color.white.opacity(0.06),
        rowSelectedFill: Color.white.opacity(0.09),
        rowHoverFill: Color.white.opacity(0.055),
        inputFill: Color(hex: 0x1B1B1B),
        chipInactiveFill: Color.white.opacity(0.055),
        chipActiveFill: Color(hex: 0xEFEFEF),
        chipActiveText: Color(hex: 0x0A0A0A),
        sidebarSelectedFill: Color(hex: 0x262626),
        sidebarSelectedText: Color(hex: 0xF5F5F5),
        tileSelectedFill: Color(hex: 0x222222),
        tileSelectedBorder: Color.white.opacity(0.11),
        badgeFill: Color.white.opacity(0.055),
        badgeBorder: Color.white.opacity(0.06),
        trackFill: Color(hex: 0x141414),
        thumbFill: Color(hex: 0x2A2A2A),
        textPrimary: Color(hex: 0xEFEFEF),
        textSecondary: Color(hex: 0xA3A3A3),
        textTertiary: Color(hex: 0x828282),
        neutralMeta: Color(hex: 0x8A8A8A),
        accent: Color(hex: 0xEFEFEF),
        accentHover: Color(hex: 0xFFFFFF),
        textOnAccent: Color(hex: 0x0A0A0A),
        statusGreen: Color(hex: 0x22C55E),
        statusAmber: Color(hex: 0xF59E0B),
        statusRed: Color(hex: 0xF87171),
        timeoutText: Color(hex: 0xA88484),
        chartStroke: Color(hex: 0x8A8A8A),
        popoverSurface: Color(hex: 0x212121)
    )

    static let light = FlxCraftPalette(
        isDark: false,
        rail: Color(hex: 0xF7F7F7),
        listColumn: Color(hex: 0xFAFAFA),
        stage: Color(hex: 0xFFFFFF),
        stageNSColor: NSColor(srgbRed: 1, green: 1, blue: 1, alpha: 1),
        cardSurface: Color(hex: 0xFFFFFF),
        cardSecondary: Color(hex: 0xF5F5F5),
        cardBorder: Color(hex: 0xE5E5E5),
        hairline: Color(hex: 0xEBEBEB),
        rowSelectedFill: Color(hex: 0xF0F0F0),
        rowHoverFill: Color(hex: 0xF5F5F5),
        inputFill: Color(hex: 0xFFFFFF),
        chipInactiveFill: Color(hex: 0xF0F0F0),
        chipActiveFill: Color(hex: 0x141414),
        chipActiveText: Color(hex: 0xFFFFFF),
        sidebarSelectedFill: Color(hex: 0xEFEFEF),
        sidebarSelectedText: Color(hex: 0x141414),
        tileSelectedFill: Color(hex: 0xEFEFEF),
        tileSelectedBorder: Color(hex: 0xD4D4D4),
        badgeFill: Color(hex: 0xF0F0F0),
        badgeBorder: Color(hex: 0xE5E5E5),
        trackFill: Color(hex: 0xF0F0F0),
        thumbFill: Color(hex: 0xFFFFFF),
        textPrimary: Color(hex: 0x141414),
        textSecondary: Color(hex: 0x5C5C5C),
        textTertiary: Color(hex: 0x737373),
        neutralMeta: Color(hex: 0x6B6B6B),
        accent: Color(hex: 0x141414),
        accentHover: Color(hex: 0x2A2A2A),
        textOnAccent: Color(hex: 0xFFFFFF),
        statusGreen: Color(hex: 0x16A34A),
        statusAmber: Color(hex: 0xD97706),
        statusRed: Color(hex: 0xDC2626),
        timeoutText: Color(hex: 0x8F6D6D),
        chartStroke: Color(hex: 0x525252),
        popoverSurface: Color(hex: 0xFFFFFF)
    )

    static func resolve(_ theme: SolidTheme) -> FlxCraftPalette {
        theme == .dark ? .dark : .light
    }
}

extension Color {
    init(hex: UInt32, alpha: Double = 1.0) {
        let r = Double((hex >> 16) & 0xFF) / 255.0
        let g = Double((hex >> 8) & 0xFF) / 255.0
        let b = Double(hex & 0xFF) / 255.0
        self.init(.sRGB, red: r, green: g, blue: b, opacity: alpha)
    }
}

@inline(never)
internal func _flxLtrTechnical(_ content: AnyView) -> AnyView {
    AnyView(content.environment(\.layoutDirection, .leftToRight))
}

@inline(never)
internal func _flxElevatedCard(
    _ content: AnyView,
    palette: FlxCraftPalette,
    cornerRadius: CGFloat
) -> AnyView {
    AnyView(
        content
            .background {
                flxRR(cornerRadius)
                    .fill(palette.cardSurface)
                    .shadow(
                        color: palette.isDark ? .clear : Color.black.opacity(0.03),
                        radius: 2,
                        x: 0,
                        y: 1
                    )
            }
            .overlay {
                flxRR(cornerRadius)
                    .strokeBorder(palette.cardBorder, lineWidth: 0.5)
            }
    )
}

@inline(never)
internal func _flxBoxSurface(
    _ content: AnyView,
    fill: Color,
    border: Color,
    radius: CGFloat,
    lineWidth: CGFloat
) -> AnyView {
    AnyView(
        content
            .background(fill, in: flxRR(radius))
            .overlay {
                flxRR(radius)
                    .strokeBorder(border, lineWidth: lineWidth)
            }
    )
}

@inline(never)
internal func _flxCapsuleSurface(
    _ content: AnyView,
    fill: Color,
    border: Color,
    lineWidth: CGFloat
) -> AnyView {
    AnyView(
        content
            .background(fill)
            .overlay {
                Capsule(style: .circular)
                    .stroke(border, lineWidth: lineWidth * 2)
            }
            .clipShape(Capsule(style: .circular))
    )
}

@inline(never)
internal func _flxBg(_ content: AnyView, fill: Color, radius: CGFloat) -> AnyView {
    AnyView(content.background(fill, in: flxRR(radius)))
}

@inline(never)
internal func _flxCapsuleBg(_ content: AnyView, fill: Color) -> AnyView {
    AnyView(content.background(fill, in: Capsule()))
}

extension AnyView {
    @inline(__always) func ltrTechnicalField() -> AnyView { _flxLtrTechnical(self) }
    @inline(__always) func craftElevatedCard(palette: FlxCraftPalette, cornerRadius: CGFloat = 12) -> AnyView {
        _flxElevatedCard(self, palette: palette, cornerRadius: cornerRadius)
    }
    @inline(__always) func craftBoxSurface(fill: Color, border: Color, radius: CGFloat = 8, lineWidth: CGFloat = 0.5) -> AnyView {
        _flxBoxSurface(self, fill: fill, border: border, radius: radius, lineWidth: lineWidth)
    }
    @inline(__always) func craftCapsuleSurface(fill: Color, border: Color, lineWidth: CGFloat = 0.5) -> AnyView {
        _flxCapsuleSurface(self, fill: fill, border: border, lineWidth: lineWidth)
    }
    @inline(__always) func craftBg(_ fill: Color, radius: CGFloat) -> AnyView { _flxBg(self, fill: fill, radius: radius) }
    @inline(__always) func craftCapsuleBg(_ fill: Color) -> AnyView { _flxCapsuleBg(self, fill: fill) }
}

extension View {
    /// Forces strict Left-to-Right isolation for network/numeric strings in RTL locales.
    func ltrTechnicalField() -> AnyView {
        _flxLtrTechnical(AnyView(self))
    }

    func craftElevatedCard(palette: FlxCraftPalette, cornerRadius: CGFloat = 12) -> AnyView {
        _flxElevatedCard(AnyView(self), palette: palette, cornerRadius: cornerRadius)
    }

    func craftBoxSurface(
        fill: Color,
        border: Color,
        radius: CGFloat = 8,
        lineWidth: CGFloat = 0.5
    ) -> AnyView {
        _flxBoxSurface(AnyView(self), fill: fill, border: border, radius: radius, lineWidth: lineWidth)
    }

    func craftCapsuleSurface(
        fill: Color,
        border: Color,
        lineWidth: CGFloat = 0.5
    ) -> AnyView {
        _flxCapsuleSurface(AnyView(self), fill: fill, border: border, lineWidth: lineWidth)
    }

    func craftBg(_ fill: Color, radius: CGFloat) -> AnyView {
        _flxBg(AnyView(self), fill: fill, radius: radius)
    }

    func craftCapsuleBg(_ fill: Color) -> AnyView {
        _flxCapsuleBg(AnyView(self), fill: fill)
    }
}

func craftConnectionDotColor(
    phase: DaemonConnectionPhase,
    isSysProxyEnabled: Bool,
    palette: FlxCraftPalette
) -> Color {
    switch phase {
    case .connected:
        return isSysProxyEnabled ? palette.statusGreen : palette.textTertiary
    case .connecting, .reconnecting:
        return palette.statusAmber
    case .offline:
        return palette.statusRed
    }
}

/// Muted 3-tier latency semantics (`> 0 && < 80 ms` emerald, `< 220 ms` amber, `>= 220 ms` red;
/// `timeout` uses restrained low-saturation warm gray-rose; `untested` or `<= 0` strictly neutral gray).
func craftLatencyColor(for display: NodeLatencyDisplay, palette: FlxCraftPalette) -> Color {
    switch display {
    case .measured(let ms):
        guard ms > 0 else { return palette.textTertiary }
        if ms < 80 {
            return palette.statusGreen
        } else if ms < 220 {
            return palette.statusAmber
        } else {
            return palette.statusRed
        }
    case .timeout:
        return palette.timeoutText
    case .untested:
        return palette.textTertiary
    }
}

@MainActor
func latencyText(for display: NodeLatencyDisplay, localeStore: GlobalLocaleStore) -> String {
    switch display {
    case .measured(let ms):
        return ms > 0 ? "\(ms) ms" : "—"
    case .timeout:
        return localeStore.ui("nodes.timeout")
    case .untested:
        return "—"
    }
}
