// SPDX-License-Identifier: Apache-2.0

import AppKit
import CoreGraphics
import Foundation
import XCTest
@testable import FlxClientCore

final class Wave40DockIconThemeFlashTests: XCTestCase {
    private struct RGB: Equatable {
        let r: Int
        let g: Int
        let b: Int
        let a: Int

        var hex: String {
            String(format: "#%02X%02X%02X", r, g, b)
        }
    }

    private struct ComboCase {
        let label: String
        let system: EffectiveAppearance
        let appPref: ThemePreference
        let expected: SolidTheme
    }

    private func makeIsolatedDefaults() -> UserDefaults {
        let suite = "dev.flx.tests.wave40.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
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
    func testFourSystemAppThemeCombinationsZeroBackdropRgbJumpAcrossFiveMoments() throws {
        let combos: [ComboCase] = [
            ComboCase(label: "System Dark x App Dark", system: .dark, appPref: .dark, expected: .dark),
            ComboCase(label: "System Dark x App Light", system: .dark, appPref: .light, expected: .light),
            ComboCase(label: "System Light x App Dark", system: .light, appPref: .dark, expected: .dark),
            ComboCase(label: "System Light x App Light", system: .light, appPref: .light, expected: .light)
        ]

        // Four inner-squircle backdrop sample points on the 256x256 pixel grid (strictly outside Youkun even at peak motion).
        let samplePoints: [(name: String, x: Int, y: Int)] = [
            ("TL", 60, 32),
            ("TR", 196, 32),
            ("BL", 60, 224),
            ("BR", 196, 224)
        ]

        var reportLines: [String] = [
            "=== Wave 40 Dock Icon 4x5 RGB Zero-Jump Matrix (256x256 sRGB, TL=(60,32) / BL=(60,224)) ===",
            "| Combination | Theme | Pre-Static | 0ms | 210ms | 420ms | Post-Static | MaxDelta |",
            "| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |"
        ]

        for combo in combos {
            let defaults = makeIsolatedDefaults()
            let controller = ThemeController(defaults: defaults, systemAppearance: combo.system)
            controller.setPreference(combo.appPref)
            XCTAssertEqual(controller.resolvedTheme, combo.expected)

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
                displayTile: {
                    events.append("displayTile")
                },
                tileSize: { NSSize(width: 128, height: 128) }
            )

            // Moment 1: Pre-click static Dock icon synced from authoritative dockIconTheme.
            XCTAssertTrue(syncer.sync(for: controller.resolvedTheme, force: true))
            XCTAssertEqual(syncer.dockIconTheme, combo.expected)
            XCTAssertEqual(syncer.isDark, combo.expected == .dark)
            let preStaticRep = try bitmapRep(from: try XCTUnwrap(appliedStaticIcon))

            // Hostile opposite NSAppearance to prove unwindowed FlxDockTileView ignores implicit effectiveAppearance.
            let hostileAppearance: NSAppearance.Name = (combo.expected == .dark) ? .aqua : .darkAqua

            // Moment 2: Motion 0ms frame (unwindowed NSView: window == nil).
            let tileView = player.beginMotionSession(for: syncer.dockIconTheme, pixelSize: 256)
            XCTAssertNil(tileView.window, "Dock tile contentView must be verified as an unwindowed NSView")
            XCTAssertEqual(tileView.dockIconTheme, combo.expected)
            XCTAssertEqual(tileView.isDark, combo.expected == .dark)
            XCTAssertTrue(currentContentView === tileView)
            let frame0Rep = try renderDockTileViewPixels(tileView, forcedAppearanceName: hostileAppearance)

            // Inject mid-motion external jitter (opposite theme) to prove motion backdrop stays locked and never flips.
            let opposite: SolidTheme = (combo.expected == .dark) ? .light : .dark
            XCTAssertFalse(syncer.sync(for: opposite), "Mid-motion external theme jitter must be deferred, never mutating live motion")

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
            for pt in samplePoints {
                let baseline = sampleRGBA(from: preStaticRep, x: pt.x, y: pt.y)
                XCTAssertEqual(baseline.a, 255, "\(combo.label) \(pt.name) must be opaque")
                if combo.expected == .dark {
                    XCTAssertLessThanOrEqual(baseline.r, 32, "\(combo.label) \(pt.name) expected dark obsidian, got \(baseline)")
                    XCTAssertGreaterThanOrEqual(baseline.r, 12, "\(combo.label) \(pt.name) must not be pure black")
                } else {
                    XCTAssertGreaterThanOrEqual(baseline.r, 235, "\(combo.label) \(pt.name) expected porcelain light, got \(baseline)")
                }
                for moment in momentReps {
                    let px = sampleRGBA(from: moment.rep, x: pt.x, y: pt.y)
                    let dr = abs(px.r - baseline.r)
                    let dg = abs(px.g - baseline.g)
                    let db = abs(px.b - baseline.b)
                    let da = abs(px.a - baseline.a)
                    maxDelta = max(maxDelta, dr, dg, db, da)
                    XCTAssertEqual(
                        px,
                        baseline,
                        "\(combo.label) backdrop RGB jumped at \(moment.name) point \(pt.name): got \(px) vs baseline \(baseline)"
                    )
                }
            }

            // Full-frame pixel checks: 0ms, 420ms, post-static match pre-static byte-for-byte; 210ms visibly animates Youkun.
            let preBytes = try rawBytes(from: preStaticRep)
            let f0Bytes = try rawBytes(from: frame0Rep)
            let f210Bytes = try rawBytes(from: frame210Rep)
            let f420Bytes = try rawBytes(from: frame420Rep)
            let postBytes = try rawBytes(from: postStaticRep)

            XCTAssertEqual(f0Bytes, preBytes, "\(combo.label): 0ms FlxDockTileView frame must be byte-identical to pre-static icon")
            XCTAssertEqual(f420Bytes, preBytes, "\(combo.label): 420ms FlxDockTileView frame must be byte-identical to pre-static icon")
            XCTAssertEqual(postBytes, preBytes, "\(combo.label): post-static icon must be byte-identical to pre-static icon")
            XCTAssertNotEqual(f210Bytes, preBytes, "\(combo.label): 210ms frame must visibly animate Youkun layers")

            func cell(_ rep: NSBitmapImageRep) -> String {
                let tl = sampleRGBA(from: rep, x: 60, y: 32).hex
                let bl = sampleRGBA(from: rep, x: 60, y: 224).hex
                return "\(tl)/\(bl)"
            }
            reportLines.append(
                "| \(combo.label) | \(combo.expected.rawValue) | \(cell(preStaticRep)) | \(cell(frame0Rep)) | \(cell(frame210Rep)) | \(cell(frame420Rep)) | \(cell(postStaticRep)) | \(maxDelta) |"
            )
        }

        print(reportLines.joined(separator: "\n"))
    }

