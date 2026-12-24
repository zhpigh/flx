// SPDX-License-Identifier: Apache-2.0

import AppKit
import CoreGraphics
import Foundation
import XCTest
@testable import FlxClientCore

final class Wave40DockIconThemeFlashTests: XCTestCase {
    private struct RGB: Equatable {
        let r: Int, g: Int, b: Int, a: Int
        var hex: String { String(format: "#%02X%02X%02X", r, g, b) }
    }

    private struct ComboCase {
        let label: String
        let system: EffectiveAppearance
        let appPref: ThemePreference
        let expectedTheme: SolidTheme
        let expectedTopHex: String
        let expectedBottomHex: String
    }

    private func makeIsolatedDefaults() -> UserDefaults {
        let suite = "dev.flx.tests.wave70.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite) ?? .standard
        defaults.removePersistentDomain(forName: suite)
        return defaults
    }

    /// Renders an unwindowed `FlxDockTileView` into a 256x256 sRGB bitmap via real AppKit `displayIgnoringOpacity`
    /// while forcing an explicit `NSAppearance` as current drawing appearance (simulating macOS unwindowed Aqua fallback).
    @MainActor
    private func renderDockTileViewPixels(
        _ view: FlxDockTileView,
        pixelSize: Int = 256,
        forcedAppearanceName: NSAppearance.Name
    ) throws -> NSBitmapImageRep {
        let rep = try XCTUnwrap(
            NSBitmapImageRep(
                bitmapDataPlanes: nil,
                pixelsWide: pixelSize,
                pixelsHigh: pixelSize,
                bitsPerSample: 8,
                samplesPerPixel: 4,
                hasAlpha: true,
                isPlanar: false,
                colorSpaceName: .calibratedRGB,
                bytesPerRow: pixelSize * 4,
                bitsPerPixel: 32
            )
        )
        rep.size = view.bounds.size
        let srgbRep = try XCTUnwrap(rep.retagging(with: .sRGB))
        let gctx = try XCTUnwrap(NSGraphicsContext(bitmapImageRep: srgbRep))
        let hostileAppearance = try XCTUnwrap(NSAppearance(named: forcedAppearanceName))
        hostileAppearance.performAsCurrentDrawingAppearance {
            NSGraphicsContext.saveGraphicsState()
            NSGraphicsContext.current = gctx
            view.displayIgnoringOpacity(view.bounds, in: gctx)
            NSGraphicsContext.restoreGraphicsState()
        }
        return srgbRep
    }

    private func bitmapRep(from image: NSImage) throws -> NSBitmapImageRep {
        try XCTUnwrap(image.representations.compactMap { $0 as? NSBitmapImageRep }.first)
    }

    private func sampleRGBA(from rep: NSBitmapImageRep, x: Int, y: Int) -> RGB {
        var px = [Int](repeating: 0, count: 4)
        rep.getPixel(&px, atX: x, y: y)
        return RGB(r: px[0], g: px[1], b: px[2], a: px[3])
    }

    private func rawBytes(from rep: NSBitmapImageRep) throws -> [UInt8] {
        let ptr = try XCTUnwrap(rep.bitmapData)
        return Array(UnsafeBufferPointer(start: ptr, count: rep.bytesPerRow * rep.pixelsHigh))
    }

