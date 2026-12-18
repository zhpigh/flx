// SPDX-License-Identifier: Apache-2.0

import AppKit
import Foundation
import XCTest
@testable import FlxClientCore

final class Wave24BrandAndMonochromeTests: XCTestCase {
    private func makeIsolatedDefaults() -> UserDefaults {
        let suite = "dev.flx.tests.wave24.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defaults.removePersistentDomain(forName: suite)
        return defaults
    }

    private func samplePixelRGBA(from image: NSImage, x: Int, y: Int) -> (r: Int, g: Int, b: Int, a: Int)? {
        guard let rep = image.representations.compactMap({ $0 as? NSBitmapImageRep }).first,
              x >= 0, x < rep.pixelsWide, y >= 0, y < rep.pixelsHigh else {
            return nil
        }
        var pixel = [Int](repeating: 0, count: 4)
        rep.getPixel(&pixel, atX: x, y: y)
        return (pixel[0], pixel[1], pixel[2], pixel[3])
    }

    func testDualThemeBrandMarkStyleMatchesSsotLightAndDarkSpecs() {
        let light = FlxBrandMarkStyle.resolve(for: .light)
        XCTAssertEqual(light.bgTopHex, 0xFFFFFF)
        XCTAssertEqual(light.bgBottomHex, 0xEBEBEB)
        XCTAssertEqual(light.borderHex, 0x000000)
        XCTAssertEqual(light.borderAlpha, 0.10, accuracy: 0.001)
        XCTAssertEqual(light.secondaryHex, 0x787878)
        XCTAssertEqual(light.primaryHex, 0x141414)

        let dark = FlxBrandMarkStyle.resolve(for: .dark)
        XCTAssertEqual(dark.bgTopHex, 0x1C1C1C)
        XCTAssertEqual(dark.bgBottomHex, 0x0E0E0E)
        XCTAssertEqual(dark.borderHex, 0xFFFFFF)
        XCTAssertEqual(dark.borderAlpha, 0.12, accuracy: 0.001)
        XCTAssertEqual(dark.secondaryHex, 0xA6A6A6)
        XCTAssertEqual(dark.primaryHex, 0xF7F7F7)

        XCTAssertNotEqual(light.bgTopHex, dark.bgTopHex, "Light brand mark must never use dark obsidian background")
        XCTAssertNotEqual(light.primaryHex, dark.primaryHex)
    }

    func testRenderedApplicationIconsRenderPorcelainLightAndObsidianDark() throws {
        let lightIcon = FlxYoukunBrand.makeApplicationIconImage(for: .light, pixelSize: 128)
        let darkIcon = FlxYoukunBrand.makeApplicationIconImage(for: .dark, pixelSize: 128)

        // Sample upper-left squircle interior away from Youkun path (approx SVG x=120, y=80 -> 30, 20 @ 128px)
        let lightBg = try XCTUnwrap(samplePixelRGBA(from: lightIcon, x: 30, y: 20))
        let darkBg = try XCTUnwrap(samplePixelRGBA(from: darkIcon, x: 30, y: 20))

        XCTAssertEqual(lightBg.a, 255)
        XCTAssertGreaterThanOrEqual(lightBg.r, 235, "Light app icon background must be porcelain white, got \(lightBg)")
        XCTAssertEqual(lightBg.r, lightBg.g)
        XCTAssertEqual(lightBg.g, lightBg.b)

        XCTAssertEqual(darkBg.a, 255)
        XCTAssertLessThanOrEqual(darkBg.r, 32, "Dark app icon background must be matte obsidian, got \(darkBg)")
        XCTAssertGreaterThanOrEqual(darkBg.r, 12, "Dark app icon must not be pure #000000")
        XCTAssertEqual(darkBg.r, darkBg.g)
        XCTAssertEqual(darkBg.g, darkBg.b)

        // Verify menu bar icon remains monochrome template
        let menuBarIcon = FlxYoukunBrand.makeMenuBarTemplateImage(active: true)
        XCTAssertTrue(menuBarIcon.isTemplate, "Menu bar Youkun icon must remain isTemplate = true")
    }

