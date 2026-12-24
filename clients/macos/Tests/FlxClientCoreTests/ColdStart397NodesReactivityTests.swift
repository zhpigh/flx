// SPDX-License-Identifier: Apache-2.0

import Combine
import Foundation
import XCTest
@testable import FlxClientCore

/// Zero-mock regression tests guarding against the Wave 15B macOS freeze & sparkline regressions:
/// 1. Combine `ObservableObject` `@Published` notifications MUST fire (blocks `-disable-reflection-metadata`).
/// 2. `TrafficFormatter.hasLiveSparklineSignal` MUST suppress flatline/baseline rendering when idle or `0 B/s`.
/// 3. Cold-start `AppViewModel` against a real `flxctl daemon` loaded with 397 nodes MUST enter `.connected`
///    and hydrate all 397 nodes in `< 1.0s`, skip steady-state redundant refreshes, and switch all 7 pages cleanly.
final class ColdStart397NodesReactivityTests: XCTestCase {
    @MainActor
    func testObservableObjectEmitsOnStateAndPageMutations() {
        let vm = AppViewModel(transport: NoopTransportForReactivity())
        var changeEvents = 0
        let cancellable = vm.objectWillChange.sink {
            changeEvents += 1
        }
        defer { cancellable.cancel() }

        vm.connectionPhase = .connected
        for page in AppPage.allCases {
            vm.selectPage(page)
        }
        vm.isAddSheetPresented = true

        XCTAssertGreaterThanOrEqual(
            changeEvents,
            AppPage.allCases.count + 2,
            "AppViewModel ObservableObject must emit objectWillChange on every @Published mutation"
        )
    }

    func testSparklineSignalHiddenWhenIdleOrZeroAndShownOnLiveTraffic() {
        XCTAssertFalse(
            TrafficFormatter.hasLiveSparklineSignal(samples: [1024, 4096], isActive: false),
            "Disconnected state must never render sparkline stroke or baseline"
        )
        XCTAssertFalse(
            TrafficFormatter.hasLiveSparklineSignal(samples: [], isActive: true),
            "Empty traffic history must never render sparkline stroke or baseline"
        )
        XCTAssertFalse(
            TrafficFormatter.hasLiveSparklineSignal(samples: [0, 0, 0, 0], isActive: true),
            "All-zero 0 B/s samples must never render obtrusive flat horizontal bar"
        )
        XCTAssertTrue(
            TrafficFormatter.hasLiveSparklineSignal(samples: [0, 0, 128], isActive: true),
            "Active connection with non-zero throughput sample must render live emerald sparkline"
        )
    }

    @MainActor
    func testLive397NodeDaemonColdStartConnectsUnderOneSecondAndSwitchesAllPages() async throws {
        let env = ProcessInfo.processInfo.environment
        guard let binPath = env["FLX_LIVE_DAEMON_BIN"] ?? env["FLX_DAEMON_BIN"],
              !binPath.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            throw XCTSkip("Set FLX_LIVE_DAEMON_BIN to flxctl binary to run live 397-node cold-start E2E")
        }

        let runtimeDir = try EmbeddedDaemonManager.makeIsolatedTempDirectory(prefix: "flx-397")
        let config = EmbeddedDaemonConfig(
            binaryURL: URL(fileURLWithPath: binPath),
            runtimeDirectory: runtimeDir,
            mixedListenAddr: "127.0.0.1:0",
            confirmMs: 10_000,
            startupTimeoutSeconds: 8.0,
            shutdownTimeoutSeconds: 3.0,
            removeRuntimeDirectoryOnStop: true
        )
        let daemon = EmbeddedDaemonManager(config: config)
        defer { daemon.stop() }
        try daemon.start()

        // Seed 395 proxy nodes (+ direct & reject = 397 total nodes) into the isolated real daemon.
        let seedClient = daemon.makeRpcClient(defaultLocale: "zh-Hans", timeoutSeconds: 10.0)
        var lines = ["[Proxy]"]
        lines.reserveCapacity(396)
        for idx in 1...395 {
            lines.append("HK-Node-\(String(format: "%03d", idx)) = trojan, edge\(idx).example.com, 443, password=demo\(idx)")
        }
        let importEnv = await seedClient.importNodes(payload: lines.joined(separator: "\n"))
        XCTAssertTrue(importEnv.ok, "395-node seed import failed: \(importEnv.diagnostic ?? importEnv.message)")

        // Cold-start a fresh AppViewModel against the real 397-node daemon and verify < 1s transition.
        let client = daemon.makeRpcClient(defaultLocale: "zh-Hans", timeoutSeconds: 8.0)
        let vm = AppViewModel(transport: client)
        var changeEvents = 0
        let cancellable = vm.objectWillChange.sink {
            changeEvents += 1
        }
        defer { cancellable.cancel() }

        XCTAssertEqual(vm.connectionPhase, .connecting)

        let t0 = Date()
        let didRefresh = await vm.refreshIfChanged()
        let elapsedSeconds = Date().timeIntervalSince(t0)

        XCTAssertTrue(didRefresh)
        XCTAssertEqual(vm.connectionPhase, .connected)
        XCTAssertEqual(vm.nodes.count, 397, "Must hydrate all 397 nodes (395 user + direct/reject)")
        XCTAssertEqual(vm.userNodes.count, 395)
        XCTAssertLessThan(
            elapsedSeconds,
            1.0,
            "Cold start against 397-node daemon took \(String(format: "%.3f", elapsedSeconds))s (must be < 1.0s)"
        )
        XCTAssertGreaterThan(changeEvents, 0, "ObservableObject must notify SwiftUI on cold-start hydration")

        // Steady-state unchanged poll must hit the fast path and skip redundant UI refresh.
        let secondRefresh = await vm.refreshIfChanged()
        XCTAssertFalse(secondRefresh)

        // Verify instant page switching across all 7 rail pages.
        let pageSequence: [AppPage] = [.connect, .rules, .devices, .ai, .logs, .settings, .home]
        let switchStart = Date()
        for page in pageSequence {
            let before = changeEvents
            vm.selectPage(page)
            XCTAssertEqual(vm.activePage, page)
            XCTAssertGreaterThan(changeEvents, before, "Switching to \(page) must fire objectWillChange")
        }
        XCTAssertLessThan(Date().timeIntervalSince(switchStart), 0.25)
    }
}

private struct NoopTransportForReactivity: FlxRpcTransport {
    func call(method: String, params: JSONValue, locale: String?) async -> ResponseEnvelope {
        ResponseEnvelope(
            ok: true,
            code: .ok,
            stepId: nil,
            retryable: false,
            facts: .object([:]),
            activeLocale: locale ?? "en",
            direction: .ltr,
            messageKey: "ok",
            params: [:],
            message: "ok",
            nextAction: nil,
            diagnostic: nil
        )
    }
}
