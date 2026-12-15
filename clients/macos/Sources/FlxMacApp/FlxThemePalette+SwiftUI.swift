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

/// Exact `lux-ui-design` RSI #18 pure neutral charcoal dark palette + clean studio light palette:
/// - Light: `#F4F5F7` rail, `#FAFAFB` list, `#F8F9FA` stage, `#FFFFFF` cards, `#0F9D6E` sole accent
/// - Dark: `#171717` rail/list, `#121212` stage, `#1E1E1E` cards, `#242424` elevated/popover (R=G=B, |B-R|<=1, non-black)
struct FlxCraftPalette {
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
    let badgeFill: Color
    let badgeBorder: Color
    let trackFill: Color
    let thumbFill: Color
    let textPrimary: Color
    let textSecondary: Color
    let textTertiary: Color
    let accent: Color
    let accentHover: Color
    let statusGreen: Color
    let statusAmber: Color
    let statusRed: Color
    let chartGreen: Color
    let popoverSurface: Color

    static let dark = FlxCraftPalette(
        isDark: true,
        rail: Color(hex: 0x171717),
        listColumn: Color(hex: 0x171717),
        stage: Color(hex: 0x121212),
        stageNSColor: NSColor(srgbRed: 18 / 255, green: 18 / 255, blue: 18 / 255, alpha: 1),
        cardSurface: Color(hex: 0x1E1E1E),
        cardSecondary: Color(hex: 0x242424),
        cardBorder: Color.white.opacity(0.08),
        hairline: Color.white.opacity(0.075),
        rowSelectedFill: Color.white.opacity(0.09),
        rowHoverFill: Color.white.opacity(0.055),
        inputFill: Color(hex: 0x1C1C1C),
        chipInactiveFill: Color.white.opacity(0.06),
        chipActiveFill: Color(hex: 0xF2F2F2),
        chipActiveText: Color(hex: 0x181818),
        badgeFill: Color.white.opacity(0.06),
        badgeBorder: Color.white.opacity(0.08),
        trackFill: Color(hex: 0x1A1A1A),
        thumbFill: Color(hex: 0x2A2A2A),
        textPrimary: Color(hex: 0xF2F2F2),
        textSecondary: Color(hex: 0xA1A1A1),
        textTertiary: Color(hex: 0x737373),
        accent: Color(hex: 0x10B981),
        accentHover: Color(hex: 0x059669),
        statusGreen: Color(hex: 0x10B981),
        statusAmber: Color(hex: 0xF59E0B),
        statusRed: Color(hex: 0xF87171),
        chartGreen: Color(hex: 0x10B981),
        popoverSurface: Color(hex: 0x242424)
    )

    static let light = FlxCraftPalette(
        isDark: false,
        rail: Color(hex: 0xF4F5F7),
        listColumn: Color(hex: 0xFAFAFB),
        stage: Color(hex: 0xF8F9FA),
        stageNSColor: NSColor(srgbRed: 248 / 255, green: 249 / 255, blue: 250 / 255, alpha: 1),
        cardSurface: Color(hex: 0xFFFFFF),
        cardSecondary: Color(hex: 0xF1F3F5),
        cardBorder: Color(hex: 0x0F172A, alpha: 0.08),
        hairline: Color(hex: 0x0F172A, alpha: 0.06),
        rowSelectedFill: Color(hex: 0x0F172A, alpha: 0.068),
        rowHoverFill: Color(hex: 0x0F172A, alpha: 0.034),
        inputFill: Color(hex: 0xF1F3F5),
        chipInactiveFill: Color(hex: 0x0F172A, alpha: 0.048),
        chipActiveFill: Color(hex: 0x111827),
        chipActiveText: Color(hex: 0xFFFFFF),
        badgeFill: Color(hex: 0x0F172A, alpha: 0.04),
        badgeBorder: Color(hex: 0x0F172A, alpha: 0.08),
        trackFill: Color(hex: 0xF1F3F5),
        thumbFill: Color(hex: 0xFFFFFF),
        textPrimary: Color(hex: 0x0F172A),
        textSecondary: Color(hex: 0x475569),
        textTertiary: Color(hex: 0x5B6778),
        accent: Color(hex: 0x0F9D6E),
        accentHover: Color(hex: 0x0B875E),
        statusGreen: Color(hex: 0x0F9D6E),
        statusAmber: Color(hex: 0xD97706),
        statusRed: Color(hex: 0xE5484D),
        chartGreen: Color(hex: 0x0F9D6E),
        popoverSurface: Color(hex: 0xFAFAFB)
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

/// Crisp emo / mgo card surface: pure fill + `0.5 pt` control hairline border, zero card-in-card nesting.
struct CraftElevatedCardModifier: ViewModifier {
    let palette: FlxCraftPalette
    let cornerRadius: CGFloat

    func body(content: Content) -> some View {
        content
            .background {
                RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
                    .fill(palette.cardSurface)
                    .shadow(
                        color: palette.isDark ? .clear : Color(hex: 0x0F172A, alpha: 0.025),
                        radius: 2,
                        x: 0,
                        y: 1
                    )
            }
            .overlay {
                RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
                    .strokeBorder(palette.cardBorder, lineWidth: 0.5)
            }
    }
}

extension View {
    /// Forces strict Left-to-Right isolation for network/numeric strings in RTL locales.
    func ltrTechnicalField() -> AnyView {
        AnyView(AnyView(self).environment(\.layoutDirection, .leftToRight))
    }

    func craftElevatedCard(palette: FlxCraftPalette, cornerRadius: CGFloat = 12) -> AnyView {
        AnyView(AnyView(self).modifier(CraftElevatedCardModifier(palette: palette, cornerRadius: cornerRadius)))
    }

    func craftBoxSurface(
        fill: Color,
        border: Color,
        radius: CGFloat = 8,
        lineWidth: CGFloat = 0.5
    ) -> AnyView {
        AnyView(
            AnyView(self)
                .background(fill, in: RoundedRectangle(cornerRadius: radius, style: .continuous))
                .overlay {
                    RoundedRectangle(cornerRadius: radius, style: .continuous)
                        .strokeBorder(border, lineWidth: lineWidth)
                }
        )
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

/// Muted 3-tier latency semantics (`< 80 ms` emerald, `< 220 ms` amber, `>= 220 ms` / timeout red).
func craftLatencyColor(for display: NodeLatencyDisplay, palette: FlxCraftPalette) -> Color {
    switch display {
    case .measured(let ms):
        if ms < 80 {
            return palette.statusGreen
        } else if ms < 220 {
            return palette.statusAmber
        } else {
            return palette.statusRed
        }
    case .timeout:
        return palette.statusRed
    case .untested:
        return palette.textTertiary
    }
}

func latencyText(for display: NodeLatencyDisplay, localeStore: GlobalLocaleStore) -> String {
    switch display {
    case .measured(let ms):
        return "\(ms) ms"
    case .timeout:
        return localeStore.ui("nodes.timeout")
    case .untested:
        return "—"
    }
}
