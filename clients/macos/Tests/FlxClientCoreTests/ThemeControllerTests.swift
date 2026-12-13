// SPDX-License-Identifier: Apache-2.0

import Foundation
import XCTest
@testable import FlxClientCore

final class ThemeControllerTests: XCTestCase {
    private func makeIsolatedDefaults() -> UserDefaults {
        let suite = "dev.flx.tests.theme.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defaults.removePersistentDomain(forName: suite)
        return defaults
    }

    private func loadDesignTokensJSON() throws -> [String: Any] {
        let thisFile = URL(fileURLWithPath: #filePath)
        // clients/macos/Tests/FlxClientCoreTests/ThemeControllerTests.swift -> repo root
        let repoRoot = thisFile
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
        let tokensURL = repoRoot.appendingPathComponent("design/tokens/tokens.json")
        let data = try Data(contentsOf: tokensURL)
        let parsed = try JSONSerialization.jsonObject(with: data)
        guard let dict = parsed as? [String: Any] else {
            throw NSError(domain: "ThemeControllerTests", code: 1, userInfo: [NSLocalizedDescriptionKey: "Invalid tokens.json"])
        }
        return dict
    }

    private func parseRGBA(_ raw: String) -> (hex: String, alpha: Double)? {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.hasPrefix("#"), trimmed.count == 7 {
            return (trimmed.uppercased(), 1.0)
        }
        guard trimmed.hasPrefix("rgba("), trimmed.hasSuffix(")") else { return nil }
        let inner = trimmed.dropFirst(5).dropLast()
        let parts = inner.split(separator: ",").map { $0.trimmingCharacters(in: .whitespaces) }
        guard parts.count == 4,
              let r = Int(parts[0]),
              let g = Int(parts[1]),
              let b = Int(parts[2]),
              let a = Double(parts[3]) else {
            return nil
        }
        return (String(format: "#%02X%02X%02X", r, g, b), a)
    }

    private func assertTokenEquals(
        _ actual: FlxRGBA,
        expectedRaw: String,
        label: String,
        file: StaticString = #filePath,
        line: UInt = #line
    ) {
        guard let parsed = parseRGBA(expectedRaw) else {
            XCTFail("Unparseable color token \(label): \(expectedRaw)", file: file, line: line)
            return
        }
        XCTAssertEqual(actual.hexDescription, parsed.hex, "Hex mismatch for \(label)", file: file, line: line)
        XCTAssertEqual(actual.a, parsed.alpha, accuracy: 0.001, "Alpha mismatch for \(label)", file: file, line: line)
    }

    func testSixThemePreferenceCodableRoundTrip() throws {
        let expectedRaw = ["system", "light", "dark", "midnight", "warm-paper", "high-contrast"]
        XCTAssertEqual(ThemePreference.allCases.map(\.rawValue), expectedRaw)

        let encoder = JSONEncoder()
        let decoder = JSONDecoder()

        for pref in ThemePreference.allCases {
            let encoded = try encoder.encode(pref)
            let jsonString = String(data: encoded, encoding: .utf8)
            XCTAssertEqual(jsonString, "\"\(pref.rawValue)\"")

            let decoded = try decoder.decode(ThemePreference.self, from: encoded)
            XCTAssertEqual(decoded, pref)
        }

        let expectedSolid = ["light", "dark", "midnight", "warm-paper", "high-contrast"]
        XCTAssertEqual(SolidTheme.allCases.map(\.rawValue), expectedSolid)
        for solid in SolidTheme.allCases {
            let encoded = try encoder.encode(solid)
            let decoded = try decoder.decode(SolidTheme.self, from: encoded)
            XCTAssertEqual(decoded, solid)
        }
    }

    func testSystemPreferenceNeverOverwrittenByRuntimeAppearanceChanges() {
        let defaults = makeIsolatedDefaults()
        let controller = ThemeController(defaults: defaults, systemAppearance: .light)

        XCTAssertEqual(controller.preference, .system)
        XCTAssertEqual(controller.resolvedTheme, .light)
        XCTAssertEqual(controller.effectiveAppearance, .light)
        XCTAssertEqual(controller.palette, .light)
        XCTAssertEqual(controller.persistedRawPreference, "system")

        // OS switches to Dark Mode -> resolves to .dark, persisted stays "system"
        controller.updateSystemAppearance(.dark)
        XCTAssertEqual(controller.resolvedTheme, .dark)
        XCTAssertEqual(controller.effectiveAppearance, .dark)
        XCTAssertEqual(controller.palette, .dark)
        XCTAssertEqual(controller.preference, .system)
        XCTAssertEqual(controller.persistedRawPreference, "system")

        // OS switches back to Light Mode -> resolves to .light, persisted stays "system"
        controller.updateSystemAppearance(.light)
        XCTAssertEqual(controller.resolvedTheme, .light)
        XCTAssertEqual(controller.effectiveAppearance, .light)
        XCTAssertEqual(controller.palette, .light)
        XCTAssertEqual(controller.preference, .system)
        XCTAssertEqual(controller.persistedRawPreference, "system")
    }

    func testAllSixThemesPersistenceAndAppearanceMappingAcrossReload() {
        let defaults = makeIsolatedDefaults()
        let controller = ThemeController(defaults: defaults, systemAppearance: .light)

        let expectations: [(ThemePreference, SolidTheme, EffectiveAppearance)] = [
            (.light, .light, .light),
            (.dark, .dark, .dark),
            (.midnight, .midnight, .dark),
            (.warmPaper, .warmPaper, .light),
            (.highContrast, .highContrast, .dark),
            (.system, .light, .light)
        ]

        for (pref, expectedSolid, expectedScheme) in expectations {
            controller.setPreference(pref)
            XCTAssertEqual(controller.persistedRawPreference, pref.rawValue)
            XCTAssertEqual(controller.resolvedTheme, expectedSolid)
            XCTAssertEqual(controller.effectiveAppearance, expectedScheme)
            XCTAssertEqual(controller.palette.theme, expectedSolid)

            let reloaded = ThemeController(defaults: defaults, systemAppearance: .light)
            XCTAssertEqual(reloaded.preference, pref)
            XCTAssertEqual(reloaded.persistedRawPreference, pref.rawValue)
            XCTAssertEqual(reloaded.resolvedTheme, expectedSolid)
            XCTAssertEqual(reloaded.effectiveAppearance, expectedScheme)
            XCTAssertEqual(reloaded.palette, FlxThemePalette.palette(for: expectedSolid))
        }

        // Verify .system still dynamically follows dark OS appearance after reload
        let darkReloaded = ThemeController(defaults: defaults, systemAppearance: .dark)
        XCTAssertEqual(darkReloaded.preference, .system)
        XCTAssertEqual(darkReloaded.persistedRawPreference, "system")
        XCTAssertEqual(darkReloaded.resolvedTheme, .dark)
        XCTAssertEqual(darkReloaded.effectiveAppearance, .dark)
        XCTAssertEqual(darkReloaded.palette, .dark)
    }

    func testAllFiveSolidThemesMatchDesignTokensJsonOneToOne() throws {
        let tokens = try loadDesignTokensJSON()
        guard let meta = tokens["meta"] as? [String: Any],
              let themeModes = meta["themeModes"] as? [String],
              let solidThemes = meta["solidThemes"] as? [String],
              let shared = tokens["shared"] as? [String: Any],
              let colorMap = shared["color"] as? [String: [String: Any]] else {
            XCTFail("Missing expected sections in design/tokens/tokens.json")
            return
        }

        XCTAssertEqual(ThemePreference.allCases.map(\.rawValue), themeModes)
        XCTAssertEqual(SolidTheme.allCases.map(\.rawValue), solidThemes)

        for solid in SolidTheme.allCases {
            guard let jsonPalette = colorMap[solid.rawValue] else {
                XCTFail("Missing palette for \(solid.rawValue) in tokens.json")
                continue
            }
            let palette = FlxThemePalette.palette(for: solid)
            let expectedScheme = jsonPalette["colorScheme"] as? String
            XCTAssertEqual(palette.colorScheme.rawValue, expectedScheme, "colorScheme mismatch for \(solid.rawValue)")
            XCTAssertEqual(solid.colorScheme.rawValue, expectedScheme, "SolidTheme.colorScheme mismatch for \(solid.rawValue)")

            let checks: [(String, FlxRGBA)] = [
                ("bgCanvas", palette.bgCanvas),
                ("bgSidebar", palette.bgSidebar),
                ("bgSubtle", palette.bgSubtle),
                ("bgElevated", palette.bgElevated),
                ("bgRaised", palette.bgRaised),
                ("bgPopover", palette.bgPopover),
                ("borderHairline", palette.borderHairline),
                ("borderStrong", palette.borderStrong),
                ("textPrimary", palette.textPrimary),
                ("textSecondary", palette.textSecondary),
                ("textMuted", palette.textMuted),
                ("accent", palette.accent),
                ("accentHover", palette.accentHover),
                ("accentSubtle", palette.accentSubtle),
                ("accentContrast", palette.accentContrast),
                ("statusSuccess", palette.statusSuccess),
                ("statusSuccessSubtle", palette.statusSuccessSubtle),
                ("statusDanger", palette.statusDanger),
                ("statusDangerSubtle", palette.statusDangerSubtle),
                ("statusAmber", palette.statusAmber),
                ("statusAmberSubtle", palette.statusAmberSubtle)
            ]

            for (key, actualColor) in checks {
                guard let expectedRaw = jsonPalette[key] as? String else {
                    XCTFail("Missing token \(solid.rawValue).\(key) in tokens.json")
                    continue
                }
                assertTokenEquals(actualColor, expectedRaw: expectedRaw, label: "\(solid.rawValue).\(key)")
            }
        }
    }

    func testAllFiveSolidThemesSatisfyWcagContrastHardAssertions() throws {
        let tokens = try loadDesignTokensJSON()
        guard let meta = tokens["meta"] as? [String: Any],
              let contract = meta["wcagContract"] as? [String: Double] else {
            XCTFail("Missing meta.wcagContract in design/tokens/tokens.json")
            return
        }

        let primaryMin = max(contract["textPrimaryMin"] ?? 7.0, 7.0)
        let secondaryMin = max(contract["textSecondaryMin"] ?? 4.5, 4.5)
        let mutedMin = max(contract["textMutedMin"] ?? 4.5, 4.5)
        let buttonMin = max(contract["accentButtonMin"] ?? 4.5, 4.5)
        let hcPrimaryMin = max(contract["highContrastPrimaryMin"] ?? 12.0, 12.0)
        let hcSecondaryMin = max(contract["highContrastSecondaryMin"] ?? 7.0, 7.0)

        for solid in SolidTheme.allCases {
            let p = FlxThemePalette.palette(for: solid)
            let requiredPrimary = (solid == .highContrast) ? hcPrimaryMin : primaryMin
            let requiredSecondary = (solid == .highContrast) ? hcSecondaryMin : secondaryMin

            let primaryCanvas = p.textPrimary.wcagContrastRatio(against: p.bgCanvas)
            let primarySidebar = p.textPrimary.wcagContrastRatio(against: p.bgSidebar)
            let secondaryCanvas = p.textSecondary.wcagContrastRatio(against: p.bgCanvas)
            let secondarySidebar = p.textSecondary.wcagContrastRatio(against: p.bgSidebar)
            let mutedCanvas = p.textMuted.wcagContrastRatio(against: p.bgCanvas)
            let mutedSidebar = p.textMuted.wcagContrastRatio(against: p.bgSidebar)
            let mutedElevated = p.textMuted.wcagContrastRatio(against: p.bgElevated)
            let buttonAccent = p.accentContrast.wcagContrastRatio(against: p.accent)

            XCTAssertGreaterThanOrEqual(primaryCanvas, requiredPrimary, "\(solid.rawValue) textPrimary/bgCanvas")
            XCTAssertGreaterThanOrEqual(primarySidebar, requiredPrimary, "\(solid.rawValue) textPrimary/bgSidebar")
            XCTAssertGreaterThanOrEqual(secondaryCanvas, requiredSecondary, "\(solid.rawValue) textSecondary/bgCanvas")
            XCTAssertGreaterThanOrEqual(secondarySidebar, requiredSecondary, "\(solid.rawValue) textSecondary/bgSidebar")
            XCTAssertGreaterThanOrEqual(mutedCanvas, mutedMin, "\(solid.rawValue) textMuted/bgCanvas")
            XCTAssertGreaterThanOrEqual(mutedSidebar, mutedMin, "\(solid.rawValue) textMuted/bgSidebar")
            XCTAssertGreaterThanOrEqual(mutedElevated, mutedMin, "\(solid.rawValue) textMuted/bgElevated")
            XCTAssertGreaterThanOrEqual(buttonAccent, buttonMin, "\(solid.rawValue) accentContrast/accent")
        }
    }

    func testUiCopyCatalogCoversAllSixThemesAcrossSupportedLocales() {
        let locales = ["en", "zh-Hans", "zh-Hant", "ja", "de", "ar"]
        for locale in locales {
            for pref in ThemePreference.allCases {
                let key = "prefs.theme.\(pref.rawValue)"
                let label = UiCopyCatalog.translate(key: key, chain: [locale])
                XCTAssertFalse(label.isEmpty, "Empty label for \(locale)/\(key)")
                XCTAssertNotEqual(label, key, "Untranslated key for \(locale)/\(key)")
            }
        }
    }
}
