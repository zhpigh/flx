// SPDX-License-Identifier: Apache-2.0

import Foundation

/// RGBA color value in sRGB space matching `design/tokens/tokens.json` 1:1.
public struct FlxRGBA: Equatable, Sendable {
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

/// Semantic color palette mirroring `design/tokens/tokens.json` across all 5 solid themes.
public struct FlxThemePalette: Equatable, Sendable {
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

    /// Studio Light (`#FFFFFF` canvas, `#F7F8FA` sidebar, WCAG-compliant secondary & muted ink).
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

    /// Linear Obsidian (`#111316` canvas, `#16181D` sidebar, `#1C1F26` elevated card).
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

    /// Midnight Slate (`#0B101B` canvas, `#101726` sidebar, `#162033` elevated, `#60A5FA` accent).
    public static let midnight = FlxThemePalette(
        theme: .midnight,
        colorScheme: .dark,
        bgCanvas: FlxRGBA(hex: 0x0B101B),
        bgSidebar: FlxRGBA(hex: 0x101726),
        bgSubtle: FlxRGBA(hex: 0x162033),
        bgElevated: FlxRGBA(hex: 0x162033),
        bgRaised: FlxRGBA(hex: 0x1F2D45),
        bgPopover: FlxRGBA(hex: 0x101726, alpha: 0.94),
        borderHairline: FlxRGBA(hex: 0xFFFFFF, alpha: 0.09),
        borderStrong: FlxRGBA(hex: 0xFFFFFF, alpha: 0.18),
        textPrimary: FlxRGBA(hex: 0xECF2FF),
        textSecondary: FlxRGBA(hex: 0xA8B7D1),
        textMuted: FlxRGBA(hex: 0x8698B8),
        accent: FlxRGBA(hex: 0x60A5FA),
        accentHover: FlxRGBA(hex: 0x83BCFC),
        accentSubtle: FlxRGBA(hex: 0x60A5FA, alpha: 0.15),
        accentContrast: FlxRGBA(hex: 0x08101D),
        statusSuccess: FlxRGBA(hex: 0x4ADE80),
        statusSuccessSubtle: FlxRGBA(hex: 0x4ADE80, alpha: 0.14),
        statusDanger: FlxRGBA(hex: 0xF87171),
        statusDangerSubtle: FlxRGBA(hex: 0xF87171, alpha: 0.16),
        statusAmber: FlxRGBA(hex: 0xFBBF24),
        statusAmberSubtle: FlxRGBA(hex: 0xFBBF24, alpha: 0.15)
    )

    /// Warm Alabaster (`#F7F4EE` canvas, `#EFEAE0` sidebar, `#E7E1D5` elevated, `#2459C8` accent).
    public static let warmPaper = FlxThemePalette(
        theme: .warmPaper,
        colorScheme: .light,
        bgCanvas: FlxRGBA(hex: 0xF7F4EE),
        bgSidebar: FlxRGBA(hex: 0xEFEAE0),
        bgSubtle: FlxRGBA(hex: 0xECE6DA),
        bgElevated: FlxRGBA(hex: 0xE7E1D5),
        bgRaised: FlxRGBA(hex: 0xDDD5C6),
        bgPopover: FlxRGBA(hex: 0xF7F4EE, alpha: 0.94),
        borderHairline: FlxRGBA(hex: 0x18140E, alpha: 0.09),
        borderStrong: FlxRGBA(hex: 0x18140E, alpha: 0.18),
        textPrimary: FlxRGBA(hex: 0x1B1814),
        textSecondary: FlxRGBA(hex: 0x4F483E),
        textMuted: FlxRGBA(hex: 0x615A4F),
        accent: FlxRGBA(hex: 0x2459C8),
        accentHover: FlxRGBA(hex: 0x1D49A6),
        accentSubtle: FlxRGBA(hex: 0x2459C8, alpha: 0.11),
        accentContrast: FlxRGBA(hex: 0xFFFFFF),
        statusSuccess: FlxRGBA(hex: 0x166534),
        statusSuccessSubtle: FlxRGBA(hex: 0x166534, alpha: 0.11),
        statusDanger: FlxRGBA(hex: 0xB91C1C),
        statusDangerSubtle: FlxRGBA(hex: 0xB91C1C, alpha: 0.11),
        statusAmber: FlxRGBA(hex: 0x9A4E04),
        statusAmberSubtle: FlxRGBA(hex: 0x9A4E04, alpha: 0.12)
    )

