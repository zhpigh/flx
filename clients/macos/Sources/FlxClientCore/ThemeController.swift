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

    /// Studio Light (`#FFFFFF` canvas, `#F7F8FA` sidebar, WCAG-compliant ink).
    public static let light = FlxThemePalette(
        theme: .light,
        colorScheme: .light,
        bgCanvas: FlxRGBA(hex: 0xFFFFFF),
        bgSidebar: FlxRGBA(hex: 0xF7F8FA),
        bgSubtle: FlxRGBA(hex: 0xF2F3F5),
        bgElevated: FlxRGBA(hex: 0xFFFFFF),
        bgRaised: FlxRGBA(hex: 0xECEEF2),
        bgPopover: FlxRGBA(hex: 0xFFFFFF, alpha: 0.92),
        borderHairline: FlxRGBA(hex: 0x000000, alpha: 0.07),
        borderStrong: FlxRGBA(hex: 0x000000, alpha: 0.14),
        textPrimary: FlxRGBA(hex: 0x111316),
        textSecondary: FlxRGBA(hex: 0x4B515E),
        textMuted: FlxRGBA(hex: 0x626876),
        accent: FlxRGBA(hex: 0x2F6FEB),
        accentHover: FlxRGBA(hex: 0x255ED0),
        accentSubtle: FlxRGBA(hex: 0x2F6FEB, alpha: 0.10),
        accentContrast: FlxRGBA(hex: 0xFFFFFF),
        statusSuccess: FlxRGBA(hex: 0x15803D),
        statusSuccessSubtle: FlxRGBA(hex: 0x15803D, alpha: 0.10),
        statusDanger: FlxRGBA(hex: 0xC93137),
        statusDangerSubtle: FlxRGBA(hex: 0xC93137, alpha: 0.10),
        statusAmber: FlxRGBA(hex: 0xB45309),
        statusAmberSubtle: FlxRGBA(hex: 0xB45309, alpha: 0.11)
    )

    /// Linear Obsidian Dark (`#111316` canvas, `#16181D` sidebar, `#1C1F26` elevated card).
    public static let dark = FlxThemePalette(
        theme: .dark,
        colorScheme: .dark,
        bgCanvas: FlxRGBA(hex: 0x111316),
        bgSidebar: FlxRGBA(hex: 0x16181D),
        bgSubtle: FlxRGBA(hex: 0x1C1F26),
        bgElevated: FlxRGBA(hex: 0x1C1F26),
        bgRaised: FlxRGBA(hex: 0x272B35),
        bgPopover: FlxRGBA(hex: 0x1C1F26, alpha: 0.92),
        borderHairline: FlxRGBA(hex: 0xFFFFFF, alpha: 0.08),
        borderStrong: FlxRGBA(hex: 0xFFFFFF, alpha: 0.15),
        textPrimary: FlxRGBA(hex: 0xF2F4F8),
        textSecondary: FlxRGBA(hex: 0x9FA7B5),
        textMuted: FlxRGBA(hex: 0x838B9A),
        accent: FlxRGBA(hex: 0x58A6FF),
        accentHover: FlxRGBA(hex: 0x79B8FF),
        accentSubtle: FlxRGBA(hex: 0x58A6FF, alpha: 0.14),
        accentContrast: FlxRGBA(hex: 0x0C1118),
        statusSuccess: FlxRGBA(hex: 0x3FB950),
        statusSuccessSubtle: FlxRGBA(hex: 0x3FB950, alpha: 0.14),
        statusDanger: FlxRGBA(hex: 0xF87171),
        statusDangerSubtle: FlxRGBA(hex: 0xF87171, alpha: 0.16),
        statusAmber: FlxRGBA(hex: 0xF59E0B),
        statusAmberSubtle: FlxRGBA(hex: 0xF59E0B, alpha: 0.15)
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
