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

    func testSystemPreferenceNeverOverwrittenByRuntimeAppearanceChanges() {
        let defaults = makeIsolatedDefaults()
        let controller = ThemeController(defaults: defaults, systemAppearance: .light)

        XCTAssertEqual(controller.preference, .system)
        XCTAssertEqual(controller.effectiveAppearance, .light)
        XCTAssertEqual(controller.persistedRawPreference, "system")

        // OS switches to Dark Mode -> effectiveAppearance becomes dark, persisted stays "system"
        controller.updateSystemAppearance(.dark)
        XCTAssertEqual(controller.effectiveAppearance, .dark)
        XCTAssertEqual(controller.preference, .system)
        XCTAssertEqual(controller.persistedRawPreference, "system")

        // OS switches back to Light Mode -> effectiveAppearance becomes light, persisted stays "system"
        controller.updateSystemAppearance(.light)
        XCTAssertEqual(controller.effectiveAppearance, .light)
        XCTAssertEqual(controller.persistedRawPreference, "system")
    }

    func testTriStatePersistenceAcrossReload() {
        let defaults = makeIsolatedDefaults()
        let first = ThemeController(defaults: defaults, systemAppearance: .light)

        first.setPreference(.dark)
        XCTAssertEqual(first.effectiveAppearance, .dark)
        XCTAssertEqual(first.persistedRawPreference, "dark")

        let reloaded = ThemeController(defaults: defaults, systemAppearance: .light)
        XCTAssertEqual(reloaded.preference, .dark)
        XCTAssertEqual(reloaded.effectiveAppearance, .dark)

        reloaded.setPreference(.light)
        XCTAssertEqual(reloaded.persistedRawPreference, "light")

        reloaded.setPreference(.system)
        XCTAssertEqual(reloaded.persistedRawPreference, "system")
        reloaded.updateSystemAppearance(.dark)
        XCTAssertEqual(reloaded.effectiveAppearance, .dark)
        XCTAssertEqual(reloaded.persistedRawPreference, "system")
    }

    func testExactDesignTokenColorValues() {
        XCTAssertEqual(FlxThemePalette.light.bgCanvas.hexDescription, "#FFFFFF")
        XCTAssertEqual(FlxThemePalette.light.bgSidebar.hexDescription, "#F7F8FA")
        XCTAssertEqual(FlxThemePalette.light.bgSubtle.hexDescription, "#F2F3F5")
        XCTAssertEqual(FlxThemePalette.light.accent.hexDescription, "#2F6FEB")
        XCTAssertEqual(FlxThemePalette.light.statusDanger.hexDescription, "#E5484D")
        XCTAssertEqual(FlxThemePalette.light.borderHairline.a, 0.07, accuracy: 0.001)

        XCTAssertEqual(FlxThemePalette.dark.bgCanvas.hexDescription, "#111316")
        XCTAssertEqual(FlxThemePalette.dark.bgSidebar.hexDescription, "#16181D")
        XCTAssertEqual(FlxThemePalette.dark.bgSubtle.hexDescription, "#1C1F26")
        XCTAssertEqual(FlxThemePalette.dark.accent.hexDescription, "#58A6FF")
        XCTAssertEqual(FlxThemePalette.dark.statusDanger.hexDescription, "#E5484D")
        XCTAssertEqual(FlxThemePalette.dark.statusAmber.hexDescription, "#F59E0B")
        XCTAssertEqual(FlxThemePalette.dark.borderHairline.a, 0.08, accuracy: 0.001)
    }
}
