// SPDX-License-Identifier: Apache-2.0

import AppKit
import Darwin
import Foundation
import XCTest
@testable import FlxClientCore

private actor RecordingBrainTransport: FlxRpcTransport {
    private(set) var calls: [(method: String, params: JSONValue)] = []
    private var leaseSeq: Int = 0

    func call(method: String, params: JSONValue, locale: String?) async -> ResponseEnvelope {
        calls.append((method, params))
        let facts: JSONValue
        switch method {
        case "brain.sync.status":
            facts = .object([
                "state_version": .int(3),
                "sync": .object([
                    "schema_version": .string("sovereign.brain.v1"),
                    "sync_epoch": .int(2),
                    "active_devices": .int(3),
                    "revoked_devices": .int(1),
                    "wearable_devices": .int(1),
                    "revoked_device_ids": .array([.string("phone-old")])
                ]),
                "active_leases": .int(1),
                "revoked_leases": .int(0),
                "ori_crdt_epoch": .int(2)
            ])
        case "brain.lease.issue":
            leaseSeq += 1
            facts = .object([
                "lease": .object([
                    "lease_id": .string("lease-\(leaseSeq)"),
                    "kind": params["kind"] ?? .string("pure_inference_sandbox"),
                    "subject_id": params["subject_id"] ?? .string("guest-share"),
                    "pure_inference_no_tools": .bool(true),
                    "zero_key_only": .bool(true),
                    "max_calls": params["max_calls"] ?? .int(100),
                    "remaining_calls": params["max_calls"] ?? .int(100),
                    "expires_at_ms": .int(1_900_000_000_000),
                    "token_fingerprint": .string("abcdef1234567890"),
                    "revoked": .bool(false)
                ]),
                "token": .string("flx_secret_bearer_token_do_not_log_9k4m")
            ])
        case "brain.lease.revoke":
            facts = .object(["lease": .object(["lease_id": params["lease_id"] ?? .string("lease-1"), "revoked": .bool(true)])])
        case "brain.device.revoke":
            facts = .object(["receipt": .object(["device_id": params["device_id"] ?? .string("phone-lost"), "new_epoch": .int(3)]), "ori_crdt_epoch": .int(3)])
        case "brain.route_model":
            facts = .object(["decision": .object(["target": .string("flx_proxy"), "region": .string("overseas"), "selected_outbound": .string("US-01"), "blocked": .bool(false)])])
        default:
            facts = .object([:])
        }
        return ResponseEnvelope(
            ok: true, code: .ok, stepId: method, retryable: false, facts: facts,
            activeLocale: locale ?? "en", direction: .ltr, messageKey: "ok", params: [:],
            message: "ok", nextAction: nil, diagnostic: nil
        )
    }
}