    @MainActor
    func testForceSyncAndSystemFollowModeUpdateAuthoritativeDockIconTheme() {
        let defaults = makeIsolatedDefaults()
        let controller = ThemeController(defaults: defaults, systemAppearance: .dark)
        var applyCount = 0
        let syncer = FlxRuntimeAppIconSync { _ in
            applyCount += 1
        }

        // Follow System (OS Dark) -> .dark
        XCTAssertEqual(controller.preference, .system)
        XCTAssertTrue(syncer.sync(for: controller.resolvedTheme))
        XCTAssertEqual(syncer.dockIconTheme, .dark)
        XCTAssertTrue(syncer.isDark)
        XCTAssertEqual(applyCount, 1)

        // Force sync (used in applicationDidFinishLaunching after setActivationPolicy(.regular)) re-applies static icon.
        XCTAssertTrue(syncer.sync(for: controller.resolvedTheme, force: true))
        XCTAssertEqual(applyCount, 2)

        // OS switches to Light while .system -> dockIconTheme immediately becomes .light.
        controller.updateSystemAppearance(.light)
        XCTAssertTrue(syncer.sync(for: controller.resolvedTheme))
        XCTAssertEqual(syncer.dockIconTheme, .light)
        XCTAssertFalse(syncer.isDark)
        XCTAssertEqual(applyCount, 3)
    }

    func testProductionSourcesEnforceSingleAuthorityDockIconContract() throws {
        let thisFile = URL(fileURLWithPath: #filePath)
        let macosRoot = thisFile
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
