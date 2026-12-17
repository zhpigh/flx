// SPDX-License-Identifier: Apache-2.0

import Darwin
import Foundation
import XCTest
@testable import FlxClientCore

private actor AuditCaptureTransport: FlxRpcTransport {
    private(set) var calls: [(method: String, params: JSONValue)] = []

    func call(method: String, params: JSONValue, locale: String?) async -> ResponseEnvelope {
        calls.append((method, params))
        let facts: JSONValue
        switch method {
        case "brain.route_model":
            facts = .object(["decision": .object(["target": .string("flx_proxy"), "region": .string("overseas"), "selected_outbound": .string("JP-01"), "blocked": .bool(false)])])
        case "brain.lease.issue":
            facts = .object([
                "lease": .object([
                    "lease_id": .string("bl-1-abcd1234"),
                    "kind": params["kind"] ?? .string("wearable_relay"),
                    "subject_id": params["subject_id"] ?? .string("watch-u"),
                    "pure_inference_no_tools": .bool(true),
                    "zero_key_only": .bool(true),
                    "max_calls": params["max_calls"] ?? .int(100),
                    "remaining_calls": params["max_calls"] ?? .int(100),
                    "expires_at_ms": .int(1_900_000_000_000),
                    "token_fingerprint": .string("0123456789abcdef"),
                    "revoked": .bool(false)
                ]),
                "token": .string("flxbl_00112233445566778899aabbccddeeff")
            ])
        case "brain.sync.status":
            facts = .object([
                "sync": .object(["sync_epoch": .int(1), "active_devices": .int(2), "revoked_devices": .int(0), "wearable_devices": .int(1), "revoked_device_ids": .array([])]),
                "active_leases": .int(1), "revoked_leases": .int(0), "ori_crdt_epoch": .int(1)
            ])
        default:
            facts = .object([:])
        }
        return ResponseEnvelope(
            ok: true, code: .ok, stepId: method, retryable: false, facts: facts,
            activeLocale: locale ?? "en", direction: .ltr, messageKey: "ok", params: [:],
            message: "ok", nextAction: nil, diagnostic: nil
        )
    }

    func reset() { calls.removeAll() }
}

