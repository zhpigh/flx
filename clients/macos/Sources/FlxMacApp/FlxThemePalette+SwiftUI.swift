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
    /// SwiftUI color scheme matching `design/tokens/tokens.json` (`light` vs `dark`).
    var swiftUIColorScheme: ColorScheme {
        colorScheme == .light ? .light : .dark
    }

    /// AppKit appearance name matching `light`/`warm-paper` -> `.aqua`, `dark`/`midnight`/`high-contrast` -> `.darkAqua`.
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
        case .system:
            return nil
        case .light, .warmPaper:
            return .light
        case .dark, .midnight, .highContrast:
            return .dark
        }
    }

    /// AppKit `NSWindow.appearance` target for zero-FOUC window chrome synchronization.
    /// Returns `.aqua` for `light`/`warm-paper`, `.darkAqua` for `dark`/`midnight`/`high-contrast`,
    /// and `nil` (inherit system) for `.system`.
    var windowAppearance: NSAppearance? {
        switch self {
        case .system:
            return nil
        case .light, .warmPaper:
            return SolidTheme.light.nsAppearance
        case .dark, .midnight, .highContrast:
            return SolidTheme.dark.nsAppearance
        }
    }

    /// Preview palette for rendering a geometric theme swatch in selectors.
    func previewPalette(systemAppearance: EffectiveAppearance) -> FlxThemePalette {
        FlxThemePalette.palette(for: resolve(systemAppearance: systemAppearance))
    }
}

extension View {
    /// Forces strict Left-to-Right isolation for technical fields (IPs, ports, URLs, CIDRs, ISO codes)
    /// so RTL locales (`ar`, `he`, `fa`, `ur`) never reverse network identifiers.
    func ltrTechnicalField() -> some View {
        self.environment(\.layoutDirection, .leftToRight)
    }
}
