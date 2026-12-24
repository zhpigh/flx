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

    func testThreeThemePreferenceCodableAndLegacyMapping() throws {
        XCTAssertEqual(ThemePreference.allCases.map(\.rawValue), ["system", "light", "dark"])
        XCTAssertEqual(SolidTheme.allCases.map(\.rawValue), ["light", "dark"])

        let encoder = JSONEncoder()
        let decoder = JSONDecoder()

        for pref in ThemePreference.allCases {
            let encoded = try encoder.encode(pref)
            XCTAssertEqual(String(data: encoded, encoding: .utf8), "\"\(pref.rawValue)\"")
            XCTAssertEqual(try decoder.decode(ThemePreference.self, from: encoded), pref)
        }

        // Legacy backend/UserDefaults values map cleanly into the 3 standard options
        XCTAssertEqual(try decoder.decode(ThemePreference.self, from: Data("\"midnight\"".utf8)), .dark)
        XCTAssertEqual(try decoder.decode(ThemePreference.self, from: Data("\"high-contrast\"".utf8)), .dark)
        XCTAssertEqual(try decoder.decode(ThemePreference.self, from: Data("\"warm-paper\"".utf8)), .light)
        XCTAssertEqual(try decoder.decode(SolidTheme.self, from: Data("\"midnight\"".utf8)), .dark)
        XCTAssertEqual(try decoder.decode(SolidTheme.self, from: Data("\"warm-paper\"".utf8)), .light)
    }

    func testLegacyPersistedUserDefaultsMigratesCleanly() {
        let defaults = makeIsolatedDefaults()
        defaults.set("midnight", forKey: ThemeController.storageKey)
        let darkCtrl = ThemeController(defaults: defaults, systemAppearance: .light)
        XCTAssertEqual(darkCtrl.preference, .dark)
        XCTAssertEqual(darkCtrl.resolvedTheme, .dark)

        defaults.set("warm-paper", forKey: ThemeController.storageKey)
        let lightCtrl = ThemeController(defaults: defaults, systemAppearance: .dark)
        XCTAssertEqual(lightCtrl.preference, .light)
        XCTAssertEqual(lightCtrl.resolvedTheme, .light)
    }

    func testSystemPreferenceNeverOverwrittenByRuntimeAppearanceChanges() {
        let defaults = makeIsolatedDefaults()
        let controller = ThemeController(defaults: defaults, systemAppearance: .light)

        XCTAssertEqual(controller.preference, .system)
        XCTAssertEqual(controller.resolvedTheme, .light)
        XCTAssertEqual(controller.effectiveAppearance, .light)
        XCTAssertEqual(controller.palette, .light)
        XCTAssertEqual(controller.persistedRawPreference, "system")

        controller.updateSystemAppearance(.dark)
        XCTAssertEqual(controller.resolvedTheme, .dark)
        XCTAssertEqual(controller.effectiveAppearance, .dark)
        XCTAssertEqual(controller.palette, .dark)
        XCTAssertEqual(controller.preference, .system)
        XCTAssertEqual(controller.persistedRawPreference, "system")

        controller.updateSystemAppearance(.light)
        XCTAssertEqual(controller.resolvedTheme, .light)
        XCTAssertEqual(controller.preference, .system)
        XCTAssertEqual(controller.persistedRawPreference, "system")
    }

    func testLightAndDarkThemesMatchDesignTokensAndWcagContrast() throws {
        let tokens = try loadDesignTokensJSON()
        guard let shared = tokens["shared"] as? [String: Any],
              let colorMap = shared["color"] as? [String: [String: Any]] else {
            XCTFail("Missing shared.color in design/tokens/tokens.json")
            return
        }

        for solid in SolidTheme.allCases {
            guard let jsonPalette = colorMap[solid.rawValue] else {
                XCTFail("Missing palette for \(solid.rawValue)")
                continue
            }
            let p = FlxThemePalette.palette(for: solid)
            let checks: [(String, FlxRGBA)] = [
                ("bgCanvas", p.bgCanvas),
                ("bgSidebar", p.bgSidebar),
                ("bgSubtle", p.bgSubtle),
                ("bgElevated", p.bgElevated),
                ("bgRaised", p.bgRaised),
                ("textPrimary", p.textPrimary),
                ("textSecondary", p.textSecondary),
                ("textMuted", p.textMuted),
                ("accent", p.accent),
                ("accentContrast", p.accentContrast),
                ("statusSuccess", p.statusSuccess),
                ("statusDanger", p.statusDanger),
                ("statusAmber", p.statusAmber)
            ]
            for (key, actual) in checks {
                if let expectedRaw = jsonPalette[key] as? String {
                    assertTokenEquals(actual, expectedRaw: expectedRaw, label: "\(solid.rawValue).\(key)")
                }
            }

            XCTAssertGreaterThanOrEqual(p.textPrimary.wcagContrastRatio(against: p.bgCanvas), 7.0)
            XCTAssertGreaterThanOrEqual(p.textSecondary.wcagContrastRatio(against: p.bgCanvas), 4.5)
            XCTAssertGreaterThanOrEqual(p.textMuted.wcagContrastRatio(against: p.bgCanvas), 4.5)
            XCTAssertGreaterThanOrEqual(p.accentContrast.wcagContrastRatio(against: p.accent), 4.5)
        }
    }

    func testUiCopyCatalogCoversAllThreeThemesAcrossSupportedLocales() {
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
