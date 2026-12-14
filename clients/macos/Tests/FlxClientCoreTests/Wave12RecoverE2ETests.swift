// SPDX-License-Identifier: Apache-2.0

import Darwin
import Foundation
import XCTest
@testable import FlxClientCore

private final class TriggerRecorder: @unchecked Sendable {
    private let lock = NSLock()
    private var items: [NetworkRecoverReason] = []

    @discardableResult
    func append(_ reason: NetworkRecoverReason) -> Int {
        lock.lock()
        defer { lock.unlock() }
        items.append(reason)
        return items.count
    }

    var snapshot: [NetworkRecoverReason] {
        lock.lock()
        defer { lock.unlock() }
        return items
    }
}

private final class ObserverBox: @unchecked Sendable {
    private let lock = NSLock()
    private var storage: SystemNetworkWakeObserver?

    var observer: SystemNetworkWakeObserver? {
        get {
            lock.lock()
            defer { lock.unlock() }
            return storage
        }
        set {
            lock.lock()
            let previous = storage
            storage = newValue
            lock.unlock()
            _ = previous
        }
    }
}

/// Wave 12B sleep-wake / network-change hot recovery unit tests + real Swift <-> Rust
/// `network.recover` UDS E2E test (zero mocks, RSI #09 AppKit-free test isolation).
final class Wave12RecoverE2ETests: XCTestCase {
    func testNetworkWakeObserverDebouncesEventStormAndPrefersWakeReason() {
        let recorder = TriggerRecorder()
        let fired = expectation(description: "Debounced wake/network trigger fires once")

        let observer = SystemNetworkWakeObserver(
            debounceSeconds: 0.12,
            enableSystemMonitors: false
        ) { reason in
            if recorder.append(reason) == 1 {
                fired.fulfill()
            }
        }

        observer.start()
        defer { observer.stop() }

        // Simulate a burst of wake + DHCP + IPv6 interface events inside the debounce window
        observer.notifyEvent(.networkChange)
        observer.notifyEvent(.wake)
        observer.notifyEvent(.networkChange)
        observer.notifyEvent(.networkChange)

        wait(for: [fired], timeout: 1.5)
        // Wait an extra debounce interval to prove no duplicate second invocation occurs
        Thread.sleep(forTimeInterval: 0.20)

        XCTAssertEqual(recorder.snapshot, [.wake], "Storm of 4 events must coalesce into 1 wake recovery")
    }

    func testNetworkWakeObserverStopCancelsPendingWorkItemCleanly() {
        let recorder = TriggerRecorder()

        let observer = SystemNetworkWakeObserver(
            debounceSeconds: 0.12,
            enableSystemMonitors: false
        ) { reason in
            recorder.append(reason)
        }

        observer.start()
        observer.notifyEvent(.networkChange)
        // Stop immediately before debounce window elapses
        observer.stop()
        Thread.sleep(forTimeInterval: 0.25)

        XCTAssertEqual(recorder.snapshot.count, 0, "stop() must cancel pending debounced trigger with zero leaks")
    }

    func testNetworkWakeObserverReentrantStopInsideCallbackDoesNotDeadlock() {
        let holder = ObserverBox()
        let completed = expectation(description: "Reentrant stop() inside onTrigger completes without deadlock")

        let observer = SystemNetworkWakeObserver(
            debounceSeconds: 0.05,
            enableSystemMonitors: false
        ) { reason in
            XCTAssertEqual(reason, .wake)
            holder.observer?.stop()
            holder.observer?.notifyEvent(.networkChange)
            completed.fulfill()
        }
        holder.observer = observer

        observer.start()
        observer.notifyEvent(.wake)

        wait(for: [completed], timeout: 1.5)
        Thread.sleep(forTimeInterval: 0.12)
        holder.observer = nil
    }

    func testNetworkWakeObserverDeallocatingInsideCallbackDoesNotDeadlock() {
        let holder = ObserverBox()
        let completed = expectation(description: "Deallocating observer inside onTrigger completes without deadlock")

        holder.observer = SystemNetworkWakeObserver(
            debounceSeconds: 0.05,
            enableSystemMonitors: false
        ) { reason in
            XCTAssertEqual(reason, .networkChange)
            holder.observer = nil
            completed.fulfill()
        }

        holder.observer?.start()
        holder.observer?.notifyEvent(.networkChange)

        wait(for: [completed], timeout: 1.5)
    }

    func testWave12CopyKeysHaveSixLocaleParity() {
        let keys = [
            "recover.title",
            "recover.btn",
            "recover.running",
            "recover.hint",
            "recover.done_simple",
            "recover.done_with_count"
        ]
        for locale in ["en", "zh-Hans", "zh-Hant", "ja", "de", "ar"] {
            for key in keys {
                XCTAssertTrue(
                    UiCopyCatalog.hasDirectTranslation(key: key, locale: locale),
                    "Missing Wave 12B key '\(key)' in locale '\(locale)'"
                )
            }
        }
    }

