// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

extension FlxRGBA {
    var swiftUIColor: Color {
        Color(.sRGB, red: r, green: g, blue: b, opacity: a)
    }

    var nsColor: NSColor {
        NSColor(srgbRed: CGFloat(r), green: CGFloat(g), blue: CGFloat(b), alpha: CGFloat(a))
    }
}

extension SolidTheme {
    var swiftUIColorScheme: ColorScheme {
        colorScheme == .light ? .light : .dark
    }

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

    /// AppKit `NSWindow.appearance` target for zero-FOUC window chrome synchronization.
    var windowAppearance: NSAppearance? {
        switch self {
        case .system: return nil
        case .light: return SolidTheme.light.nsAppearance
        case .dark: return SolidTheme.dark.nsAppearance
        }
    }
}

extension View {
    /// Forces strict Left-to-Right isolation for network/numeric strings in RTL locales.
    func ltrTechnicalField() -> some View {
        self.environment(\.layoutDirection, .leftToRight)
    }
}

/// Crisp Apple-native pill switch that renders identically in live macOS windows and 2x Retina snapshots.
struct MacSwitchToggle: View {
    let isOn: Bool
    let palette: FlxThemePalette
    var compact: Bool = false
    var isDisabled: Bool = false
    let onToggle: (Bool) -> Void

    var body: some View {
        let width: CGFloat = compact ? 38 : 48
        let height: CGFloat = compact ? 22 : 28
        let thumb: CGFloat = compact ? 18 : 24
        let trackFill = isOn
            ? (palette.colorScheme == .dark
                ? Color(.sRGB, red: 0.19, green: 0.82, blue: 0.35, opacity: 1.0)
                : Color(.sRGB, red: 0.20, green: 0.78, blue: 0.35, opacity: 1.0))
            : (palette.colorScheme == .dark
                ? Color.white.opacity(0.18)
                : Color.black.opacity(0.14))

        Button {
            onToggle(!isOn)
        } label: {
            ZStack(alignment: isOn ? .trailing : .leading) {
                Capsule()
                    .fill(trackFill)
                    .frame(width: width, height: height)
                Circle()
                    .fill(Color.white)
                    .frame(width: thumb, height: thumb)
                    .shadow(color: Color.black.opacity(0.18), radius: 1.5, x: 0, y: 1)
                    .padding(2)
            }
            .contentShape(Rectangle())
            .animation(.easeOut(duration: 0.16), value: isOn)
        }
        .buttonStyle(.plain)
        .disabled(isDisabled)
        .opacity(isDisabled ? 0.6 : 1.0)
    }
}

/// Color mapping for node latency readouts:
/// `< 100 ms` emerald green, `100...300 ms` amber, `> 300 ms` / timeout soft red, untested muted.
func latencyColor(for display: NodeLatencyDisplay, palette: FlxThemePalette) -> Color {
    switch display {
    case .measured(let ms):
        if ms < 100 {
            return palette.statusSuccess.swiftUIColor
        } else if ms <= 300 {
            return palette.statusAmber.swiftUIColor
        } else {
            return palette.statusDanger.swiftUIColor
        }
    case .timeout:
        return palette.statusDanger.swiftUIColor
    case .untested:
        return palette.textMuted.swiftUIColor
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
