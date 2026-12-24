// SPDX-License-Identifier: Apache-2.0

import Foundation
import XCTest
@testable import FlxClientCore

final class Wave21AuditAndHealthTests: XCTestCase {
    private func makeIsolatedDefaults() -> UserDefaults {
        let suite = "dev.flx.tests.w21.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defaults.removePersistentDomain(forName: suite)
        return defaults
    }

    @MainActor
    func testP16DeferredLocaleStoreSwitchesAll26PacksWithoutFallbackToEn() async throws {
        let store = GlobalLocaleStore(
            defaults: makeIsolatedDefaults(),
            preferredLanguages: ["en-US"],
            deferArchiveLoad: true
        )
        // Before hydration, switching to non-6-core bundled packs (fr, ko, es, ru) MUST NOT drop to "en"
        for code in ["fr", "ko", "es", "ru"] {
            let s = GlobalLocaleStore(
                defaults: makeIsolatedDefaults(),
                preferredLanguages: ["en-US"],
                deferArchiveLoad: true
            )
            s.setPreference(code)
            XCTAssertEqual(s.activeLocale, code, "Expected seamless switch to \(code)")
            XCTAssertNotNil(s.loadedPacks[code], "Pack \(code) must be loaded immediately")
        }

        // prewarmArchiveInBackground + immediate ensureFullArchiveLoaded cancels duplicate work cleanly
        store.prewarmArchiveInBackground()
        store.ensureFullArchiveLoaded()
        try await Task.sleep(nanoseconds: 30_000_000)
        XCTAssertEqual(store.entries.count, 200)
        XCTAssertEqual(store.loadAllBundledPacks().count, 26)
    }

    func testP16EmbeddedDaemonManagerStopBeforeStartPreventsOrphan() throws {
        let dir = try EmbeddedDaemonManager.makeIsolatedTempDirectory(prefix: "flx-w21-stop")
        defer { try? FileManager.default.removeItem(at: dir) }
        let config = EmbeddedDaemonConfig(
            binaryURL: URL(fileURLWithPath: "/bin/sleep"),
            runtimeDirectory: dir,
            startupTimeoutSeconds: 1.0,
            shutdownTimeoutSeconds: 1.0,
            removeRuntimeDirectoryOnStop: true
        )
        let mgr = EmbeddedDaemonManager(config: config)
        mgr.stop()
        // Calling start() after stop() must exit immediately without spawning an orphan process
        try mgr.start()
        XCTAssertFalse(mgr.isRunning)
        XCTAssertNil(mgr.processIdentifier)
    }

    func testWave21StatusSnapshotDecodesDnsHealthAndQuarantineCounts() throws {
        let json = """
        {
          "state_version": 9,
          "mode": "rule",
          "selected_outbound": "US-Good-1",
          "theme": "system",
          "effective_theme": "dark",
          "locale": "system",
          "active_locale": "en",
          "fake_ip": true,
          "sniffing": true,
          "kill_switch": true,
          "node_count": 3,
          "active_leases": 0,
          "active_isolated_proxies": 0,
          "quarantined_count": 1,
          "healthy_count": 2,
          "dns_health": {
            "state": "fallback_bootstrap",
            "using_bootstrap_fallback": true
          }
        }
        """
        let snap = try JSONDecoder().decode(StatusSnapshot.self, from: Data(json.utf8))
        XCTAssertEqual(snap.healthyCount, 2)
        XCTAssertEqual(snap.quarantinedCount, 1)
        XCTAssertEqual(snap.dnsHealth?.state, "fallback_bootstrap")
        XCTAssertEqual(snap.dnsHealth?.usingBootstrapFallback, true)
    }
}