    @MainActor
    func testSixSystemAppThemeCombinationsFollowAppThemeWithZeroBackdropRgbJump() throws {
        let combos: [ComboCase] = [
            ComboCase(label: "System Dark x App System", system: .dark, appPref: .system, expectedTheme: .dark, expectedTopHex: "#1B1B1B", expectedBottomHex: "#101010"),
            ComboCase(label: "System Dark x App Dark", system: .dark, appPref: .dark, expectedTheme: .dark, expectedTopHex: "#1B1B1B", expectedBottomHex: "#101010"),
            ComboCase(label: "System Dark x App Light", system: .dark, appPref: .light, expectedTheme: .light, expectedTopHex: "#FDFDFD", expectedBottomHex: "#EDEDED"),
            ComboCase(label: "System Light x App System", system: .light, appPref: .system, expectedTheme: .light, expectedTopHex: "#FDFDFD", expectedBottomHex: "#EDEDED"),
            ComboCase(label: "System Light x App Dark", system: .light, appPref: .dark, expectedTheme: .dark, expectedTopHex: "#1B1B1B", expectedBottomHex: "#101010"),
            ComboCase(label: "System Light x App Light", system: .light, appPref: .light, expectedTheme: .light, expectedTopHex: "#FDFDFD", expectedBottomHex: "#EDEDED")
        ]

        // Four inner-squircle backdrop sample points on the 256x256 pixel grid (strictly outside Youkun even at peak motion).
        let samplePoints: [(name: String, x: Int, y: Int)] = [
            ("TL", 60, 32), ("TR", 196, 32), ("BL", 60, 224), ("BR", 196, 224)
        ]

        var reportLines: [String] = [
            "=== Wave 70 Dock Icon 6x5 RGB Zero-Jump Matrix (App-Theme-Followed, 256x256 sRGB, TL=(60,32) / BL=(60,224)) ===",
            "| Combination | Resolved | Dock | Pre-Static | 0ms | 210ms | 420ms | Post-Static | MaxDelta |",
            "| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |"
        ]

        for combo in combos {
            let defaults = makeIsolatedDefaults()
            let controller = ThemeController(defaults: defaults, systemAppearance: combo.system)
            controller.setPreference(combo.appPref)
            XCTAssertEqual(controller.resolvedTheme, combo.expectedTheme, "\(combo.label): resolvedTheme mismatch")

            var appliedStaticIcon: NSImage?
            var currentContentView: NSView?
            var events: [String] = []

            let syncer = FlxRuntimeAppIconSync { icon in
                appliedStaticIcon = icon
                events.append("setStaticIcon")
            }
            let player = FlxDockMotionPlayer(
                iconSync: syncer,
                setContentView: { view in
                    currentContentView = view
                    events.append(view == nil ? "setContentView(nil)" : "setContentView(tile)")
                },
                displayTile: { events.append("displayTile") },
                tileSize: { NSSize(width: 128, height: 128) },
                resolveLiveTheme: { controller.resolvedTheme }
            )

            // Moment 1: Pre-click static Dock icon synced from authoritative themeController.resolvedTheme.
            XCTAssertTrue(syncer.sync(for: controller.resolvedTheme, force: true))
            XCTAssertEqual(syncer.dockIconTheme, controller.resolvedTheme)
            XCTAssertEqual(syncer.dockIconTheme, combo.expectedTheme)
            XCTAssertEqual(syncer.isDark, combo.expectedTheme == .dark)
            XCTAssertEqual(FlxBrandMarkStyle.resolve(for: controller.resolvedTheme).theme, syncer.dockIconTheme)
            let preStaticRep = try bitmapRep(from: try XCTUnwrap(appliedStaticIcon))

            // Hostile opposite NSAppearance to prove unwindowed FlxDockTileView ignores implicit effectiveAppearance.
            let hostileAppearance: NSAppearance.Name = (combo.expectedTheme == .dark) ? .aqua : .darkAqua

            // Moment 2: Motion 0ms frame (unwindowed NSView: window == nil).
            let tileView = player.beginMotionSession(for: syncer.dockIconTheme, pixelSize: 256)
            XCTAssertNil(tileView.window, "Dock tile contentView must be verified as an unwindowed NSView")
            XCTAssertEqual(tileView.dockIconTheme, controller.resolvedTheme)
            XCTAssertEqual(tileView.isDark, combo.expectedTheme == .dark)
            XCTAssertTrue(currentContentView === tileView)
            let frame0Rep = try renderDockTileViewPixels(tileView, forcedAppearanceName: hostileAppearance)

            // Inject mid-motion external jitter (opposite theme) to prove motion backdrop stays locked and never flips.
            let opposite: SolidTheme = (combo.expectedTheme == .dark) ? .light : .dark
            XCTAssertFalse(syncer.sync(for: opposite), "Mid-motion theme change must be deferred, never mutating live motion")

            // Moment 3: Motion 210ms frame (progress = 0.5).
            player.stepMotion(progress: 0.5)
            let frame210Rep = try renderDockTileViewPixels(tileView, forcedAppearanceName: hostileAppearance)

            // Moment 4: Motion 420ms frame (progress = 1.0).
            player.stepMotion(progress: 1.0)
            let frame420Rep = try renderDockTileViewPixels(tileView, forcedAppearanceName: hostileAppearance)

            // Moment 5: Post-motion static Dock icon after confirming static icon -> contentView = nil -> display().
            events.removeAll()
            player.finishMotion(applyPendingAsync: false)
            XCTAssertNil(currentContentView, "dockTile.contentView must be cleared back to nil after 420ms")
            XCTAssertNil(player.activeTileView)
            XCTAssertEqual(
                events,
                ["setStaticIcon", "setContentView(nil)", "displayTile"],
                "Finish sequence must enforce static icon -> contentView = nil -> dockTile.display()"
            )
            let postStaticRep = try bitmapRep(from: try XCTUnwrap(appliedStaticIcon))

            let momentReps: [(name: String, rep: NSBitmapImageRep)] = [
                ("pre-static", preStaticRep),
                ("0ms", frame0Rep),
                ("210ms", frame210Rep),
                ("420ms", frame420Rep),
                ("post-static", postStaticRep)
            ]

            var maxDelta = 0
            for moment in momentReps {
                let tl = sampleRGBA(from: moment.rep, x: 60, y: 32)
                let bl = sampleRGBA(from: moment.rep, x: 60, y: 224)
                XCTAssertEqual(tl.hex, combo.expectedTopHex, "\(combo.label) \(moment.name) TL mismatch")
                XCTAssertEqual(bl.hex, combo.expectedBottomHex, "\(combo.label) \(moment.name) BL mismatch")
            }

            for pt in samplePoints {
                let baseline = sampleRGBA(from: preStaticRep, x: pt.x, y: pt.y)
                XCTAssertEqual(baseline.a, 255, "\(combo.label) \(pt.name) must be opaque")
                if combo.expectedTheme == .dark {
                    XCTAssertLessThanOrEqual(baseline.r, 32, "\(combo.label) \(pt.name) expected dark obsidian, got \(baseline)")
                    XCTAssertGreaterThanOrEqual(baseline.r, 12, "\(combo.label) \(pt.name) must not be pure black")
                } else {
                    XCTAssertGreaterThanOrEqual(baseline.r, 235, "\(combo.label) \(pt.name) expected porcelain light, got \(baseline)")
                }
                for moment in momentReps {
                    let px = sampleRGBA(from: moment.rep, x: pt.x, y: pt.y)
                    maxDelta = max(maxDelta, abs(px.r - baseline.r), abs(px.g - baseline.g), abs(px.b - baseline.b), abs(px.a - baseline.a))
                    XCTAssertEqual(px, baseline, "\(combo.label) backdrop RGB jumped at \(moment.name) \(pt.name)")
                }
            }
            XCTAssertEqual(maxDelta, 0, "\(combo.label) max RGB delta across 5 moments must be 0")

            let preBytes = try rawBytes(from: preStaticRep)
            XCTAssertEqual(try rawBytes(from: frame0Rep), preBytes, "\(combo.label): 0ms must match pre-static byte-for-byte")
            XCTAssertEqual(try rawBytes(from: frame420Rep), preBytes, "\(combo.label): 420ms must match pre-static byte-for-byte")
            XCTAssertEqual(try rawBytes(from: postStaticRep), preBytes, "\(combo.label): post-static must match pre-static byte-for-byte")
            XCTAssertNotEqual(try rawBytes(from: frame210Rep), preBytes, "\(combo.label): 210ms must visibly animate Youkun")

            func cell(_ rep: NSBitmapImageRep) -> String {
                "\(sampleRGBA(from: rep, x: 60, y: 32).hex)/\(sampleRGBA(from: rep, x: 60, y: 224).hex)"
            }
            reportLines.append(
                "| \(combo.label) | \(controller.resolvedTheme.rawValue) | \(syncer.dockIconTheme.rawValue) | \(cell(preStaticRep)) | \(cell(frame0Rep)) | \(cell(frame210Rep)) | \(cell(frame420Rep)) | \(cell(postStaticRep)) | \(maxDelta) |"
            )
        }

        print(reportLines.joined(separator: "\n"))
    }