    /// High-Contrast (`#000000` canvas, `#0A0D12` sidebar, `#141922` elevated, `#7CC4FF` accent).
    public static let highContrast = FlxThemePalette(
        theme: .highContrast,
        colorScheme: .dark,
        bgCanvas: FlxRGBA(hex: 0x000000),
        bgSidebar: FlxRGBA(hex: 0x0A0D12),
        bgSubtle: FlxRGBA(hex: 0x141922),
        bgElevated: FlxRGBA(hex: 0x141922),
        bgRaised: FlxRGBA(hex: 0x222A38),
        bgPopover: FlxRGBA(hex: 0x0A0D12, alpha: 0.97),
        borderHairline: FlxRGBA(hex: 0xFFFFFF, alpha: 0.34),
        borderStrong: FlxRGBA(hex: 0xFFFFFF, alpha: 0.68),
        textPrimary: FlxRGBA(hex: 0xFFFFFF),
        textSecondary: FlxRGBA(hex: 0xD8E1EE),
        textMuted: FlxRGBA(hex: 0xB4C2D6),
        accent: FlxRGBA(hex: 0x7CC4FF),
        accentHover: FlxRGBA(hex: 0xA5D7FF),
        accentSubtle: FlxRGBA(hex: 0x7CC4FF, alpha: 0.22),
        accentContrast: FlxRGBA(hex: 0x000000),
        statusSuccess: FlxRGBA(hex: 0x5CE67A),
        statusSuccessSubtle: FlxRGBA(hex: 0x5CE67A, alpha: 0.22),
        statusDanger: FlxRGBA(hex: 0xFF7B82),
        statusDangerSubtle: FlxRGBA(hex: 0xFF7B82, alpha: 0.22),
        statusAmber: FlxRGBA(hex: 0xFFD15C),
        statusAmberSubtle: FlxRGBA(hex: 0xFFD15C, alpha: 0.22)
    )

    public static func palette(for theme: SolidTheme) -> FlxThemePalette {
        switch theme {
        case .light: return .light
        case .dark: return .dark
        case .midnight: return .midnight
        case .warmPaper: return .warmPaper
        case .highContrast: return .highContrast
        }
    }

    public static func palette(for appearance: EffectiveAppearance) -> FlxThemePalette {
        appearance == .dark ? .dark : .light
    }
}

/// Six-mode theme controller (`system | light | dark | midnight | warm-paper | high-contrast`).
/// Persists strictly the user's preference; runtime OS appearance changes
/// NEVER overwrite a persisted `.system` preference.
public final class ThemeController: ObservableObject {
    public static let storageKey = "flx.themeMode"

    @Published public private(set) var preference: ThemePreference
    @Published public private(set) var systemAppearance: EffectiveAppearance

    private let defaults: UserDefaults

    public init(
        defaults: UserDefaults = .standard,
        systemAppearance: EffectiveAppearance = .light
    ) {
        self.defaults = defaults
        self.systemAppearance = systemAppearance
        if let raw = defaults.string(forKey: Self.storageKey),
           let parsed = ThemePreference(rawValue: raw) {
            self.preference = parsed
        } else {
            self.preference = .system
        }
    }

    /// Resolved concrete solid theme without mutating a persisted `.system` preference.
    public var resolvedTheme: SolidTheme {
        preference.resolve(systemAppearance: systemAppearance)
    }

    /// Underlying light/dark color scheme (`.light` for `light`/`warm-paper`, `.dark` for `dark`/`midnight`/`high-contrast`).
    public var effectiveAppearance: EffectiveAppearance {
        resolvedTheme.colorScheme
    }

    public var palette: FlxThemePalette {
        FlxThemePalette.palette(for: resolvedTheme)
    }

    /// Update and immediately persist six-mode preference.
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