    @MainActor
    func testRuntimeAppIconSyncFollowsSystemAndExplicitThemeSwitches() {
        let defaults = makeIsolatedDefaults()
        let controller = ThemeController(defaults: defaults, systemAppearance: .light)
        var appliedIcons: [NSImage] = []
        let syncer = FlxRuntimeAppIconSync { icon in
            appliedIcons.append(icon)
        }

        // Initial .system (OS light) -> syncs light icon
        XCTAssertTrue(syncer.sync(for: controller.resolvedTheme))
        XCTAssertEqual(syncer.lastAppliedTheme, .light)
        XCTAssertEqual(appliedIcons.count, 1)
        // Redundant sync with same resolved theme is a no-op
        XCTAssertFalse(syncer.sync(for: controller.resolvedTheme))
        XCTAssertEqual(appliedIcons.count, 1)

        // System switches to dark while preference stays .system -> syncs dark icon
        controller.updateSystemAppearance(.dark)
        XCTAssertEqual(controller.resolvedTheme, .dark)
        XCTAssertTrue(syncer.sync(for: controller.resolvedTheme))
        XCTAssertEqual(syncer.lastAppliedTheme, .dark)
        XCTAssertEqual(appliedIcons.count, 2)
        XCTAssertFalse(appliedIcons[0] === appliedIcons[1])

        // Explicit .light overrides dark OS appearance -> syncs light icon
        controller.setPreference(.light)
        XCTAssertEqual(controller.resolvedTheme, .light)
        XCTAssertTrue(syncer.sync(for: controller.resolvedTheme))
        XCTAssertEqual(syncer.lastAppliedTheme, .light)
        XCTAssertEqual(appliedIcons.count, 3)

        // Explicit .dark -> syncs dark icon
        controller.setPreference(.dark)
        XCTAssertEqual(controller.resolvedTheme, .dark)
        XCTAssertTrue(syncer.sync(for: controller.resolvedTheme))
        XCTAssertEqual(syncer.lastAppliedTheme, .dark)
        XCTAssertEqual(appliedIcons.count, 4)

        // Return to .system while OS is light -> syncs light icon
        controller.updateSystemAppearance(.light)
        controller.setPreference(.system)
        XCTAssertEqual(controller.resolvedTheme, .light)
        XCTAssertTrue(syncer.sync(for: controller.resolvedTheme))
        XCTAssertEqual(syncer.lastAppliedTheme, .light)
        XCTAssertEqual(appliedIcons.count, 5)
    }

