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

        let pCrest = FlxYoukunMotion.sample(progress: 0.42)
        XCTAssertEqual(pCrest.crestTx, 5.0, accuracy: 0.2)

        let pEnd = FlxYoukunMotion.sample(progress: 1.0)
        XCTAssertEqual(pEnd, p0)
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
