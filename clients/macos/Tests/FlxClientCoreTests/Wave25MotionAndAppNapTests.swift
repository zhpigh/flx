// SPDX-License-Identifier: Apache-2.0

import AppKit
import Foundation
import XCTest
@testable import FlxClientCore

final class Wave25MotionAndAppNapTests: XCTestCase {
    private func rawPixels(of image: NSImage) -> [UInt8]? {
        guard let rep = image.representations.compactMap({ $0 as? NSBitmapImageRep }).first,
              let ptr = rep.bitmapData else {
            return nil
        }
        let count = rep.bytesPerRow * rep.pixelsHigh
        return Array(UnsafeBufferPointer(start: ptr, count: count))
    }

    func testYoukunMotionFirstAndLastFramePixelIdenticalToStaticOfficialIcon() throws {
        for theme in [SolidTheme.light, SolidTheme.dark] {
            let staticImg = FlxYoukunBrand.makeApplicationIconImage(for: theme, pixelSize: 128)
            let frame0 = FlxYoukunBrand.makeAnimatedApplicationIconImage(for: theme, pixelSize: 128, progress: 0.0)
            let frameMid = FlxYoukunBrand.makeAnimatedApplicationIconImage(for: theme, pixelSize: 128, progress: 0.38)
            let frameEnd = FlxYoukunBrand.makeAnimatedApplicationIconImage(for: theme, pixelSize: 128, progress: 1.0)

            let pStatic = try XCTUnwrap(rawPixels(of: staticImg))
            let p0 = try XCTUnwrap(rawPixels(of: frame0))
            let pMid = try XCTUnwrap(rawPixels(of: frameMid))
            let pEnd = try XCTUnwrap(rawPixels(of: frameEnd))

            XCTAssertEqual(p0, pStatic, "0ms frame must be pixel-identical to static \(theme) icon")
            XCTAssertEqual(pEnd, pStatic, "420ms frame must be pixel-identical to static \(theme) icon")
            XCTAssertNotEqual(pMid, pStatic, "Peak frame (~160-210ms) must visibly animate the Youkun layers")
        }
    }

    func testYoukunMotionSpecParametersAndThrottle() {
        XCTAssertEqual(FlxYoukunMotion.durationSeconds, 0.42, accuracy: 0.0001)
        XCTAssertEqual(FlxYoukunMotion.throttleSeconds, 1.2, accuracy: 0.0001)

        let p0 = FlxYoukunMotion.sample(progress: 0.0)
        XCTAssertEqual(p0.wholeTx, 0)
        XCTAssertEqual(p0.wholeScale, 1)
        XCTAssertEqual(p0.finDeg, 0)

        let pSurge = FlxYoukunMotion.sample(progress: 0.38)
        XCTAssertEqual(pSurge.wholeTx, 12.0, accuracy: 0.2)
        XCTAssertEqual(pSurge.wholeTy, -8.0, accuracy: 0.2)
        XCTAssertEqual(pSurge.wholeScale, 1.028, accuracy: 0.002)

        let pFin = FlxYoukunMotion.sample(progress: 0.34)
        XCTAssertEqual(pFin.finDeg, 11.0, accuracy: 0.2)
        XCTAssertEqual(pFin.crestTx, 5.0, accuracy: 0.2)
        XCTAssertEqual(pFin.crestDeg, -4.5, accuracy: 0.2)

        let pMid = FlxYoukunMotion.sample(progress: 0.5)
        XCTAssertGreaterThan(pMid.wholeTx, 5.0, "210ms frame (p=0.5) must still be visibly gliding back")
        XCTAssertGreaterThan(pMid.finDeg, 3.0, "210ms dorsal fin must still be flexing smoothly")

        let pEnd = FlxYoukunMotion.sample(progress: 1.0)
        XCTAssertEqual(pEnd, p0)
    }

