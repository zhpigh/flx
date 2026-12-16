// SPDX-License-Identifier: Apache-2.0

import Foundation
#if canImport(SwiftUI)
import SwiftUI
#endif

/// Six-theme preference matching flx cross-platform specification.
/// Persisted verbatim as rawValue; `.system` is never overwritten by runtime appearance.
public enum FlxThemeId: String, Codable, CaseIterable, Equatable, Sendable, Identifiable {
    case system = "system"
    case light = "light"
    case dark = "dark"
    case midnight = "midnight"
    case warmPaper = "warm-paper"
    case highContrast = "high-contrast"

    public var id: String { rawValue }
}

/// Immutable sRGB color token.
public struct FlxColorToken: Equatable, Sendable {
    public let hex: String
    public let r: Double
    public let g: Double
    public let b: Double
    public let a: Double

    public init(_ hex: String, alpha: Double = 1.0) {
        self.hex = hex
        self.a = alpha
        let cleaned = hex.hasPrefix("#") ? String(hex.dropFirst()) : hex
        let value = UInt32(cleaned, radix: 16) ?? 0
        self.r = Double((value >> 16) & 0xFF) / 255.0
        self.g = Double((value >> 8) & 0xFF) / 255.0
        self.b = Double(value & 0xFF) / 255.0
    }

    #if canImport(SwiftUI)
    public var color: Color {
        Color(.sRGB, red: r, green: g, blue: b, opacity: a)
    }
    #endif
}

/// Two-layer semantic palette aligned byte-for-byte with `design/tokens/tokens.json`.
public struct FlxIosPalette: Equatable, Sendable {
    public let themeId: FlxThemeId
    public let bgCanvas: FlxColorToken
    public let bgSidebar: FlxColorToken
    public let bgSubtle: FlxColorToken
    public let bgElevated: FlxColorToken
    public let bgRaised: FlxColorToken
    public let borderHairline: FlxColorToken
    public let textPrimary: FlxColorToken
    public let textSecondary: FlxColorToken
    public let accent: FlxColorToken
    public let accentContrast: FlxColorToken
    public let statusSuccess: FlxColorToken
    public let statusDanger: FlxColorToken
    public let statusAmber: FlxColorToken

    public static let light = FlxIosPalette(
        themeId: .light,
        bgCanvas: FlxColorToken("#FFFFFF"),
        bgSidebar: FlxColorToken("#F7F8FA"),
        bgSubtle: FlxColorToken("#F2F3F5"),
        bgElevated: FlxColorToken("#FFFFFF"),
        bgRaised: FlxColorToken("#ECEEF2"),
        borderHairline: FlxColorToken("#000000", alpha: 0.07),
        textPrimary: FlxColorToken("#111316"),
        textSecondary: FlxColorToken("#4B515E"),
        accent: FlxColorToken("#2F6FEB"),
        accentContrast: FlxColorToken("#FFFFFF"),
        statusSuccess: FlxColorToken("#15803D"),
        statusDanger: FlxColorToken("#C93137"),
        statusAmber: FlxColorToken("#B45309")
    )

    public static let dark = FlxIosPalette(
        themeId: .dark,
        bgCanvas: FlxColorToken("#111316"),
        bgSidebar: FlxColorToken("#16181D"),
        bgSubtle: FlxColorToken("#1C1F26"),
        bgElevated: FlxColorToken("#1C1F26"),
        bgRaised: FlxColorToken("#272B35"),
        borderHairline: FlxColorToken("#FFFFFF", alpha: 0.08),
        textPrimary: FlxColorToken("#F2F4F8"),
        textSecondary: FlxColorToken("#9FA7B5"),
        accent: FlxColorToken("#58A6FF"),
        accentContrast: FlxColorToken("#0C1118"),
        statusSuccess: FlxColorToken("#3FB950"),
        statusDanger: FlxColorToken("#F87171"),
        statusAmber: FlxColorToken("#F59E0B")
    )