    @MainActor
    func testForceSyncAndAppAppearanceModesLiveLinkDockIconAndMidMotionReplay() {
        let defaults = makeIsolatedDefaults()
        let controller = ThemeController(defaults: defaults, systemAppearance: .dark)
        var applyCount = 0
        let syncer = FlxRuntimeAppIconSync { _ in applyCount += 1 }
        let player = FlxDockMotionPlayer(
            iconSync: syncer,
            setContentView: { _ in },
            displayTile: {},
            tileSize: { NSSize(width: 128, height: 128) }
        )
        player.setLiveThemeResolver { controller.resolvedTheme }

        // 1. System mode on Dark macOS -> Dock icon is .dark.
        XCTAssertEqual(controller.preference, .system)
        XCTAssertTrue(syncer.sync(for: controller.resolvedTheme))
        XCTAssertEqual(syncer.dockIconTheme, .dark)
        XCTAssertTrue(syncer.isDark)
        XCTAssertEqual(applyCount, 1)

        // 2. User chooses Light in app settings (while macOS stays Dark) -> Dock icon immediately becomes .light.
        controller.setPreference(.light)
        XCTAssertEqual(controller.resolvedTheme, .light)
        XCTAssertTrue(syncer.sync(for: controller.resolvedTheme))
        XCTAssertEqual(syncer.dockIconTheme, .light)
        XCTAssertFalse(syncer.isDark)
        XCTAssertEqual(applyCount, 2)

        // 3. macOS switches to Light while app stays pinned to Light -> Dock icon remains .light (no redundant write).
        controller.updateSystemAppearance(.light)
        XCTAssertEqual(controller.resolvedTheme, .light)
        XCTAssertFalse(syncer.sync(for: controller.resolvedTheme))
        XCTAssertEqual(syncer.dockIconTheme, .light)
        XCTAssertEqual(applyCount, 2)

        // 4. User chooses Dark in app settings (while macOS is Light) -> Dock icon immediately becomes .dark.
        controller.setPreference(.dark)
        XCTAssertEqual(controller.resolvedTheme, .dark)
        XCTAssertTrue(syncer.sync(for: controller.resolvedTheme))
        XCTAssertEqual(syncer.dockIconTheme, .dark)
        XCTAssertEqual(applyCount, 3)

        // 5. Force sync re-applies static icon.
        XCTAssertTrue(syncer.sync(for: controller.resolvedTheme, force: true))
        XCTAssertEqual(applyCount, 4)

        // 6. User returns to System mode while macOS is Light -> Dock icon becomes .light.
        XCTAssertEqual(SystemAppearanceResolver.resolveInterfaceStyle(nil), .light)
        XCTAssertEqual(SystemAppearanceResolver.resolveInterfaceStyle("Dark"), .dark)
        controller.setPreference(.system)
        XCTAssertEqual(controller.resolvedTheme, .light)
        XCTAssertTrue(syncer.sync(for: controller.resolvedTheme))
        XCTAssertEqual(syncer.dockIconTheme, .light)
        XCTAssertEqual(applyCount, 5)

        // 7. macOS switches to Dark while app is System -> Dock icon immediately becomes .dark.
        controller.updateSystemAppearance(.dark)
        XCTAssertEqual(controller.resolvedTheme, .dark)
        XCTAssertTrue(syncer.sync(for: controller.resolvedTheme))
        XCTAssertEqual(syncer.dockIconTheme, .dark)
        XCTAssertEqual(applyCount, 6)

        // 8. Mid-motion app theme override (.dark -> .light on Dark macOS) replays .light cleanly after 420ms.
        _ = player.beginMotionSession(for: syncer.dockIconTheme, pixelSize: 64)
        controller.setPreference(.light)
        XCTAssertFalse(syncer.sync(for: controller.resolvedTheme))
        XCTAssertEqual(syncer.dockIconTheme, .dark)
        player.finishMotion(applyPendingAsync: true)
        let exp = expectation(description: "async replay applies app resolvedTheme .light")
        DispatchQueue.main.async { exp.fulfill() }
        wait(for: [exp], timeout: 2.0)
        XCTAssertEqual(syncer.dockIconTheme, .light)
    }

