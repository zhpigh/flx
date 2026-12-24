// SPDX-License-Identifier: Apache-2.0

import AppKit
import Foundation

#if !FLX_LEAN_RELEASE
/// RGBA color value in sRGB space matching `design/tokens/tokens.json` 1:1.
public struct FlxRGBA: FlxTestEquatable {
    public let r: Double
    public let g: Double
    public let b: Double
    public let a: Double
    public let hexDescription: String

    public init(hex: UInt32, alpha: Double = 1.0) {
        self.r = Double((hex >> 16) & 0xFF) / 255.0
        self.g = Double((hex >> 8) & 0xFF) / 255.0
        self.b = Double(hex & 0xFF) / 255.0
        self.a = alpha
        self.hexDescription = String(format: "#%06X", hex)
    }

    /// Relative luminance per WCAG 2.1 sRGB formula.
    public var relativeLuminance: Double {
        func linearize(_ channel: Double) -> Double {
            channel <= 0.03928
                ? channel / 12.92
                : pow((channel + 0.055) / 1.055, 2.4)
        }
        return 0.2126 * linearize(r) + 0.7152 * linearize(g) + 0.0722 * linearize(b)
    }

    /// WCAG 2.1 contrast ratio against an opaque background color.
    public func wcagContrastRatio(against background: FlxRGBA) -> Double {
        let lighter = max(relativeLuminance, background.relativeLuminance)
        let darker = min(relativeLuminance, background.relativeLuminance)
        return (lighter + 0.05) / (darker + 0.05)
    }
}

/// Polished Apple-native semantic color palette for Light and Dark appearance.
public struct FlxThemePalette: FlxTestEquatable {
    public let theme: SolidTheme
    public let colorScheme: EffectiveAppearance
    public let bgCanvas: FlxRGBA
    public let bgSidebar: FlxRGBA
    public let bgSubtle: FlxRGBA
    public let bgElevated: FlxRGBA
    public let bgRaised: FlxRGBA
    public let bgPopover: FlxRGBA
    public let borderHairline: FlxRGBA
    public let borderStrong: FlxRGBA
    public let textPrimary: FlxRGBA
    public let textSecondary: FlxRGBA
    public let textMuted: FlxRGBA
    public let accent: FlxRGBA
    public let accentHover: FlxRGBA
    public let accentSubtle: FlxRGBA
    public let accentContrast: FlxRGBA
    public let statusSuccess: FlxRGBA
    public let statusSuccessSubtle: FlxRGBA
    public let statusDanger: FlxRGBA
    public let statusDangerSubtle: FlxRGBA
    public let statusAmber: FlxRGBA
    public let statusAmberSubtle: FlxRGBA

    /// V1 Pure-Neutral Light (`#ECECEC` canvas, `#F8F8F8` sidebar, `#FFFFFF` card, `#111111` ink).
    public static let light = FlxThemePalette(
        theme: .light,
        colorScheme: .light,
        bgCanvas: FlxRGBA(hex: 0xECECEC),
        bgSidebar: FlxRGBA(hex: 0xF8F8F8),
        bgSubtle: FlxRGBA(hex: 0xF5F5F5),
        bgElevated: FlxRGBA(hex: 0xFFFFFF),
        bgRaised: FlxRGBA(hex: 0xE9E9E9),
        bgPopover: FlxRGBA(hex: 0xFFFFFF),
        borderHairline: FlxRGBA(hex: 0x000000, alpha: 0.145),
        borderStrong: FlxRGBA(hex: 0x000000, alpha: 0.24),
        textPrimary: FlxRGBA(hex: 0x111111),
        textSecondary: FlxRGBA(hex: 0x474747),
        textMuted: FlxRGBA(hex: 0x666666),
        accent: FlxRGBA(hex: 0x111111),
        accentHover: FlxRGBA(hex: 0x000000),
        accentSubtle: FlxRGBA(hex: 0x000000, alpha: 0.08),
        accentContrast: FlxRGBA(hex: 0xFFFFFF),
        statusSuccess: FlxRGBA(hex: 0x157A4B),
        statusSuccessSubtle: FlxRGBA(hex: 0x157A4B, alpha: 0.12),
        statusDanger: FlxRGBA(hex: 0xC92A2A),
        statusDangerSubtle: FlxRGBA(hex: 0xC92A2A, alpha: 0.12),
        statusAmber: FlxRGBA(hex: 0xA85400),
        statusAmberSubtle: FlxRGBA(hex: 0xA85400, alpha: 0.12)
    )