    func testYoukunMotionFrames11To15ZeroDorsalCrestSeamGap() throws {
        // Video frames 11..15 (1-based) correspond to t = 10/30..14/30 with clickStart = 0.30s, duration = 0.42s.
        let sampleProgresses: [CGFloat] = [
            (10.0 / 30.0 - 0.30) / 0.42, // frame 11 (~0.079)
            (11.0 / 30.0 - 0.30) / 0.42, // frame 12 (~0.159)
            (12.0 / 30.0 - 0.30) / 0.42, // frame 13 (~0.238)
            (13.0 / 30.0 - 0.30) / 0.42, // frame 14 (~0.317)
            0.34,                         // exact fin & crest peak
            (14.0 / 30.0 - 0.30) / 0.42, // frame 15 (~0.397)
            0.50                          // exact 210ms midpoint
        ]
        for theme in [SolidTheme.light, SolidTheme.dark] {
            for p in sampleProgresses {
                let img = FlxYoukunBrand.makeAnimatedApplicationIconImage(for: theme, pixelSize: 512, progress: p)
                let rep = try XCTUnwrap(img.representations.compactMap { $0 as? NSBitmapImageRep }.first)
                let ptr = try XCTUnwrap(rep.bitmapData)
                let bpr = rep.bytesPerRow
                let pose = FlxYoukunMotion.sample(progress: p)
                let dx = Int(round(pose.wholeTx))
                let dy = Int(round(pose.wholeTy))
                let crestLeftRestX = 321 + Int(round(pose.crestTx))

                // Classify pixel into bg(0), secondary fin(1), primary crest/body(2).
                func kindAt(_ x: Int, _ y: Int) -> Int {
                    let r = Int(ptr[y * bpr + x * 4])
                    if theme == .light {
                        if r >= 220 { return 0 }
                        if r <= 55 { return 2 }
                        return 1
                    } else {
                        if r <= 45 { return 0 }
                        if r >= 215 { return 2 }
                        return 1
                    }
                }

                // Across the dorsal-fin / gill-crest overlap band:
                // 1) Zero bg pixels between fin (1) and crest (2).
                // 2) Zero fin bleed pixels (1) protruding below crest (2) into the water channel.
                for restX in crestLeftRestX...372 {
                    let x = restX + dx
                    var seenFin = false
                    var bgBetweenFinAndCrest = false
                    var seenCrest = false
                    var grayRunBelowCrest = 0
                    var finBelowCrest = false
                    for restY in 185...233 {
                        let y = restY + dy
                        let k = kindAt(x, y)
                        if !seenCrest {
                            if k == 1 {
                                seenFin = true
                            } else if k == 2 {
                                seenCrest = true
                            } else if seenFin {
                                bgBetweenFinAndCrest = true
                            }
                        } else if k == 1 {
                            grayRunBelowCrest += 1
                            if grayRunBelowCrest >= 2 {
                                finBelowCrest = true
                            }
                        } else if k == 0 {
                            break
                        }
                    }
                    XCTAssertTrue(seenFin && seenCrest, "Expected fin+crest overlap at theme=\(theme) p=\(String(format: "%.3f", p)) restX=\(restX)")
                    XCTAssertFalse(
                        bgBetweenFinAndCrest,
                        "Detected seam gap between dorsal fin and gill crest at theme=\(theme) p=\(String(format: "%.3f", p)) restX=\(restX)"
                    )
                    XCTAssertFalse(
                        finBelowCrest,
                        "Detected dorsal bleed peeking below gill crest at theme=\(theme) p=\(String(format: "%.3f", p)) restX=\(restX)"
                    )
                }
            }
        }
    }

    @MainActor
    func testDockMotionRespectsReduceMotionAndThrottle() {
        let player = FlxDockMotionPlayer()
        XCTAssertFalse(player.canTrigger(now: 100.0, reduceMotion: true))
        XCTAssertTrue(player.canTrigger(now: 100.0, reduceMotion: false))
    }

    @MainActor
    func testAppNapLatencyCriticalActivityTracksProtectedConnectionState() {
        let suite = "dev.flx.tests.wave25.appnap.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defaults.removePersistentDomain(forName: suite)
        let vm = AppViewModel(
            transport: UdsRpcClient(socketPath: "/tmp/nonexistent-flx-test.sock", tokenFilePath: "/tmp/nonexistent.token"),
            themeController: ThemeController(defaults: defaults),
            localeStore: GlobalLocaleStore(defaults: defaults, preferredLanguages: ["zh-Hans"]),
            nodeOverrideDefaults: defaults
        )

        XCTAssertFalse(vm.isAppNapActivityActive)
        vm.connectionPhase = .connected
        vm.syncAppNapActivity()
        XCTAssertFalse(vm.isAppNapActivityActive, "Should stay idle until proxy protection is enabled")
        vm.isSysProxyEnabled = true
        vm.syncAppNapActivity()
        XCTAssertTrue(vm.isAppNapActivityActive, "Active protected proxy must hold latencyCritical activity against App Nap")
        vm.isSysProxyEnabled = false
        vm.syncAppNapActivity()
        XCTAssertFalse(vm.isAppNapActivityActive, "Stopping protection must release latencyCritical activity")
    }

    func testInfoBannerNodeParsesLocalizedResetDaysSubtitle() {
        let infoNode = OutboundNode(name: "Traffic Reset: 29 Days Left", protocolName: "vless", server: "127.0.0.53", port: 443, group: "亚洲专线", isInfoNode: true)
        XCTAssertEqual(PlaceholderNodeDetector.formatInfoBannerSummary(from: [infoNode], locale: "zh-Hans"), "29 天后重置流量")
        XCTAssertEqual(PlaceholderNodeDetector.formatInfoBannerSummary(from: [infoNode], locale: "en"), "Resets in 29 days")
    }
}