    func testProductionSourcesEnforceSingleAuthorityDockIconContract() throws {
        let macosRoot = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()

        let appSrc = try String(
            contentsOf: macosRoot.appendingPathComponent("Sources/FlxMacApp/FlxMacApp.swift"),
            encoding: .utf8
        )
        XCTAssertTrue(appSrc.contains("syncAuthoritativeDockIcon(force: true)"))
        XCTAssertTrue(appSrc.contains("FlxDockMotionPlayer.shared.playIfAllowed(for: FlxRuntimeAppIconSync.shared.dockIconTheme)"))
        XCTAssertTrue(appSrc.contains("AppleInterfaceThemeChangedNotification"))
        XCTAssertTrue(appSrc.contains("FlxRuntimeAppIconSync.shared.sync(for: themeController.resolvedTheme, force: force)"))
        XCTAssertTrue(appSrc.contains("FlxRuntimeAppIconSync.shared.sync(for: theme.resolvedTheme, force: true)"))
        XCTAssertTrue(appSrc.contains("FlxDockMotionPlayer.shared.setLiveThemeResolver"))

        let foucSrc = try String(
            contentsOf: macosRoot.appendingPathComponent("Sources/FlxMacApp/WindowZeroFoucHelper.swift"),
            encoding: .utf8
        )
        XCTAssertTrue(foucSrc.contains("FlxRuntimeAppIconSync.shared.sync(for: resolved)"))
        XCTAssertFalse(foucSrc.contains("FlxRuntimeAppIconSync.shared.sync(for: SystemAppearanceResolver.currentTheme("))

        let vmWave56Src = try String(
            contentsOf: macosRoot.appendingPathComponent("Sources/FlxClientCore/AppViewModel+Wave56.swift"),
            encoding: .utf8
        )
        XCTAssertTrue(vmWave56Src.contains("FlxRuntimeAppIconSync.shared.sync(for: themeController.resolvedTheme)"))
        XCTAssertFalse(vmWave56Src.contains("FlxRuntimeAppIconSync.shared.sync(for: SystemAppearanceResolver.currentTheme("))

        let mainWindowSrc = try String(
            contentsOf: macosRoot.appendingPathComponent("Sources/FlxMacApp/MainControlWindow.swift"),
            encoding: .utf8
        )
        XCTAssertTrue(mainWindowSrc.contains("FlxBrandMark(size: 24, isDark: palette.isDark)"))

        let settingsSrc = try String(
            contentsOf: macosRoot.appendingPathComponent("Sources/FlxMacApp/SettingsView.swift"),
            encoding: .utf8
        )
        XCTAssertTrue(settingsSrc.contains("FlxCraftPalette.resolve(themeController.resolvedTheme)"))
        XCTAssertTrue(settingsSrc.contains("WindowZeroFoucHelper(themeController: themeController)"))

        let motionSrc = try String(
            contentsOf: macosRoot.appendingPathComponent("Sources/FlxClientCore/FlxYoukunMotion.swift"),
            encoding: .utf8
        )
        XCTAssertTrue(motionSrc.contains("public final class FlxDockTileView: NSView"))
        XCTAssertTrue(motionSrc.contains("iconSync.ensureStaticIconBeforeTileClear(for: lockedTheme)"))
        if let drawRange = motionSrc.range(of: "public override func draw(_ dirtyRect: NSRect)") {
            let afterDraw = String(motionSrc[drawRange.lowerBound...])
            let drawSection = afterDraw.components(separatedBy: "\n}\n").first ?? afterDraw
            XCTAssertFalse(drawSection.contains("effectiveAppearance"), "FlxDockTileView.draw(_:) must never read effectiveAppearance")
            XCTAssertFalse(drawSection.contains("currentDrawing"), "FlxDockTileView.draw(_:) must never read currentDrawingAppearance")
        } else {
            XCTFail("Missing FlxDockTileView.draw(_:) implementation")
        }
    }
}