    /// V1 Pure-Neutral Dark (`#0A0A0A` canvas, `#131313` sidebar, `#171717` card, `#F5F5F5` ink).
    public static let dark = FlxThemePalette(
        theme: .dark,
        colorScheme: .dark,
        bgCanvas: FlxRGBA(hex: 0x0A0A0A),
        bgSidebar: FlxRGBA(hex: 0x131313),
        bgSubtle: FlxRGBA(hex: 0x111111),
        bgElevated: FlxRGBA(hex: 0x171717),
        bgRaised: FlxRGBA(hex: 0x222222),
        bgPopover: FlxRGBA(hex: 0x171717),
        borderHairline: FlxRGBA(hex: 0xFFFFFF, alpha: 0.15),
        borderStrong: FlxRGBA(hex: 0xFFFFFF, alpha: 0.25),
        textPrimary: FlxRGBA(hex: 0xF5F5F5),
        textSecondary: FlxRGBA(hex: 0xB2B2B2),
        textMuted: FlxRGBA(hex: 0x8C8C8C),
        accent: FlxRGBA(hex: 0xF5F5F5),
        accentHover: FlxRGBA(hex: 0xFFFFFF),
        accentSubtle: FlxRGBA(hex: 0xFFFFFF, alpha: 0.085),
        accentContrast: FlxRGBA(hex: 0x0B0B0B),
        statusSuccess: FlxRGBA(hex: 0x3DD68C),
        statusSuccessSubtle: FlxRGBA(hex: 0x3DD68C, alpha: 0.14),
        statusDanger: FlxRGBA(hex: 0xF56565),
        statusDangerSubtle: FlxRGBA(hex: 0xF56565, alpha: 0.14),
        statusAmber: FlxRGBA(hex: 0xF5B82E),
        statusAmberSubtle: FlxRGBA(hex: 0xF5B82E, alpha: 0.14)
    )

    public static func palette(for theme: SolidTheme) -> FlxThemePalette {
        theme == .dark ? .dark : .light
    }

    public static func palette(for appearance: EffectiveAppearance) -> FlxThemePalette {
        appearance == .dark ? .dark : .light
    }
}
#endif

/// Clean three-mode appearance controller (`system | light | dark`).
/// Legacy persisted theme strings (`midnight`, `warm-paper`, `high-contrast`) map cleanly
/// into `.dark` / `.light`. Runtime OS appearance changes NEVER overwrite `.system`.
public final class ThemeController: ObservableObject {
    public static let storageKey = "flx.themeMode"

    @Published public private(set) var preference: ThemePreference
    @Published public private(set) var systemAppearance: EffectiveAppearance

    private let defaults: UserDefaults

    public init(
        defaults: UserDefaults = .standard,
        systemAppearance: EffectiveAppearance = .light,
        initialPreference: ThemePreference? = nil
    ) {
        self.defaults = defaults
        self.systemAppearance = systemAppearance
        if let initialPreference {
            self.preference = initialPreference
        } else if let raw = defaults.string(forKey: Self.storageKey),
                  let parsed = ThemePreference.fromLegacyRawValue(raw) {
            self.preference = parsed
        } else {
            self.preference = .system
        }
    }

    /// Resolved concrete solid theme (`.light` or `.dark`) without mutating `.system`.
    public var resolvedTheme: SolidTheme {
        preference.resolve(systemAppearance: systemAppearance)
    }

    public var effectiveAppearance: EffectiveAppearance {
        resolvedTheme.colorScheme
    }

    #if !FLX_LEAN_RELEASE
    public var palette: FlxThemePalette {
        FlxThemePalette.palette(for: resolvedTheme)
    }
    #endif

    /// Update and immediately persist three-mode appearance preference.
    public func setPreference(_ newPreference: ThemePreference) {
        guard preference != newPreference else { return }
        preference = newPreference
        defaults.set(newPreference.rawValue, forKey: Self.storageKey)
    }

    /// Update observed OS appearance without modifying persisted preference.
    public func updateSystemAppearance(_ appearance: EffectiveAppearance) {
        guard systemAppearance != appearance else { return }
        systemAppearance = appearance
    }

    /// Read persisted value directly from backing store for verification.
    public var persistedRawPreference: String {
        defaults.string(forKey: Self.storageKey) ?? ThemePreference.system.rawValue
    }
}

/// Authoritative macOS system appearance resolver used to track live OS light/dark state
/// for `ThemeController` so `.system` resolves in real time even while an explicit
/// `.light`/`.dark` `NSApp.appearance` override is active.
public enum SystemAppearanceResolver {
    public static func resolveInterfaceStyle(_ style: String?) -> EffectiveAppearance {
        style == "Dark" ? .dark : .light
    }

    public static func resolveAppearance(_ appearance: NSAppearance) -> EffectiveAppearance {
        let match = appearance.bestMatch(from: [.darkAqua, .aqua])
        return match == .darkAqua ? .dark : .light
    }

    public static func currentAppearance(
        app: NSApplication? = NSApp,
        defaults: UserDefaults = .standard
    ) -> EffectiveAppearance {
        if let app, app.appearance == nil {
            return resolveAppearance(app.effectiveAppearance)
        }
        return resolveInterfaceStyle(defaults.string(forKey: "AppleInterfaceStyle"))
    }

    public static func currentTheme(
        app: NSApplication? = NSApp,
        defaults: UserDefaults = .standard
    ) -> SolidTheme {
        dockTheme(for: currentAppearance(app: app, defaults: defaults))
    }

    public static func dockTheme(for systemAppearance: EffectiveAppearance) -> SolidTheme {
        systemAppearance == .dark ? .dark : .light
    }
}
