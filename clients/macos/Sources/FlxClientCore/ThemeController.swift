// SPDX-License-Identifier: Apache-2.0

import Foundation

/// RGBA color value in sRGB space matching `design/tokens/tokens.json` exactly.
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
}

/// Semantic color palette mirroring `design/tokens/tokens.json` Light & Obsidian Dark.
public struct FlxThemePalette: Equatable, Sendable {
    public let bgCanvas: FlxRGBA
    public let bgSidebar: FlxRGBA
    public let bgSubtle: FlxRGBA
    public let bgElevated: FlxRGBA
    public let bgRaised: FlxRGBA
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

    /// Light Mode palette (`#FFFFFF` canvas, `#F7F8FA` rail, `#F2F3F5` capsule, `rgba(0,0,0,0.07)` hairline).
    public static let light = FlxThemePalette(
        bgCanvas: FlxRGBA(hex: 0xFFFFFF),
        bgSidebar: FlxRGBA(hex: 0xF7F8FA),
        bgSubtle: FlxRGBA(hex: 0xF2F3F5),
        bgElevated: FlxRGBA(hex: 0xFFFFFF),
        bgRaised: FlxRGBA(hex: 0xECEEF2),
        borderHairline: FlxRGBA(hex: 0x000000, alpha: 0.07),
        borderStrong: FlxRGBA(hex: 0x000000, alpha: 0.14),
        textPrimary: FlxRGBA(hex: 0x111316),
        textSecondary: FlxRGBA(hex: 0x5E6470),
        textMuted: FlxRGBA(hex: 0x8A909E),
        accent: FlxRGBA(hex: 0x2F6FEB),
        accentHover: FlxRGBA(hex: 0x255ED0),
        accentSubtle: FlxRGBA(hex: 0x2F6FEB, alpha: 0.10),
        accentContrast: FlxRGBA(hex: 0xFFFFFF),
        statusSuccess: FlxRGBA(hex: 0x15803D),
        statusSuccessSubtle: FlxRGBA(hex: 0x15803D, alpha: 0.10),
        statusDanger: FlxRGBA(hex: 0xE5484D),
        statusDangerSubtle: FlxRGBA(hex: 0xE5484D, alpha: 0.10),
        statusAmber: FlxRGBA(hex: 0xD97706),
        statusAmberSubtle: FlxRGBA(hex: 0xD97706, alpha: 0.11)
    )

    /// Obsidian Dark palette (`#111316` canvas, `#16181D` rail, `#1C1F26` card, `rgba(255,255,255,0.08)` hairline).
    public static let dark = FlxThemePalette(
        bgCanvas: FlxRGBA(hex: 0x111316),
        bgSidebar: FlxRGBA(hex: 0x16181D),
        bgSubtle: FlxRGBA(hex: 0x1C1F26),
        bgElevated: FlxRGBA(hex: 0x1C1F26),
        bgRaised: FlxRGBA(hex: 0x272B35),
        borderHairline: FlxRGBA(hex: 0xFFFFFF, alpha: 0.08),
        borderStrong: FlxRGBA(hex: 0xFFFFFF, alpha: 0.15),
        textPrimary: FlxRGBA(hex: 0xF2F4F8),
        textSecondary: FlxRGBA(hex: 0x8C93A1),
        textMuted: FlxRGBA(hex: 0x636A78),
        accent: FlxRGBA(hex: 0x58A6FF),
        accentHover: FlxRGBA(hex: 0x79B8FF),
        accentSubtle: FlxRGBA(hex: 0x58A6FF, alpha: 0.14),
        accentContrast: FlxRGBA(hex: 0x0C1118),
        statusSuccess: FlxRGBA(hex: 0x3FB950),
        statusSuccessSubtle: FlxRGBA(hex: 0x3FB950, alpha: 0.14),
        statusDanger: FlxRGBA(hex: 0xE5484D),
        statusDangerSubtle: FlxRGBA(hex: 0xE5484D, alpha: 0.16),
        statusAmber: FlxRGBA(hex: 0xF59E0B),
        statusAmberSubtle: FlxRGBA(hex: 0xF59E0B, alpha: 0.15)
    )

    public static func palette(for appearance: EffectiveAppearance) -> FlxThemePalette {
        appearance == .dark ? .dark : .light
    }
}

/// Tri-state theme controller (`system | light | dark`).
/// Persists strictly the user's tri-state preference; runtime OS appearance changes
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

    /// Derived runtime appearance without mutating persisted `.system`.
    public var effectiveAppearance: EffectiveAppearance {
        switch preference {
        case .system: return systemAppearance
        case .light: return .light
        case .dark: return .dark
        }
    }

    public var palette: FlxThemePalette {
        FlxThemePalette.palette(for: effectiveAppearance)
    }

    /// Update and immediately persist tri-state preference (`system | light | dark`).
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
