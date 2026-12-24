// SPDX-License-Identifier: Apache-2.0

import AppKit
import Foundation
import XCTest
@testable import FlxClientCore

final class Wave43MotionAndIconSyncRegressionTests: XCTestCase {
    @MainActor
    func testFinishMotionAsyncReplayDoesNotOverwriteNewerSyncGeneration() {
        var liveSystemTheme: SolidTheme = .dark
        var setIconCalls = 0
        let iconSync = FlxRuntimeAppIconSync { _ in
            setIconCalls += 1
        }
        let player = FlxDockMotionPlayer(
            iconSync: iconSync,
            setContentView: { _ in },
            displayTile: {},
            tileSize: { NSSize(width: 128, height: 128) },
            resolveLiveTheme: { liveSystemTheme }
        )

        // 1. Start in Dark, launch Dock motion
        XCTAssertTrue(iconSync.sync(for: .dark, force: true))
        let genBeforeMotion = iconSync.syncGeneration
        _ = player.beginMotionSession(for: .dark, pixelSize: 64)
        XCTAssertGreaterThan(iconSync.syncGeneration, genBeforeMotion)

        // 2. Mid-motion system flips to Light -> recorded as pending
        liveSystemTheme = .light
        XCTAssertFalse(iconSync.sync(for: .light))

        // 3. Motion finishes -> queues async pending replay
        player.finishMotion(applyPendingAsync: true)
        let genAfterFinish = iconSync.syncGeneration
        let callsRightAfterFinish = setIconCalls

        // 4. Before async block executes, system flips back to Dark and main-thread observer calls sync(for: .dark)
        //    (even with force: false while lastAppliedTheme is already .dark!)
        liveSystemTheme = .dark
        _ = iconSync.sync(for: .dark)
        XCTAssertGreaterThan(iconSync.syncGeneration, genAfterFinish, "sync(for:) must monotonically advance syncGeneration")

        // 5. Drain main queue -> queued stale async replay MUST be skipped
        let exp = expectation(description: "drain main queue after newer sync")
        DispatchQueue.main.async {
            exp.fulfill()
        }
        wait(for: [exp], timeout: 2.0)

        XCTAssertEqual(iconSync.lastAppliedTheme, .dark)
        XCTAssertEqual(iconSync.dockIconTheme, .dark)
        XCTAssertEqual(setIconCalls, callsRightAfterFinish, "Stale async replay must not re-apply icon after newer generation")
    }

    @MainActor
    func testFinishMotionAsyncReplayConsultsLiveSystemThemeWhenGenerationUnchanged() {
        var liveSystemTheme: SolidTheme = .dark
        var applyCount = 0
        let iconSync = FlxRuntimeAppIconSync { _ in
            applyCount += 1
        }
        let player = FlxDockMotionPlayer(
            iconSync: iconSync,
            setContentView: { _ in },
            displayTile: {},
            tileSize: { NSSize(width: 128, height: 128) },
            resolveLiveTheme: { liveSystemTheme }
        )

        // Case A: System flips to Light during motion and STAYS Light -> async replay applies .light
        XCTAssertTrue(iconSync.sync(for: .dark, force: true))
        _ = player.beginMotionSession(for: .dark, pixelSize: 64)
        liveSystemTheme = .light
        XCTAssertFalse(iconSync.sync(for: .light))
        player.finishMotion(applyPendingAsync: true)

        let expA = expectation(description: "async replay applies live .light")
        DispatchQueue.main.async {
            expA.fulfill()
        }
        wait(for: [expA], timeout: 2.0)
        XCTAssertEqual(iconSync.dockIconTheme, .light)
        XCTAssertGreaterThanOrEqual(applyCount, 3)

        // Case B: System flips to Dark during motion, then silently reverts to Light before async runs
        _ = player.beginMotionSession(for: .light, pixelSize: 64)
        liveSystemTheme = .dark
        XCTAssertFalse(iconSync.sync(for: .dark))
        player.finishMotion(applyPendingAsync: true)
        liveSystemTheme = .light

        let expB = expectation(description: "async replay reads live .light instead of stale pending .dark")
        DispatchQueue.main.async {
            expB.fulfill()
        }
        wait(for: [expB], timeout: 2.0)
        XCTAssertEqual(iconSync.dockIconTheme, .light, "Async replay must use live system theme, never stale pending snapshot")
    }

    @MainActor
    func testRunOnceZeroElapsedFirstFrameDoesNotPrematurelyFinishAndStopsTimerOnCompletion() throws {
        // Skip only if host accessibility Reduce Motion is enabled
        if NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
            throw XCTSkip("Reduce Motion enabled on host")
        }

        let iconSync = FlxRuntimeAppIconSync { _ in }
        var clearedCount = 0
        let player = FlxDockMotionPlayer(
            iconSync: iconSync,
            setContentView: { view in
                if view == nil { clearedCount += 1 }
            },
            displayTile: {},
            tileSize: { NSSize(width: 128, height: 128) }
        )
        _ = player.beginMotionSession(for: .dark, pixelSize: 64)

        // Controlled monotonic clock: start = 10_000.0, tick1 = 10_000.0 (p == 0.0!), tick2 = +0.21s, tick3 = +0.50s (finished)
        let timestamps: [TimeInterval] = [10_000.0, 10_000.0, 10_000.21, 10_000.50, 10_001.0]
        var idx = 0
        var frames: [(Double, Bool)] = []
        let finishedExp = expectation(description: "runOnce finishes cleanly")

        let started = FlxYoukunMotion.runOnce(
            slot: 1,
            nowProvider: {
                let value = timestamps[min(idx, timestamps.count - 1)]
                idx += 1
                return value
            },
            onFrame: { progress, finished in
                frames.append((progress, finished))
                player.handleMotionFrame(progress: progress, finished: finished)
                if finished {
                    finishedExp.fulfill()
                }
            }
        )
        XCTAssertTrue(started)
        wait(for: [finishedExp], timeout: 2.0)

        // Verify first frame had p == 0.0, finished == false and did NOT finish prematurely
        XCTAssertGreaterThanOrEqual(frames.count, 3)
        XCTAssertEqual(frames[0].0, 0.0, accuracy: 0.0001)
        XCTAssertFalse(frames[0].1, "First frame with p == 0.0 must pass finished == false")
        XCTAssertGreaterThan(frames[1].0, 0.4)
        XCTAssertFalse(frames[1].1)
        XCTAssertEqual(frames.last?.0 ?? -1.0, 0.0, accuracy: 0.0001)
        XCTAssertTrue(frames.last?.1 ?? false)
        XCTAssertNil(player.activeTileView)
        XCTAssertEqual(clearedCount, 1)

        // Wait briefly to confirm Timer was invalidated and delivers zero extra frames
        let countAtFinish = frames.count
        RunLoop.main.run(until: Date().addingTimeInterval(0.10))
        XCTAssertEqual(frames.count, countAtFinish, "Timer must stay invalidated after finished == true")
    }

    func testWindowZeroFoucHelperIsolatesKvoReadAndAsyncPublishesSystemAppearance() throws {
        let thisFile = URL(fileURLWithPath: #filePath)
        let macosRoot = thisFile
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
        let src = try String(
            contentsOf: macosRoot.appendingPathComponent("Sources/FlxMacApp/WindowZeroFoucHelper.swift"),
            encoding: .utf8
        )
        XCTAssertTrue(src.contains("DispatchQueue.main.async { [weak self, weak app] in"))
        XCTAssertTrue(src.contains("let controller = themeController"))
    }
}