final class Wave49BrainAuditRegressionTests: XCTestCase {
    private func makeTempDir() throws -> URL {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("flx-wave49-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        addTeardownBlock { try? FileManager.default.removeItem(at: dir) }
        return dir
    }

    @MainActor
    private func makeViewModel(transport: AuditCaptureTransport, dir: URL) -> AppViewModel {
        let suite = "dev.flx.tests.wave49.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defaults.removePersistentDomain(forName: suite)
        let store = SovereignBrainStore(fileURL: dir.appendingPathComponent("sovereign/brains.json"))
        return AppViewModel(
            transport: transport,
            themeController: ThemeController(defaults: defaults),
            localeStore: GlobalLocaleStore(defaults: defaults, preferredLanguages: ["en"]),
            nodeOverrideDefaults: defaults,
            sovereignBrainStore: store
        )
    }

    // P0-1: override_mode enum aligns strictly with Rust router.rs ("auto" / "direct" / "flx")
    @MainActor
    func testOverrideModeEnumMatchesRustRouterContract() async throws {
        XCTAssertEqual(BrainNetworkRoute.followFlxSmart.rpcOverrideMode, "auto")
        XCTAssertEqual(BrainNetworkRoute.direct.rpcOverrideMode, "direct")
        XCTAssertEqual(BrainNetworkRoute.viaFlx.rpcOverrideMode, "flx")
        XCTAssertEqual(BrainNetworkRoute.parse("flx"), .viaFlx)

        let dir = try makeTempDir()
        let transport = AuditCaptureTransport()
        let vm = makeViewModel(transport: transport, dir: dir)
        let dec = await vm.probeBrainRoute(model: "deepseek-chat", endpoint: nil, overrideMode: .viaFlx)
        XCTAssertEqual(dec?.target, "flx_proxy")
        let calls = await transport.calls
        XCTAssertEqual(calls.count, 1)
        XCTAssertEqual(calls.first?.method, "brain.route_model")
        XCTAssertEqual(calls.first?.params["override_mode"]?.stringValue, "flx")
    }

    // P0-2: wearable_relay must pass device_id + parent_device_id and block pre-RPC if either is empty
    @MainActor
    func testWearableRelayRequiresDeviceIdsAndForwardsThemToRpc() async throws {
        let dir = try makeTempDir()
        let transport = AuditCaptureTransport()
        let vm = makeViewModel(transport: transport, dir: dir)

        // Missing both -> intercepted locally, 0 RPCs
        let missingBoth = await vm.issueBrainShareLease(target: .wearables, allowedModels: ["gpt-4o"])
        XCTAssertNil(missingBoth)
        XCTAssertNotNil(vm.brainState.shareError)
        let countAfterMissingBoth = await transport.calls.count
        XCTAssertEqual(countAfterMissingBoth, 0)

        // Missing parent -> intercepted locally, 0 RPCs
        vm.brainState.wearableDeviceIdInput = "watch-01"
        vm.brainState.wearableParentDeviceIdInput = "   "
        let missingParent = await vm.issueBrainShareLease(target: .wearables, allowedModels: ["gpt-4o"])
        XCTAssertNil(missingParent)
        let countAfterMissingParent = await transport.calls.count
        XCTAssertEqual(countAfterMissingParent, 0)

        // Both present via state -> RPC sent with exact device_id & parent_device_id
        vm.brainState.wearableParentDeviceIdInput = "phone-01"
        let okLease = await vm.issueBrainShareLease(target: .wearables, allowedModels: ["gpt-4o"], ttlHours: 6)
        XCTAssertNotNil(okLease)
        let issueCall = await transport.calls.first { $0.method == "brain.lease.issue" }
        XCTAssertEqual(issueCall?.params["kind"]?.stringValue, "wearable_relay")
        XCTAssertEqual(issueCall?.params["device_id"]?.stringValue, "watch-01")
        XCTAssertEqual(issueCall?.params["parent_device_id"]?.stringValue, "phone-01")
        XCTAssertEqual(issueCall?.params["ttl_secs"]?.uint64Value, 21_600)
    }

    // P1-2: Unconfigured cloud test_fetch (both model & endpoint empty) intercepted pre-RPC
    @MainActor
    func testUnconfiguredCloudTestFetchInterceptedBeforeRpc() async throws {
        let dir = try makeTempDir()
        let transport = AuditCaptureTransport()
        let vm = makeViewModel(transport: transport, dir: dir)

        let res1 = await vm.probeBrainRoute(model: nil, endpoint: nil)
        XCTAssertNil(res1)
        XCTAssertNotNil(vm.brainState.cloudNotice)
        XCTAssertFalse(vm.brainState.cloudNotice?.isEmpty ?? true)
        let count1 = await transport.calls.count
        XCTAssertEqual(count1, 0, "Empty model & endpoint must never invoke brain.route_model")

        let res2 = await vm.probeBrainRoute(model: "   ", endpoint: "\n\t")
        XCTAssertNil(res2)
        let count2 = await transport.calls.count
        XCTAssertEqual(count2, 0)

        // Providing custom endpoint alone clears notice and invokes RPC
        let res3 = await vm.probeBrainRoute(model: nil, endpoint: "https://api.openai.com/v1")
        XCTAssertNotNil(res3)
        XCTAssertNil(vm.brainState.cloudNotice)
        let calls3 = await transport.calls
        XCTAssertEqual(calls3.count, 1)
        XCTAssertEqual(calls3.first?.params["endpoint"]?.stringValue, "https://api.openai.com/v1")
    }

    // P1-3: Share TTL options aligned strictly to daemon max (1h / 6h / 24h), no silent clamping
    @MainActor
    func testShareExpiryAlignedToDaemonMaxAndRejectsOverLimit() async throws {
        XCTAssertEqual(BrainShareTarget.maxLeaseTtlHours, 24)
        XCTAssertEqual(BrainShareTarget.expiryHours(forIndex: 0), 1)
        XCTAssertEqual(BrainShareTarget.expiryHours(forIndex: 1), 6)
        XCTAssertEqual(BrainShareTarget.expiryHours(forIndex: 2), 24)

        let dir = try makeTempDir()
        let transport = AuditCaptureTransport()
        let vm = makeViewModel(transport: transport, dir: dir)
        XCTAssertEqual(vm.brainState.shareExpiryIndex, 2)

        for badHours in [0, -1, 25, 168, 720] {
            let res = await vm.issueBrainShareLease(target: .others, allowedModels: ["gpt-4o"], ttlHours: badHours)
            XCTAssertNil(res, "ttlHours=\(badHours) must be rejected without silent clamping")
            XCTAssertNotNil(vm.brainState.shareError)
        }
        let callsAfterBad = await transport.calls.count
        XCTAssertEqual(callsAfterBad, 0)

        let ok1h = await vm.issueBrainShareLease(target: .others, allowedModels: ["gpt-4o"], ttlHours: 1)
        XCTAssertNotNil(ok1h)
        let issueCall = await transport.calls.first { $0.method == "brain.lease.issue" }
        XCTAssertEqual(issueCall?.params["ttl_secs"]?.uint64Value, 3_600)
    }

    // P1-4: Truncated & malformed brand icon streams fail closed with nil and never crash
    func testTruncatedAndMalformedBrandIconsFailClosed() throws {
        // Build a valid 1-icon blob exercising all 5 opcodes: move(0), line(1), quad(2), cubic(3), close(4)
        let idBytes = Array("t".utf8)
        let pathOps: [UInt8] = [
            0, 20, 20,                         // move (2 bytes)
            1, 80, 20,                         // line (2 bytes)
            2, 90, 50, 80, 80,                 // quad (4 bytes)
            3, 60, 90, 40, 90, 20, 80,         // cubic (6 bytes)
            4                                  // close (0 bytes)
        ]
        var blob: [UInt8] = [
            1, 0,                              // count = 1
            UInt8(idBytes.count), 1            // idLen = 1, pathCount = 1
        ]
        blob.append(contentsOf: idBytes)
        let pathStart = blob.count
        blob.append(contentsOf: [
            0, 255, 5, 0                       // evenOdd=0, alpha=255, opCount=5
        ])
        blob.append(contentsOf: pathOps)

        // Full valid blob parses and renders cleanly
        let validMap = SovereignBrandIcons.parseIndex(from: blob)
        XCTAssertEqual(validMap.count, 1)
        XCTAssertNotNil(SovereignBrandIcons.renderImage(from: blob, start: pathStart, pathCount: 1, size: 18, isDark: false))

        // Every strict truncation length 0..<blob.count MUST fail-closed (never crash, return empty/nil)
        for cut in 0..<blob.count {
            let truncated = Array(blob.prefix(cut))
            XCTAssertTrue(SovereignBrandIcons.parseIndex(from: truncated).isEmpty, "parseIndex must fail-closed at len=\(cut)")
            XCTAssertNil(SovereignBrandIcons.renderImage(from: truncated, start: pathStart, pathCount: 1, size: 18, isDark: false), "renderImage must fail-closed at len=\(cut)")
        }

        // Unknown opcode (0x05, 0xFF) & negative start/pathCount fail-closed
        var badOpBlob = blob
        badOpBlob[pathStart + 4] = 0x05
        XCTAssertTrue(SovereignBrandIcons.parseIndex(from: badOpBlob).isEmpty)
        XCTAssertNil(SovereignBrandIcons.renderImage(from: badOpBlob, start: pathStart, pathCount: 1, size: 18, isDark: true))
        XCTAssertNil(SovereignBrandIcons.renderImage(from: blob, start: -1, pathCount: 1, size: 18, isDark: false))
        XCTAssertNil(SovereignBrandIcons.renderImage(from: blob, start: pathStart, pathCount: -1, size: 18, isDark: false))
    }

    // P1-1: Concurrent atomicWrite serialized via flock(.lock) with zero lost updates & symlink .lock fail-closed
    func testConcurrentAtomicWriteFlockHasZeroLostUpdates() throws {
        let dir = try makeTempDir()
        let sovDir = dir.appendingPathComponent("sovereign", isDirectory: true)
        let jsonURL = sovDir.appendingPathComponent("concurrent.json")
        let channel = SovereignJsonFileChannel(fileURL: jsonURL, queueLabel: "dev.flx.tests.w49.flock", tmpPrefix: "concurrent.json")

        let writers = 16
        let group = DispatchGroup()
        let resultsLock = NSLock()
        var allOk = true
        for i in 0..<writers {
            group.enter()
            DispatchQueue.global(qos: .userInitiated).async {
                let ok = channel.atomicWrite(mutate: { existing in
                    var dict = existing ?? [:]
                    let prev = (dict["counter"] as? NSNumber)?.intValue ?? 0
                    // Small deliberate yield inside critical section to expose any missing flock serialization
                    usleep(1_000)
                    dict["counter"] = prev + 1
                    dict["w_\(i)"] = i
                    return dict
                })
                if !ok { resultsLock.withLock { allOk = false } }
                group.leave()
            }
        }
        XCTAssertEqual(group.wait(timeout: .now() + 10.0), .success)
        XCTAssertTrue(allOk, "All concurrent flock-serialized atomicWrite calls must succeed")

        let finalDict = try XCTUnwrap(channel.readNow())
        XCTAssertEqual((finalDict["counter"] as? NSNumber)?.intValue, writers, "flock must prevent lost updates")
        for i in 0..<writers {
            XCTAssertEqual((finalDict["w_\(i)"] as? NSNumber)?.intValue, i, "Writer \(i) update must not be lost")
        }

        // Verify .lock file is 0600 and symlinked .lock fails closed
        let lockPath = sovDir.appendingPathComponent("concurrent.json.lock").path
        var st = stat()
        XCTAssertEqual(Darwin.lstat(lockPath, &st), 0)
        XCTAssertEqual(st.st_mode & 0o777, 0o600)

        let symDir = dir.appendingPathComponent("sym-lock-test", isDirectory: true)
        try FileManager.default.createDirectory(at: symDir, withIntermediateDirectories: true)
        let decoy = dir.appendingPathComponent("decoy.lock")
        try Data().write(to: decoy)
        try FileManager.default.createSymbolicLink(at: symDir.appendingPathComponent("prefs.json.lock"), withDestinationURL: decoy)
        let symStore = SovereignPrefsStore(fileURL: symDir.appendingPathComponent("prefs.json"))
        XCTAssertFalse(symStore.write(language: "ja", theme: .dark), "Symlinked .lock file must fail-closed via O_NOFOLLOW")
    }
}
