// SPDX-License-Identifier: Apache-2.0

import Foundation
#if canImport(SwiftUI)
import SwiftUI
#endif

/// V1 pure-neutral mirrored dual-theme (`system | light | dark`).
/// Persisted verbatim as rawValue; `.system` is never overwritten by runtime appearance.
public enum FlxThemeId: String, Codable, CaseIterable, Equatable, Sendable, Identifiable {
    case system = "system"
    case light = "light"
    case dark = "dark"

    public var id: String { rawValue }

    /// Localized theme label (`系统 / 浅色 / 深色` in zh-Hans, `System / Light / Dark` in en, etc.).
    public func displayLabel(locale: String = Locale.preferredLanguages.first ?? "en") -> String {
        let norm = locale.replacingOccurrences(of: "_", with: "-").lowercased()
        if norm.hasPrefix("zh-hant") || norm.hasPrefix("zh-tw") || norm.hasPrefix("zh-hk") {
            switch self { case .system: return "系統"; case .light: return "淺色"; case .dark: return "深色" }
        }
        if norm.hasPrefix("zh") {
            switch self { case .system: return "系统"; case .light: return "浅色"; case .dark: return "深色" }
        }
        if norm.hasPrefix("ja") {
            switch self { case .system: return "システム"; case .light: return "ライト"; case .dark: return "ダーク" }
        }
        if norm.hasPrefix("ko") {
            switch self { case .system: return "시스템"; case .light: return "라이트"; case .dark: return "다크" }
        }
        if norm.hasPrefix("ar") {
            switch self { case .system: return "النظام"; case .light: return "فاتح"; case .dark: return "داكن" }
        }
        switch self { case .system: return "System"; case .light: return "Light"; case .dark: return "Dark" }
    }

    /// Localized tooltip / accessibility label with localized prefix (zero Chinese leak in non-Chinese locales).
    public func tooltip(locale: String = Locale.preferredLanguages.first ?? "en") -> String {
        let norm = locale.replacingOccurrences(of: "_", with: "-").lowercased()
        let label = displayLabel(locale: locale)
        if norm.hasPrefix("zh-hant") || norm.hasPrefix("zh-tw") || norm.hasPrefix("zh-hk") { return "主題：\(label)" }
        if norm.hasPrefix("zh") { return "主题：\(label)" }
        if norm.hasPrefix("ja") { return "テーマ：\(label)" }
        if norm.hasPrefix("ko") { return "테마: \(label)" }
        if norm.hasPrefix("ar") { return "المظهر: \(label)" }
        return "Theme: \(label)"
    }

    public var displayLabelZh: String { displayLabel(locale: "zh-Hans") }
    public var displayLabelEn: String { displayLabel(locale: "en") }
    public var tooltipZh: String { tooltip(locale: "zh-Hans") }

    /// Deterministic cycle order for collapsed sidebar single-icon theme toggle.
    public var next: FlxThemeId {
        switch self {
        case .system: return .light
        case .light: return .dark
        case .dark: return .system
        }
    }
}

/// Immutable sRGB color token with pure-neutral R===G===B verification helper.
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

    public var isPureNeutral: Bool { r == g && g == b }

    #if canImport(SwiftUI)
    public var color: Color {
        Color(.sRGB, red: r, green: g, blue: b, opacity: a)
    }
    #endif
}

/// V1 pure-neutral mirrored dual-theme palette aligned byte-for-byte with `design/tokens/tokens.json`.
/// Zero card shadows; 0.5pt Retina hairline borders.
public struct FlxIosPalette: Equatable, Sendable {
    public let themeId: FlxThemeId
    public let isDark: Bool
    public let bgOuter: FlxColorToken
    public let bgCanvas: FlxColorToken
    public let bgSidebar: FlxColorToken
    public let bgSidebarActive: FlxColorToken
    public let mobileChromeBg: FlxColorToken
    public let systemBarBg: FlxColorToken
    public let systemBarContent: FlxColorToken
    public let bgSubtle: FlxColorToken
    public let bgExpand: FlxColorToken
    public let bgElevated: FlxColorToken
    public let bgRaised: FlxColorToken
    public let bgInput: FlxColorToken
    public let bgTrack: FlxColorToken
    public let bgSegActive: FlxColorToken
    public let borderHairline: FlxColorToken
    public let borderStrong: FlxColorToken
    public let textPrimary: FlxColorToken
    public let textSecondary: FlxColorToken
    public let textMuted: FlxColorToken
    public let accent: FlxColorToken
    public let accentContrast: FlxColorToken
    public let statusSuccess: FlxColorToken
    public let statusDanger: FlxColorToken
    public let statusAmber: FlxColorToken

