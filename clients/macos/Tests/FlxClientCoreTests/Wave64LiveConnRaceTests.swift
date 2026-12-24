// SPDX-License-Identifier: Apache-2.0

import Foundation
import XCTest
@testable import FlxClientCore

/// Deterministic gated transport that holds the first `conn.list` request on a real
/// Swift `CheckedContinuation` so a newer refresh, tab switch, close, or sheet dismiss
/// completes first, proving stale out-of-order responses are discarded by `liveConnRefreshGeneration`.
private actor GatedLiveConnTransport: FlxRpcTransport {
    private var listCallCount: Int = 0
    private var heldListContinuation: CheckedContinuation<Void, Never>?
    private var heldListWaiter: CheckedContinuation<Void, Never>?
    private var isFirstListHeld: Bool = false

    var holdNextListCall: Bool = false
    var activeConnections: [JSONValue] = []
    var closedConnections: [JSONValue] = []

    func armHoldOnNextListCall() {
        holdNextListCall = true
        isFirstListHeld = false
    }

    func setActiveConnections(_ items: [JSONValue]) { activeConnections = items }
    func setClosedConnections(_ items: [JSONValue]) { closedConnections = items }

    func waitUntilListCallHeld() async {
        if isFirstListHeld { return }
        await withCheckedContinuation { cont in
            heldListWaiter = cont
        }
    }

    func releaseHeldListCall() {
        isFirstListHeld = false
        heldListContinuation?.resume()
        heldListContinuation = nil
    }

    private func env(method: String, facts: JSONValue) -> ResponseEnvelope {
        ResponseEnvelope(
            ok: true, code: .ok, stepId: method, retryable: false, facts: facts,
            activeLocale: "en", direction: .ltr, messageKey: "ok",
            params: [:], message: "ok", nextAction: nil, diagnostic: nil
        )
    }

    func call(method: String, params: JSONValue, locale: String?) async -> ResponseEnvelope {
        switch method {
        case "conn.list":
            listCallCount += 1
            let state = params["state"]?.stringValue ?? "active"
            let snapshotActive = activeConnections
            let snapshotClosed = closedConnections
            if holdNextListCall {
                holdNextListCall = false
                await withCheckedContinuation { (cont: CheckedContinuation<Void, Never>) in
                    heldListContinuation = cont
                    isFirstListHeld = true
                    heldListWaiter?.resume()
                    heldListWaiter = nil
                }
            }
            let rows: [JSONValue]
            switch state {
            case "closed": rows = snapshotClosed
            case "all": rows = snapshotActive + snapshotClosed
            default: rows = snapshotActive
            }
            return env(method: method, facts: .object([
                "state_version": .int(Int64(listCallCount)),
                "state": .string(state),
                "count": .int(Int64(rows.count)),
                "total_matched": .int(Int64(rows.count)),
                "active_count": .int(Int64(snapshotActive.count)),
                "closed_history_count": .int(Int64(snapshotClosed.count)),
                "connections": .array(rows)
            ]))
        case "conn.close":
            let id = params["id"]?.stringValue ?? ""
            var closed = false
            if let idx = activeConnections.firstIndex(where: { $0["id"]?.stringValue == id }) {
                let removed = activeConnections.remove(at: idx)
                closedConnections.insert(removed, at: 0)
                closed = true
            }
            return env(method: method, facts: .object([
                "state_version": .int(99),
                "id": .string(id),
                "closed": .bool(closed),
                "cancelled": .bool(closed)
            ]))
        case "conn.stats":
            return env(method: method, facts: .object([
                "state_version": .int(10),
                "active_count": .int(Int64(activeConnections.count)),
                "closed_history_count": .int(Int64(closedConnections.count)),
                "max_active_conns": .int(512),
                "max_history_conns": .int(1024),
                "total_opened": .int(Int64(activeConnections.count + closedConnections.count)),
                "total_closed": .int(Int64(closedConnections.count)),
                "total_upload_bytes": .int(0),
                "total_download_bytes": .int(0),
                "by_outbound": .object([:])
            ]))
        case "network.roam_status":
            return env(method: method, facts: .object([
                "state_version": .int(10),
                "roam_epoch": .int(0),
                "roam_count": .int(0),
                "suppressed_debounces": .int(0),
                "in_flight": .bool(false),
                "closed_conns": .int(0),
                "closed_tunnels": .int(0),
                "refreshed_circles": .array([]),
                "refreshed_peers": .int(0),
                "skipped_revoked_peers": .int(0),
                "ladder_reset": .bool(false),
                "ladder_scopes_refreshed": .int(0),
                "circle_probe_timestamps_ms": .object([:])
            ]))
        default:
            return env(method: method, facts: .object([:]))
        }
    }
}