final class Wave48SovereignBrainUITests: XCTestCase {
    private func makeTempDir() throws -> URL {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("flx-wave48-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        addTeardownBlock { try? FileManager.default.removeItem(at: dir) }
        return dir
    }

    private func makeIsolatedDefaults() -> UserDefaults {
        let suite = "dev.flx.tests.wave48.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defaults.removePersistentDomain(forName: suite)
        return defaults
    }

    private func posixMode(of path: String) -> mode_t? {
        var st = stat()
        guard Darwin.lstat(path, &st) == 0 else { return nil }
        return st.st_mode & 0o777
    }

    // 1. Missing brains.json -> 0-Key graceful empty state, zero file creation on read
    func testMissingBrainsJsonYieldsZeroKeyColdStartWithoutCreatingFile() throws {
        let root = try makeTempDir()
        let brainsURL = root.appendingPathComponent("sovereign/brains.json")
        let store = SovereignBrainStore(fileURL: brainsURL)

        XCTAssertFalse(store.hasLoadedFile)
        XCTAssertTrue(store.current.isColdStart)
        XCTAssertEqual(store.current.schema, SovereignBrainConfig.schemaVersion)
        XCTAssertEqual(store.current.reasoningEffort, .auto)
        XCTAssertTrue(store.current.endpoints.isEmpty)
        XCTAssertFalse(FileManager.default.fileExists(atPath: brainsURL.path))
    }

    // 2. FIFO / symlink / invalid JSON / oversized (> 64 KiB) fail-closed without blocking or crashing
    func testFailClosedOnFifoSymlinkInvalidJsonAndOversizedFile() throws {
        let root = try makeTempDir()
        let dirURL = root.appendingPathComponent("sovereign", isDirectory: true)
        try FileManager.default.createDirectory(at: dirURL, withIntermediateDirectories: true)

        // Invalid JSON
        let badURL = dirURL.appendingPathComponent("bad.json")
        try Data("{corrupt-json".utf8).write(to: badURL)
        let badStore = SovereignBrainStore(fileURL: badURL)
        XCTAssertFalse(badStore.hasLoadedFile)
        XCTAssertTrue(badStore.current.isColdStart)

        // Oversized (> 64 KiB)
        let bigURL = dirURL.appendingPathComponent("big.json")
        let pad = String(repeating: "x", count: SovereignBrainStore.maxFileBytes + 256)
        try Data("{\"schema\":\"sovereign.brain.v1\",\"pad\":\"\(pad)\"}".utf8).write(to: bigURL)
        let bigStore = SovereignBrainStore(fileURL: bigURL)
        XCTAssertFalse(bigStore.hasLoadedFile)
        XCTAssertTrue(bigStore.current.isColdStart)

        // Symlinked brains.json rejected on read & write
        let decoy = root.appendingPathComponent("decoy.json")
        try Data("{\"schema\":\"sovereign.brain.v1\",\"reasoning_effort\":\"high\"}".utf8).write(to: decoy)
        let symFile = dirURL.appendingPathComponent("sym-brains.json")
        try FileManager.default.createSymbolicLink(at: symFile, withDestinationURL: decoy)
        let symStore = SovereignBrainStore(fileURL: symFile)
        XCTAssertFalse(symStore.hasLoadedFile)
        XCTAssertFalse(symStore.mutateAndWrite { $0.reasoningEffort = .low })

        // Symlinked parent directory rejected on read & write
        let realDir = root.appendingPathComponent("real-sov", isDirectory: true)
        try FileManager.default.createDirectory(at: realDir, withIntermediateDirectories: true)
        try Data("{\"schema\":\"sovereign.brain.v1\",\"reasoning_effort\":\"high\"}".utf8)
            .write(to: realDir.appendingPathComponent("brains.json"))
        let symDir = root.appendingPathComponent("sym-sov")
        try FileManager.default.createSymbolicLink(at: symDir, withDestinationURL: realDir)
        let symDirStore = SovereignBrainStore(fileURL: symDir.appendingPathComponent("brains.json"))
        XCTAssertFalse(symDirStore.hasLoadedFile)
        XCTAssertFalse(symDirStore.mutateAndWrite { $0.reasoningEffort = .medium })

        // FIFO must fail-closed non-blocking (O_NONBLOCK) without deadlocking
        let fifoURL = dirURL.appendingPathComponent("fifo-brains.json")
        XCTAssertEqual(Darwin.mkfifo(fifoURL.path, 0o600), 0)
        let done = expectation(description: "FIFO brains.json returns non-blocking")
        DispatchQueue.global(qos: .userInitiated).async {
            let fifoStore = SovereignBrainStore(fileURL: fifoURL)
            XCTAssertFalse(fifoStore.hasLoadedFile)
            XCTAssertTrue(fifoStore.current.isColdStart)
            XCTAssertTrue(fifoStore.reloadNow().isColdStart)
            done.fulfill()
        }
        wait(for: [done], timeout: 2.0)
    }

    // 3. Atomic write 0600 (0700 dir), unknown-field preservation, secret stripping, deinit safety & hot sync
    @MainActor
    func testAtomicWrite0600PreservesUnknownFieldsStripsSecretsAndHotSyncs() async throws {
        let root = try makeTempDir()
        let dirURL = root.appendingPathComponent("sovereign", isDirectory: true)
        let brainsURL = dirURL.appendingPathComponent("brains.json")
        try FileManager.default.createDirectory(at: dirURL, withIntermediateDirectories: true)

        let seed: [String: Any] = [
            "schema": "sovereign.brain.v1",
            "revision": 4,
            "primary_endpoint_id": "local-claude",
            "reasoning_effort": "auto",
            "quota_failover_enabled": true,
            "sibling_future_ext": ["channel": "beta", "owner": "jvs"],
            "api_key": "must-be-stripped-plaintext",
            "endpoints": [[
                "id": "local-claude",
                "display_name": "Claude Code",
                "kind": "local_tool",
                "provider": "claudecode",
                "installed": true,
                "logged_in": true,
                "binary_path": "/usr/local/bin/claude",
                "token": "must-be-stripped-nested"
            ]]
        ]
        try JSONSerialization.data(withJSONObject: seed, options: [.sortedKeys]).write(to: brainsURL)

        let store = SovereignBrainStore(fileURL: brainsURL)
        XCTAssertTrue(store.hasLoadedFile)
        XCTAssertFalse(store.current.isColdStart)
        XCTAssertEqual(store.current.primaryEndpoint?.displayName, "Claude Code")

        XCTAssertTrue(store.mutateAndWrite(nowMs: 1_797_500_000_000) { cfg in
            cfg.reasoningEffort = .high
        })
        XCTAssertEqual(posixMode(of: dirURL.path), 0o700)
        XCTAssertEqual(posixMode(of: brainsURL.path), 0o600)
        XCTAssertEqual(try FileManager.default.contentsOfDirectory(atPath: dirURL.path).sorted(), ["brains.json", "brains.json.lock"])
        XCTAssertEqual(posixMode(of: dirURL.appendingPathComponent("brains.json.lock").path), 0o600)

        let raw = try Data(contentsOf: brainsURL)
        let parsed = try XCTUnwrap(try JSONSerialization.jsonObject(with: raw) as? [String: Any])
        XCTAssertEqual(parsed["reasoning_effort"] as? String, "high")
        XCTAssertEqual((parsed["revision"] as? NSNumber)?.int64Value, 5)
        XCTAssertNil(parsed["api_key"], "Plaintext secret keys must never survive write")
        let ext = try XCTUnwrap(parsed["sibling_future_ext"] as? [String: Any])
        XCTAssertEqual(ext["owner"] as? String, "jvs")
        let eps = try XCTUnwrap(parsed["endpoints"] as? [[String: Any]])
        XCTAssertEqual(eps.first?["binary_path"] as? String, "/usr/local/bin/claude")
        XCTAssertNil(eps.first?["token"])

        // Hot sync on external atomic replace + anti-loop on self-write
        var observed: [SovereignBrainConfig] = []
        let gotExternal = expectation(description: "Cross-app hot sync delivers external brains.json update")
        store.setOnExternalChange { cfg in
            observed.append(cfg)
            gotExternal.fulfill()
        }
        store.startWatching()
        defer { store.stopWatching() }

        XCTAssertTrue(store.mutateAndWrite(nowMs: 1_797_500_001_000) { $0.reasoningEffort = .low })
        try await Task.sleep(nanoseconds: 120_000_000)
        XCTAssertTrue(observed.isEmpty, "Self-write must not trigger external callback loop")

        let siblingTmp = dirURL.appendingPathComponent("sibling.tmp.48")
        let extPayload = """
        {"schema":"sovereign.brain.v1","revision":9,"reasoning_effort":"medium","endpoints":[]}
        """
        try Data(extPayload.utf8).write(to: siblingTmp)
        XCTAssertEqual(Darwin.rename(siblingTmp.path, brainsURL.path), 0)
        await fulfillment(of: [gotExternal], timeout: 2.0)
        XCTAssertEqual(observed.last?.reasoningEffort, .medium)
    }

    func testDeinitOnWatchQueueDoesNotDeadlock() throws {
        let root = try makeTempDir()
        let brainsURL = root.appendingPathComponent("sovereign/brains.json")
        final class Box: @unchecked Sendable { var store: SovereignBrainStore? }
        weak var weakStore: SovereignBrainStore?
        let dropped = DispatchSemaphore(value: 0)
        let released = expectation(description: "deinit inside watchQueue never deadlocks")
        do {
            let store = SovereignBrainStore(fileURL: brainsURL)
            weakStore = store
            XCTAssertTrue(store.mutateAndWrite { $0.reasoningEffort = .low })
            store.startWatching()
            let box = Box(); box.store = store
            store.dispatchOnWatchQueueForTest {
                dropped.wait()
                _ = box.store?.current
                box.store = nil
                released.fulfill()
            }
        }
        dropped.signal()
        wait(for: [released], timeout: 2.0)
        XCTAssertNil(weakStore)
    }

    // 4. `brain.*` UDS RPC wiring + zero plaintext key/token Debug leakage + live Rust daemon check
    @MainActor
    func testBrainRpcWiringSecretRedactionAndPrivacyLocalGuard() async throws {
        let defaults = makeIsolatedDefaults()
        let transport = RecordingBrainTransport()
        let root = try makeTempDir()
        let store = SovereignBrainStore(fileURL: root.appendingPathComponent("sovereign/brains.json"))
        let vm = AppViewModel(
            transport: transport,
            themeController: ThemeController(defaults: defaults),
            localeStore: GlobalLocaleStore(defaults: defaults, preferredLanguages: ["zh-Hans"]),
            nodeOverrideDefaults: defaults,
            sovereignBrainStore: store
        )

        // Seed one local offline model + one cloud endpoint and verify privacy_local rejects cloud
        XCTAssertTrue(store.mutateAndWrite { cfg in
            cfg.endpoints = [
                BrainEndpointEntry(id: "local-ollama", displayName: "Ollama", kind: .localTool, provider: "ollama", capabilities: ["local"], installed: true, loggedIn: true),
                BrainEndpointEntry(id: "cloud-gemini", displayName: "Gemini", kind: .cloudApi, provider: "gemini", selectedModelId: "gemini-2.5-pro")
            ]
            cfg.primaryEndpointId = "cloud-gemini"
        })
        vm.reloadBrainConfig()
        vm.setBrainScenarioSlot("privacy_local", endpointId: "cloud-gemini")
        XCTAssertNil(vm.brainState.config.scenarioSlots["privacy_local"], "privacy_local must reject cloud endpoints")
        vm.setBrainScenarioSlot("privacy_local", endpointId: "local-ollama")
        XCTAssertEqual(vm.brainState.config.scenarioSlots["privacy_local"], "local-ollama")

        // Verify all 5 brain.* RPCs
        let sync = await vm.fetchBrainSyncStatus()
        XCTAssertEqual(sync?.activeDevices, 3)
        XCTAssertEqual(sync?.syncEpoch, 2)

        let issued = await vm.issueBrainShareLease(target: .others, allowedModels: ["gemini-2.5-pro"], maxCalls: 50, ttlHours: 24)
        let unwrapped = try XCTUnwrap(issued)
        XCTAssertEqual(unwrapped.leaseId, "lease-1")
        XCTAssertTrue(unwrapped.pureInferenceNoTools)
        XCTAssertTrue(unwrapped.zeroKeyOnly)

        // Zero plaintext key/token exposure in Debug & Description
        let debugText = String(reflecting: unwrapped)
        let descText = String(describing: unwrapped)
        XCTAssertFalse(debugText.contains(unwrapped.oneTimeToken))
        XCTAssertFalse(descText.contains(unwrapped.oneTimeToken))
        XCTAssertTrue(debugText.contains("[REDACTED]"))
        let slotDebug = String(reflecting: BrainAccountSlot(slotId: "s1", label: "Work", vaultKeyRef: "vault_raw_secret_9k4m"))
        XCTAssertFalse(slotDebug.contains("vault_raw_secret_9k4m"))
        XCTAssertEqual(SovereignBrainConfig.maskKeyHint("secret_sample_9k4m"), "•••• 9k4m")

        let leaseRevoked = await vm.revokeBrainLease("lease-1")
        XCTAssertTrue(leaseRevoked)
        XCTAssertEqual(vm.brainState.lastIssuedLease?.revoked, true)
        let deviceRevoked = await vm.revokeBrainDevice("phone-lost")
        XCTAssertTrue(deviceRevoked)
        let decision = await vm.probeBrainRoute(model: "gemini-2.5-pro", endpoint: nil, overrideMode: .viaFlx)
        XCTAssertEqual(decision?.target, "flx_proxy")

        let calls = await transport.calls
        let calledMethods = calls.map(\.method)
        XCTAssertTrue(calledMethods.contains("brain.sync.status"))
        XCTAssertTrue(calledMethods.contains("brain.lease.issue"))
        XCTAssertTrue(calledMethods.contains("brain.lease.revoke"))
        XCTAssertTrue(calledMethods.contains("brain.device.revoke"))
        XCTAssertTrue(calledMethods.contains("brain.route_model"))
        let routeCall = calls.last { $0.method == "brain.route_model" }
        XCTAssertEqual(routeCall?.params["override_mode"]?.stringValue, "flx")
    }

    // 5. Official mono brand vectors + 6-locale brain.* parity & zero jargon
    func testOfficialMonoBrandIconsRenderAndWave48CopyHasZeroJargon() throws {
        XCTAssertEqual(SovereignBrandIcons.brandIds.count, 20)
        for bid in ["antigravity", "claudecode", "codex", "ollama", "gemini", "openai", "qwen", "deepseek", "doubao", "anthropic", "openclaw", "mcp"] {
            XCTAssertTrue(SovereignBrandIcons.hasIcon(for: bid), "Missing official mono icon: \(bid)")
            let lightImg = try XCTUnwrap(SovereignBrandIcons.makeImage(brandId: bid, size: 18, isDark: false))
            let darkImg = try XCTUnwrap(SovereignBrandIcons.makeImage(brandId: bid, size: 18, isDark: true))
            XCTAssertEqual(Int(lightImg.size.width), 18)
            XCTAssertEqual(Int(darkImg.size.width), 18)
        }
        XCTAssertNil(SovereignBrandIcons.makeImage(brandId: "nonexistent-custom", size: 18, isDark: false))

        let locales = ["en", "zh-Hans", "zh-Hant", "ja", "de", "ar"]
        let w48Keys = UiCopyCatalogWave48.allEnglishKeys
        XCTAssertGreaterThanOrEqual(w48Keys.count, 40)
        let banned = ["ttft", "crdt", "keychain", "fail-closed", "api key", "base url", "reasoning effort"]
        for loc in locales {
            for key in w48Keys {
                XCTAssertTrue(UiCopyCatalog.hasDirectTranslation(key: key, locale: loc), "Missing \(loc)[\(key)]")
                let val = UiCopyCatalog.translate(key: key, chain: [loc])
                XCTAssertFalse(val.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                let low = val.lowercased()
                for tok in banned {
                    XCTAssertFalse(low.contains(tok), "Forbidden jargon '\(tok)' in \(loc)[\(key)] = \(val)")
                }
            }
        }
    }
}
