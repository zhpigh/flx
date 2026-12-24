// SPDX-License-Identifier: Apache-2.0

import Combine
import Foundation
import XCTest
@testable import FlxClientCore

final class Wave22HardeningTests: XCTestCase {
    private func makeIsolatedDefaults() -> UserDefaults {
        let suite = "dev.flx.tests.w22.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defaults.removePersistentDomain(forName: suite)
        return defaults
    }

    /// P1-5: Default startup timeout is 3.0s; transient start failure (premature exit) does NOT
    /// permanently lock out retries, and concurrent `start()` calls serialize cleanly without orphans.
    func testP15EmbeddedDaemonManagerTransientFailureRetryableAndConcurrentStartSerialized() throws {
        let dir = try EmbeddedDaemonManager.makeIsolatedTempDirectory(prefix: "flx-w22-mgr")
        defer { try? FileManager.default.removeItem(at: dir) }

        // Default startup timeout MUST be 3.0s
        let defaultCfg = EmbeddedDaemonConfig(
            binaryURL: URL(fileURLWithPath: "/usr/bin/false"),
            runtimeDirectory: dir
        )
        XCTAssertEqual(defaultCfg.startupTimeoutSeconds, 3.0)

        // Premature exit MUST throw AND leave manager retryable (unlike explicit user stop())
        let failCfg = EmbeddedDaemonConfig(
            binaryURL: URL(fileURLWithPath: "/usr/bin/false"),
            runtimeDirectory: dir,
            startupTimeoutSeconds: 1.0,
            shutdownTimeoutSeconds: 1.0
        )
        let mgr = EmbeddedDaemonManager(config: failCfg)
        XCTAssertThrowsError(try mgr.start()) { err in
            guard case EmbeddedDaemonError.prematureExit = err else {
                XCTFail("Expected prematureExit, got \(err)")
                return
            }
        }
        // Second start() MUST actually retry and throw again (NOT silently return because of stale isStopped!)
        XCTAssertThrowsError(try mgr.start()) { err in
            guard case EmbeddedDaemonError.prematureExit = err else {
                XCTFail("Expected retryable prematureExit on second start, got \(err)")
                return
            }
        }
        XCTAssertFalse(mgr.isRunning)

        // Concurrent start() calls against a slow/non-binding binary serialize cleanly with zero orphan
        let sleepCfg = EmbeddedDaemonConfig(
            binaryURL: URL(fileURLWithPath: "/bin/sleep"),
            runtimeDirectory: dir,
            startupTimeoutSeconds: 0.6,
            shutdownTimeoutSeconds: 1.0
        )
        let concurrentMgr = EmbeddedDaemonManager(config: sleepCfg)
        let group = DispatchGroup()
        let errLock = NSLock()
        var errors: [Error] = []
        for _ in 0..<2 {
            group.enter()
            DispatchQueue.global(qos: .userInitiated).async {
                defer { group.leave() }
                do {
                    try concurrentMgr.start()
                } catch {
                    errLock.lock()
                    errors.append(error)
                    errLock.unlock()
                }
            }
        }
        // Stop concurrently so both threads unwind cleanly with zero lingering child process
        usleep(120_000)
        concurrentMgr.stop()
        XCTAssertEqual(group.wait(timeout: .now() + 5.0), .success)
        XCTAssertFalse(concurrentMgr.isRunning)
        XCTAssertNil(concurrentMgr.processIdentifier)
    }

    /// P1-6 + P2-5: `activeLocale` getter is strictly read-only (never mutates `@Published loadedPacks`
    /// or triggers `objectWillChange`), and `loadPackIfAvailable` rejects path-traversal/invalid tags.
    @MainActor
    func testP16ActiveLocaleGetterIsPureReadOnlyAndP25RejectsPathTraversal() async throws {
        let store = GlobalLocaleStore(
            defaults: makeIsolatedDefaults(),
            preferredLanguages: ["en-US"],
            deferArchiveLoad: true
        )
        store.ensureFullArchiveLoaded()
        store.setPreference("fr")
        // Verify reading `activeLocale` never fires `objectWillChange` or mutates `loadedPacks`
        var changeCount = 0
        let cancellable = store.objectWillChange.sink { _ in changeCount += 1 }
        defer { cancellable.cancel() }

        let beforePacks = store.loadedPacks
        let loc1 = store.activeLocale
        let loc2 = store.activeLocale
        XCTAssertEqual(loc1, "fr")
        XCTAssertEqual(loc2, "fr")
        XCTAssertEqual(changeCount, 0, "Reading activeLocale must NEVER trigger objectWillChange")
        XCTAssertEqual(store.loadedPacks.keys.sorted(), beforePacks.keys.sorted())

        // P2-5: loadPackIfAvailable rejects traversal & invalid BCP-47 tags
        XCTAssertFalse(store.loadPackIfAvailable(code: "../manifest"))
        XCTAssertFalse(store.loadPackIfAvailable(code: "../../etc/passwd"))
        XCTAssertFalse(store.loadPackIfAvailable(code: "en/../../evil"))
        XCTAssertFalse(store.loadPackIfAvailable(code: ""))

        // P1-6: Async prewarm hydration completes cleanly via waitForArchiveHydration()
        let deferred = GlobalLocaleStore(
            defaults: makeIsolatedDefaults(),
            preferredLanguages: ["ja-JP"],
            deferArchiveLoad: true
        )
        deferred.prewarmArchiveInBackground()
        deferred.setPreference("de")
        await deferred.waitForArchiveHydration()
        XCTAssertEqual(deferred.activeLocale, "de")
        XCTAssertEqual(deferred.entries.count, 200)
    }

    /// P2-5: SystemNetworkWakeObserver start/stop concurrency under no-system-monitor & rapid toggle.
    func testP25SystemNetworkWakeObserverStartStopSafety() {
        let observer = SystemNetworkWakeObserver(
            debounceSeconds: 0.05,
            enableSystemMonitors: false
        ) { _ in }
        for _ in 0..<5 {
            observer.start()
            observer.notifyEvent(.networkChange)
            observer.stop()
        }
    }
}