final class Wave64LiveConnRaceTests: XCTestCase {
    private func makeConn(id: String, host: String, state: String = "active") -> JSONValue {
        var obj: [String: JSONValue] = [
            "id": .string(id),
            "network": .string("tcp"),
            "host": .string(host),
            "port": .int(443),
            "rule_type": .string("DOMAIN"),
            "rule_payload": .string(host),
            "outbound": .string("DIRECT"),
            "state": .string(state),
            "upload_bytes": .int(10),
            "download_bytes": .int(20),
            "started_at_ms": .int(1_797_552_300_000),
            "duration_ms": .int(1000)
        ]
        if state == "closed" { obj["closed_at_ms"] = .int(1_797_552_301_000) }
        return .object(obj)
    }

    @MainActor
    private func makeViewModel(transport: GatedLiveConnTransport) -> AppViewModel {
        let suite = "dev.flx.tests.wave64.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite) ?? .standard
        defaults.removePersistentDomain(forName: suite)
        let localeStore = GlobalLocaleStore(defaults: defaults, preferredLanguages: ["en"], initialPreference: "en")
        let vm = AppViewModel(transport: transport, localeStore: localeStore, nodeOverrideDefaults: defaults)
        vm.connectionPhase = .connected
        return vm
    }

    @MainActor
    func testStaleRefreshResponseDiscardedOnFilterSwitchAndConnectionClose() async {
        let transport = GatedLiveConnTransport()
        await transport.setActiveConnections([
            makeConn(id: "stale-active-1", host: "a.example.com"),
            makeConn(id: "stale-active-2", host: "b.example.com")
        ])
        await transport.setClosedConnections([
            makeConn(id: "closed-fresh-1", host: "closed.example.com", state: "closed")
        ])
        let vm = makeViewModel(transport: transport)

        // 1. Tab switch race: slow .active refresh must not overwrite newer .closed refresh.
        await transport.armHoldOnNextListCall()
        let staleActiveTask = Task { await vm.refreshLiveConnectionsSnapshot() }
        await transport.waitUntilListCallHeld()

        vm.liveConnState.stateFilter = .closed
        let freshClosedOk = await vm.refreshLiveConnectionsSnapshot()
        XCTAssertTrue(freshClosedOk)
        XCTAssertEqual(vm.liveConnState.connections.map(\.id), ["closed-fresh-1"])
        XCTAssertFalse(vm.liveConnState.isLoading)

        await transport.releaseHeldListCall()
        let staleActiveApplied = await staleActiveTask.value
        XCTAssertFalse(staleActiveApplied, "Stale .active response must be discarded by generation check")
        XCTAssertEqual(vm.liveConnState.connections.map(\.id), ["closed-fresh-1"])
        XCTAssertFalse(vm.liveConnState.isLoading)

        // 2. Close-connection race: slow poll snapshot containing conn-1 must not flash conn-1 back.
        vm.liveConnState.stateFilter = .active
        await transport.armHoldOnNextListCall()
        let stalePollTask = Task { await vm.refreshLiveConnectionsSnapshot(silent: true) }
        await transport.waitUntilListCallHeld()

        let closed = await vm.closeLiveConnection(id: "stale-active-1", hostDisplay: "a.example.com:443")
        XCTAssertTrue(closed)
        XCTAssertEqual(vm.liveConnState.connections.map(\.id), ["stale-active-2"])

        await transport.releaseHeldListCall()
        let stalePollApplied = await stalePollTask.value
        XCTAssertFalse(stalePollApplied, "Stale poll response must not re-insert closed connection")
        XCTAssertEqual(vm.liveConnState.connections.map(\.id), ["stale-active-2"])

        // 3. Sheet dismiss race: closing sheet invalidates in-flight refresh.
        await transport.armHoldOnNextListCall()
        let staleBeforeClose = Task { await vm.refreshLiveConnectionsSnapshot() }
        await transport.waitUntilListCallHeld()

        vm.closeLiveConnectionsSheet()
        XCTAssertFalse(vm.liveConnState.isLoading)

        await transport.releaseHeldListCall()
        let appliedAfterDismiss = await staleBeforeClose.value
        XCTAssertFalse(appliedAfterDismiss)
        XCTAssertFalse(vm.liveConnState.isLoading)
    }
}