    @MainActor
    func testFormatNetworkRecoverSummaryIsCalmHumanCopy() {
        let suite = "dev.flx.tests.wave12.copy.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defaults.removePersistentDomain(forName: suite)

        let zhStore = GlobalLocaleStore(defaults: defaults, preferredLanguages: ["zh-Hans"])
        zhStore.setPreference("zh-Hans")
        let vm = AppViewModel(
            transport: UdsRpcClient(socketPath: "/tmp/flx-nonexistent-w12.sock"),
            themeController: ThemeController(defaults: defaults),
            localeStore: zhStore
        )

        let zeroResult = NetworkRecoverResult(
            stateVersion: 2,
            reason: "manual",
            clearedSessions: 0,
            clearedDnsEntries: 0,
            resetCircuits: 0,
            clearedFailedNodes: 0,
            trackedNodes: 0
        )
        XCTAssertEqual(vm.formatNetworkRecoverSummary(zeroResult), "已刷新连接池与 DNS 缓存")

        let nonzeroResult = NetworkRecoverResult(
            stateVersion: 3,
            reason: "wake",
            clearedSessions: 2,
            clearedDnsEntries: 4,
            resetCircuits: 1,
            clearedFailedNodes: 0,
            trackedNodes: 3
        )
        XCTAssertEqual(vm.formatNetworkRecoverSummary(nonzeroResult), "已刷新连接池与 DNS 缓存（重置 7 项）")
    }

    @MainActor
    func testLiveRustDaemonWave12NetworkRecoverE2E() async throws {
        let env = ProcessInfo.processInfo.environment
        guard let binPath = env["FLX_LIVE_DAEMON_BIN"] ?? env["FLX_DAEMON_BIN"],
              !binPath.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            throw XCTSkip("Set FLX_LIVE_DAEMON_BIN to run Wave 12A real Rust UDS E2E")
        }

        let runtimeDir = try EmbeddedDaemonManager.makeIsolatedTempDirectory(prefix: "flx-w12")
        let config = EmbeddedDaemonConfig(
            binaryURL: URL(fileURLWithPath: binPath),
            runtimeDirectory: runtimeDir,
            mixedListenAddr: "127.0.0.1:0",
            confirmMs: 10_000,
            startupTimeoutSeconds: 8.0,
            shutdownTimeoutSeconds: 3.0,
            removeRuntimeDirectoryOnStop: true,
            extraEnvironment: ["FLX_SYSPROXY_DRY_RUN": "1"]
        )
        let daemon = EmbeddedDaemonManager(config: config)
        defer { daemon.stop() }

        try daemon.start()
        let daemonPid = try XCTUnwrap(daemon.processIdentifier)
        let client = daemon.makeRpcClient(defaultLocale: "zh-Hans", timeoutSeconds: 8.0)

        let suite = "dev.flx.tests.wave12.e2e.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defaults.removePersistentDomain(forName: suite)
        let vm = AppViewModel(
            transport: client,
            themeController: ThemeController(defaults: defaults),
            localeStore: GlobalLocaleStore(defaults: defaults, preferredLanguages: ["zh-Hans"])
        )

        // 1. Untrusted external actor MUST be rejected (matching contracts/rpc-contract-vectors.json)
        let untrusted = await client.recoverNetwork(
            reason: "untrusted_probe",
            actorKind: "ai",
            actorId: "ext",
            trust: "untrusted_external"
        )
        XCTAssertFalse(untrusted.ok)
        XCTAssertEqual(untrusted.code, .unauthorized)

        // 2. Direct UDS RPC `network.recover` with reason="wake" decodes exact Wave 12A contract fields
        await vm.refreshIfChanged(force: true)
        let versionBefore = vm.lastRenderedStateVersion

        let wakeEnv = await client.recoverNetwork(reason: NetworkRecoverReason.wake.rawValue)
        XCTAssertTrue(wakeEnv.ok, "network.recover failed: \(wakeEnv.diagnostic ?? wakeEnv.message)")
        XCTAssertEqual(wakeEnv.code, .ok)
        let wakeDecoded = try XCTUnwrap(wakeEnv.facts.decode(NetworkRecoverResult.self))
        XCTAssertEqual(wakeDecoded.reason, "wake")
        XCTAssertGreaterThan(wakeDecoded.stateVersion, versionBefore)
        XCTAssertGreaterThanOrEqual(wakeDecoded.clearedSessions, 0)
        XCTAssertGreaterThanOrEqual(wakeDecoded.clearedDnsEntries, 0)
        XCTAssertGreaterThanOrEqual(wakeDecoded.resetCircuits, 0)
        XCTAssertGreaterThanOrEqual(wakeDecoded.clearedFailedNodes, 0)
        XCTAssertGreaterThanOrEqual(wakeDecoded.trackedNodes, 0)
        XCTAssertNotNil(wakeDecoded.nodeHealth)

        // 3. ViewModel `recoverNetwork(reason: .manual)` updates state & calm human feedback
        let okManual = await vm.recoverNetwork(reason: .manual)
        XCTAssertTrue(okManual)
        XCTAssertFalse(vm.isNetworkRecoverError)
        XCTAssertEqual(vm.lastNetworkRecoverResult?.reason, "manual")
        XCTAssertGreaterThan(vm.lastRenderedStateVersion, wakeDecoded.stateVersion)
        XCTAssertEqual(vm.networkRecoverStatusMessage, "已刷新连接池与 DNS 缓存")

        // 4. Clean daemon termination
        daemon.stop()
        XCTAssertEqual(Darwin.kill(daemonPid, 0), -1)
        XCTAssertEqual(errno, ESRCH)
    }
}