    public static let light = FlxIosPalette(
        themeId: .light,
        isDark: false,
        bgOuter: FlxColorToken("#E2E2E2"),
        bgCanvas: FlxColorToken("#ECECEC"),
        bgSidebar: FlxColorToken("#F8F8F8"),
        bgSidebarActive: FlxColorToken("#E9E9E9"),
        mobileChromeBg: FlxColorToken("#FFFFFF"),
        systemBarBg: FlxColorToken("#FFFFFF"),
        systemBarContent: FlxColorToken("#111111"),
        bgSubtle: FlxColorToken("#F5F5F5"),
        bgExpand: FlxColorToken("#F5F5F5"),
        bgElevated: FlxColorToken("#FFFFFF"),
        bgRaised: FlxColorToken("#E9E9E9"),
        bgInput: FlxColorToken("#000000", alpha: 0.045),
        bgTrack: FlxColorToken("#000000", alpha: 0.08),
        bgSegActive: FlxColorToken("#FFFFFF"),
        borderHairline: FlxColorToken("#000000", alpha: 0.145),
        borderStrong: FlxColorToken("#000000", alpha: 0.24),
        textPrimary: FlxColorToken("#111111"),
        textSecondary: FlxColorToken("#474747"),
        textMuted: FlxColorToken("#666666"),
        accent: FlxColorToken("#111111"),
        accentContrast: FlxColorToken("#FFFFFF"),
        statusSuccess: FlxColorToken("#157A4B"),
        statusDanger: FlxColorToken("#C92A2A"),
        statusAmber: FlxColorToken("#A85400")
    )

    public static let dark = FlxIosPalette(
        themeId: .dark,
        isDark: true,
        bgOuter: FlxColorToken("#080808"),
        bgCanvas: FlxColorToken("#0A0A0A"),
        bgSidebar: FlxColorToken("#131313"),
        bgSidebarActive: FlxColorToken("#222222"),
        mobileChromeBg: FlxColorToken("#131313"),
        systemBarBg: FlxColorToken("#131313"),
        systemBarContent: FlxColorToken("#F5F5F5"),
        bgSubtle: FlxColorToken("#111111"),
        bgExpand: FlxColorToken("#111111"),
        bgElevated: FlxColorToken("#171717"),
        bgRaised: FlxColorToken("#222222"),
        bgInput: FlxColorToken("#121212"),
        bgTrack: FlxColorToken("#131313"),
        bgSegActive: FlxColorToken("#2C2C2C"),
        borderHairline: FlxColorToken("#FFFFFF", alpha: 0.15),
        borderStrong: FlxColorToken("#FFFFFF", alpha: 0.25),
        textPrimary: FlxColorToken("#F5F5F5"),
        textSecondary: FlxColorToken("#B2B2B2"),
        textMuted: FlxColorToken("#8C8C8C"),
        accent: FlxColorToken("#F5F5F5"),
        accentContrast: FlxColorToken("#0B0B0B"),
        statusSuccess: FlxColorToken("#3DD68C"),
        statusDanger: FlxColorToken("#F56565"),
        statusAmber: FlxColorToken("#F5B82E")
    )

    public static func resolve(_ preference: FlxThemeId, systemIsDark: Bool) -> FlxIosPalette {
        switch preference {
        case .system: return systemIsDark ? .dark : .light
        case .light: return .light
        case .dark: return .dark
        }
    }
}

/// Mobile / iPadOS Layer-2 form-factor redlines matching `design/tokens/tokens.json`.
public enum FlxMobileMetrics {
    public static let minTouchTargetPt: CGFloat = 44
    public static let minInputFontPt: CGFloat = 16
    public static let bodyFontPt: CGFloat = 15
    public static let headingFontPt: CGFloat = 22
    public static let stagePaddingPt: CGFloat = 16
    public static let hairlinePt: CGFloat = 0.5
    public static let chromeHairlinePt: CGFloat = 1.0
    public static let shadowRadiusPt: CGFloat = 0
    public static let ipadSidebarWidthPt: CGFloat = 168
    public static let ipadSidebarCollapsedWidthPt: CGFloat = 72
    public static let ipadSettingsSidebarWidthPt: CGFloat = 184
    public static let iconStrokeWidthPt: CGFloat = 1.5
    public static let extensionMemorySoftWatermarkBytes: UInt64 = 12 * 1024 * 1024
    public static let extensionMemoryBudgetBytes: UInt64 = 15 * 1024 * 1024
}

/// App Group shared theme store preventing `.system` overwrite.
public final class FlxIosThemeStore: ObservableObject {
    public static let appGroupSuite = "group.com.zhpigh.flx"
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

    public func cycleTheme() {
        select(preference.next)
    }

    #if canImport(SwiftUI)
    /// Maps persisted preference to SwiftUI preferredColorScheme so iOS/iPadOS status bar
    /// content stays dark on Light `#FFFFFF` chrome and light on Dark `#131313` chrome.
    public var preferredColorScheme: ColorScheme? {
        switch preference {
        case .system: return nil
        case .light: return .light
        case .dark: return .dark
        }
    }
    #endif
}