    public static let midnight = FlxIosPalette(
        themeId: .midnight,
        bgCanvas: FlxColorToken("#000000"),
        bgSidebar: FlxColorToken("#090B0E"),
        bgSubtle: FlxColorToken("#12151B"),
        bgElevated: FlxColorToken("#141820"),
        bgRaised: FlxColorToken("#1E2430"),
        borderHairline: FlxColorToken("#FFFFFF", alpha: 0.08),
        textPrimary: FlxColorToken("#F2F4F8"),
        textSecondary: FlxColorToken("#8C93A1"),
        accent: FlxColorToken("#58A6FF"),
        accentContrast: FlxColorToken("#0C1118"),
        statusSuccess: FlxColorToken("#3FB950"),
        statusDanger: FlxColorToken("#E5484D"),
        statusAmber: FlxColorToken("#F59E0B")
    )

    public static let warmPaper = FlxIosPalette(
        themeId: .warmPaper,
        bgCanvas: FlxColorToken("#FAF7F2"),
        bgSidebar: FlxColorToken("#F3EFE6"),
        bgSubtle: FlxColorToken("#ECE6DA"),
        bgElevated: FlxColorToken("#FFFFFF"),
        bgRaised: FlxColorToken("#E5DEC9"),
        borderHairline: FlxColorToken("#1E1B18", alpha: 0.09),
        textPrimary: FlxColorToken("#1E1B18"),
        textSecondary: FlxColorToken("#625B53"),
        accent: FlxColorToken("#2F6FEB"),
        accentContrast: FlxColorToken("#FFFFFF"),
        statusSuccess: FlxColorToken("#15803D"),
        statusDanger: FlxColorToken("#E5484D"),
        statusAmber: FlxColorToken("#D97706")
    )

    public static let highContrast = FlxIosPalette(
        themeId: .highContrast,
        bgCanvas: FlxColorToken("#000000"),
        bgSidebar: FlxColorToken("#0A0A0A"),
        bgSubtle: FlxColorToken("#141414"),
        bgElevated: FlxColorToken("#1A1A1A"),
        bgRaised: FlxColorToken("#262626"),
        borderHairline: FlxColorToken("#FFFFFF", alpha: 0.30),
        textPrimary: FlxColorToken("#FFFFFF"),
        textSecondary: FlxColorToken("#E5E7EB"),
        accent: FlxColorToken("#79B8FF"),
        accentContrast: FlxColorToken("#000000"),
        statusSuccess: FlxColorToken("#56D364"),
        statusDanger: FlxColorToken("#FF6B6B"),
        statusAmber: FlxColorToken("#FFB84D")
    )

    public static func resolve(_ preference: FlxThemeId, systemIsDark: Bool) -> FlxIosPalette {
        switch preference {
        case .system: return systemIsDark ? .dark : .light
        case .light: return .light
        case .dark: return .dark
        case .midnight: return .midnight
        case .warmPaper: return .warmPaper
        case .highContrast: return .highContrast
        }
    }
}

/// Mobile Layer-2 form-factor redlines matching `design/tokens/tokens.json`.
public enum FlxMobileMetrics {
    public static let minTouchTargetPt: CGFloat = 44
    public static let minInputFontPt: CGFloat = 16
    public static let bodyFontPt: CGFloat = 15
    public static let headingFontPt: CGFloat = 28
    public static let stagePaddingPt: CGFloat = 20
    public static let iconStrokeWidthPt: CGFloat = 1.5
    public static let extensionMemorySoftWatermarkBytes: UInt64 = 12 * 1024 * 1024
    public static let extensionMemoryBudgetBytes: UInt64 = 15 * 1024 * 1024
}

/// App Group shared theme store preventing `.system` overwrite.
public final class FlxIosThemeStore: ObservableObject {
    public static let appGroupSuite = "group.dev.flx.shared"
    public static let storageKey = "flx.themeMode"

    @Published public private(set) var preference: FlxThemeId
    private let defaults: UserDefaults

    public init(defaults: UserDefaults? = UserDefaults(suiteName: FlxIosThemeStore.appGroupSuite)) {
        let store = defaults ?? .standard
        self.defaults = store
        if let raw = store.string(forKey: Self.storageKey),
           let parsed = FlxThemeId(rawValue: raw) {
            self.preference = parsed
        } else {
            self.preference = .system
        }
    }

    public func select(_ id: FlxThemeId) {
        guard preference != id else { return }
        preference = id
        defaults.set(id.rawValue, forKey: Self.storageKey)
    }

    public func palette(systemIsDark: Bool) -> FlxIosPalette {
        FlxIosPalette.resolve(preference, systemIsDark: systemIsDark)
    }
}