    func testStrategyBMonochromeAccentAndDualThemeBrandMarkWiredInMacApp() throws {
        let thisFile = URL(fileURLWithPath: #filePath)
        let macosRoot = thisFile
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()

        let paletteSrc = try String(
            contentsOf: macosRoot.appendingPathComponent("Sources/FlxMacApp/FlxThemePalette+SwiftUI.swift"),
            encoding: .utf8
        )
        guard let darkRange = paletteSrc.range(of: "static let dark = FlxCraftPalette("),
              let lightRange = paletteSrc.range(of: "static let light = FlxCraftPalette(") else {
            XCTFail("Missing dark/light blocks in FlxThemePalette+SwiftUI.swift")
            return
        }
        let darkBlock = String(paletteSrc[darkRange.lowerBound..<lightRange.lowerBound])
        let lightBlock = String(paletteSrc[lightRange.lowerBound...])

        // Strategy B dark monochrome primary accent: #EFEFEF bg + #0A0A0A ink, dark tertiary ink #828282, neutral meta #8A8A8A
        XCTAssertTrue(darkBlock.contains("accent: Color(hex: 0xEFEFEF)"))
        XCTAssertTrue(darkBlock.contains("textOnAccent: Color(hex: 0x0A0A0A)"))
        XCTAssertTrue(darkBlock.contains("chipActiveFill: Color(hex: 0xEFEFEF)"))
        XCTAssertTrue(darkBlock.contains("chipActiveText: Color(hex: 0x0A0A0A)"))
        XCTAssertTrue(darkBlock.contains("textTertiary: Color(hex: 0x828282)"))
        XCTAssertTrue(darkBlock.contains("neutralMeta: Color(hex: 0x8A8A8A)"))
        XCTAssertTrue(darkBlock.contains("chartStroke: Color(hex: 0x8A8A8A)"))

        // Strategy B light monochrome primary accent: #141414 bg + #FFFFFF ink, neutral meta #6B6B6B
        XCTAssertTrue(lightBlock.contains("accent: Color(hex: 0x141414)"))
        XCTAssertTrue(lightBlock.contains("textOnAccent: Color(hex: 0xFFFFFF)"))
        XCTAssertTrue(lightBlock.contains("chipActiveFill: Color(hex: 0x141414)"))
        XCTAssertTrue(lightBlock.contains("chipActiveText: Color(hex: 0xFFFFFF)"))
        XCTAssertTrue(lightBlock.contains("neutralMeta: Color(hex: 0x6B6B6B)"))
        XCTAssertTrue(lightBlock.contains("chartStroke: Color(hex: 0x525252)"))

        // MainControlWindow passes live theme to 24pt FlxBrandMark in both expanded & collapsed rail
        let mainWindowSrc = try String(
            contentsOf: macosRoot.appendingPathComponent("Sources/FlxMacApp/MainControlWindow.swift"),
            encoding: .utf8
        )
        XCTAssertTrue(mainWindowSrc.contains("FlxBrandMark(size: 24, isDark: palette.isDark)"))

        // WindowZeroFoucHelper syncs NSApp.applicationIconImage on appearance changes
        let foucSrc = try String(
            contentsOf: macosRoot.appendingPathComponent("Sources/FlxMacApp/WindowZeroFoucHelper.swift"),
            encoding: .utf8
        )
        XCTAssertTrue(foucSrc.contains("FlxRuntimeAppIconSync.shared.sync(for:"))

        // Zero native macOS blue Picker / native Toggle leakage across all FlxMacApp SwiftUI views
        let appSrcDir = macosRoot.appendingPathComponent("Sources/FlxMacApp")
        let swiftFiles = try FileManager.default.contentsOfDirectory(
            at: appSrcDir,
            includingPropertiesForKeys: nil
        ).filter { $0.pathExtension == "swift" }
        let nativePickerRe = try NSRegularExpression(pattern: #"\bPicker\s*\("#)
        let nativeToggleRe = try NSRegularExpression(pattern: #"\bToggle\s*\("#)
        for file in swiftFiles {
            let content = try String(contentsOf: file, encoding: .utf8)
            let range = NSRange(content.startIndex..., in: content)
            XCTAssertNil(nativePickerRe.firstMatch(in: content, range: range), "Forbidden native Picker( found in \(file.lastPathComponent)")
            XCTAssertFalse(content.contains(".pickerStyle("), "Forbidden .pickerStyle( found in \(file.lastPathComponent)")
            XCTAssertNil(nativeToggleRe.firstMatch(in: content, range: range), "Forbidden native Toggle( found in \(file.lastPathComponent)")
        }

        // SettingsView language selector uses monochrome Strategy B SilentPopUpButton (zero Aqua chrome) + chevron.up.chevron.down
        let settingsSrc = try String(
            contentsOf: appSrcDir.appendingPathComponent("SettingsView.swift"),
            encoding: .utf8
        )
        XCTAssertTrue(settingsSrc.contains("chevron.up.chevron.down"))
        XCTAssertTrue(settingsSrc.contains("SilentPopUpButton") || settingsSrc.contains(".menuIndicator(.hidden)"))

        // R2 Strategy B & polish ratchets: neutral charcoal sparkline, desensitized pair link, linear chevron
        let craftSrc = try String(contentsOf: appSrcDir.appendingPathComponent("CraftComponents.swift"), encoding: .utf8)
        XCTAssertFalse(craftSrc.contains("chartGreen"))
        XCTAssertTrue(craftSrc.contains("palette.chartStroke"))
        let pairSrc = try String(contentsOf: appSrcDir.appendingPathComponent("PairDeviceSheetView.swift"), encoding: .utf8)
        XCTAssertTrue(pairSrc.contains("Self.desensitizedPairLink("))
        let drawerSrc = try String(contentsOf: appSrcDir.appendingPathComponent("ConnectNodeInspectorDrawer.swift"), encoding: .utf8)
        XCTAssertFalse(drawerSrc.contains("▾"))
        XCTAssertTrue(drawerSrc.contains("\"chevron.down\""))
        XCTAssertEqual(UiCopyCatalog.translate(key: "mesh.route_probe_btn", chain: ["zh-Hans"]), "探测路径")
        XCTAssertEqual(UiCopyCatalog.translate(key: "settings.advanced_hint", chain: ["zh-Hans"]), "连接状态与诊断信息")
        XCTAssertTrue(UiCopyCatalog.translate(key: "settings.feedback_hint", chain: ["zh-Hans"]).contains("发送前可预览，敏感信息已隐去"))
        XCTAssertTrue(UiCopyCatalog.translate(key: "inspector.allow_only_hint", chain: ["zh-Hans"]).contains("域名、服务地址或应用"))
        XCTAssertEqual(UiCopyCatalog.translate(key: "w31.vpn_share_mode.exit_only", chain: ["zh-Hans"]), "仅共享上网通道（推荐）")
        XCTAssertEqual(UiCopyCatalog.translate(key: "w31.outage.strict_hold", chain: ["zh-Hans"]), "防止 IP 暴露")
        XCTAssertEqual(UiCopyCatalog.translate(key: "w31.strategy_label", chain: ["zh-Hans"]), "选路方式")
        XCTAssertEqual(UiCopyCatalog.translate(key: "w31.group_name_label", chain: ["zh-Hans"]), "名称")
        let controlsSrc = try String(contentsOf: appSrcDir.appendingPathComponent("CraftControls.swift"), encoding: .utf8)
        XCTAssertTrue(controlsSrc.contains("palette.thumbFill"))
        let helpersSrc = try String(contentsOf: appSrcDir.appendingPathComponent("FlxViewHelpers.swift"), encoding: .utf8)
        XCTAssertTrue(helpersSrc.contains(".background(Color.clear)"))
    }
}
