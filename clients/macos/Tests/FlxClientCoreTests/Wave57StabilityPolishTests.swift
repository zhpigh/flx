// SPDX-License-Identifier: Apache-2.0

import Darwin
import Foundation
import XCTest
@testable import FlxClientCore

private actor Wave57RecordingTransport: FlxRpcTransport {
    private(set) var calls: [(method: String, params: JSONValue)] = []
    var routeTarget: String = "flx_proxy"
    var routeOutbound: String? = "US-01"
    var routeBlocked: Bool = false

    func setRoute(target: String, outbound: String?, blocked: Bool = false) {
        routeTarget = target; routeOutbound = outbound; routeBlocked = blocked
    }

    func call(method: String, params: JSONValue, locale: String?) async -> ResponseEnvelope {
        calls.append((method, params))
        let facts: JSONValue
        switch method {
        case "brain.route_model":
            var dec: [String: JSONValue] = [
                "target": .string(routeTarget),
                "region": .string(routeTarget == "direct" ? "domestic_cn" : "overseas"),
                "blocked": .bool(routeBlocked)
            ]
            if let out = routeOutbound { dec["selected_outbound"] = .string(out) }
            facts = .object(["decision": .object(dec)])
        case "liquid.policy":
            facts = .object([
                "state_version": .int(21),
                "liquid": .object([
                    "local_node_id": .string("local-mac"),
                    "share_egress": .string("auto"),
                    "paired_nodes_count": .int(1),
                    "verified_egress_count": .int(1),
                    "active_edges_count": .int(1),
                    "active_route_cache_count": .int(1),
                    "active_pins_count": .int(1),
                    "hysteresis_holds": .int(0),
                    "route_switches": .int(0),
                    "end_state_truth": .string("verified")
                ])
            ])
        case "liquid.route":
            facts = .object([
                "decision": .object([
                    "target": params["target"] ?? .string(""),
                    "selected_kind": .string("peer_single_hop_egress"),
                    "estimated_rtt_ms": .int(42),
                    "end_state_truth": .string("verified")
                ])
            ])
        case "pair.create":
            facts = .object([
                "state_version": .int(22),
                "uri": .string("flx://pair?v=2&token=ephemeral_test_tok&pub=abcd"),
                "relay_url": .string(""),
                "pubkey_hex": .string("abcd"),
                "pubkey_fingerprint": .string("fp:abcd"),
                "token_fingerprint_sha256": .string("0123456789abcdef0123456789abcdef"),
                "routing_tag": .string("a1b2c3d4"),
                "expires_at": .int(0),
                "ttl_secs": .int(0)
            ])
        default:
            facts = .object([:])
        }
        return ResponseEnvelope(
            ok: true, code: .ok, stepId: method, retryable: false, facts: facts,
            activeLocale: locale ?? "zh-Hans", direction: .ltr, messageKey: "ok",
            params: [:], message: "ok", nextAction: nil, diagnostic: nil
        )
    }
}

final class Wave57StabilityPolishTests: XCTestCase {
    private func makeTempDir() throws -> URL {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("flx-wave57-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        addTeardownBlock { try? FileManager.default.removeItem(at: dir) }
        return dir
    }

    @MainActor
    private func makeViewModel(
        transport: Wave57RecordingTransport,
        dir: URL,
        locale: String = "zh-Hans"
    ) -> (AppViewModel, SovereignBrainStore) {
        let suite = "dev.flx.tests.wave57.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite) ?? .standard
        defaults.removePersistentDomain(forName: suite)
        let store = SovereignBrainStore(fileURL: dir.appendingPathComponent("sovereign/brains.json"))
        let vm = AppViewModel(
            transport: transport,
            themeController: ThemeController(defaults: defaults),
            localeStore: GlobalLocaleStore(defaults: defaults, preferredLanguages: [locale], initialPreference: locale),
            nodeOverrideDefaults: defaults,
            sovereignBrainStore: store
        )
        return (vm, store)
    }

    // P1-1: Cloud key validation, masked persistence, zero plaintext leak & human route decision formatting
    @MainActor
    func testCloudBrainKeyValidationMaskedPersistenceAndRouteFormatting() async throws {
        let dir = try makeTempDir()
        let transport = Wave57RecordingTransport()
        let (vm, store) = makeViewModel(transport: transport, dir: dir, locale: "zh-Hans")

        // 1. Short key (< 8 chars) must NOT be silently discarded; triggers clear validation notice and 0 RPCs
        vm.brainState.cloudKeyInput = "short"
        let shortRes = await vm.submitCloudBrainTest(provider: "gemini", displayName: "Gemini")
        XCTAssertNil(shortRes)
        XCTAssertEqual(vm.brainState.cloudKeyInput, "short", "Invalid key must not be silently dropped")
        XCTAssertNotNil(vm.brainState.cloudNotice)
        let countAfterShort = await transport.calls.count
        XCTAssertEqual(countAfterShort, 0)

        // 2. Custom provider without address must NOT silently discard typed key
        vm.brainState.cloudKeyInput = "my_demo_secret_token_9z8y"
        vm.brainState.cloudBaseUrlInput = ""
        let customMissing = await vm.submitCloudBrainTest(provider: "custom_openai", displayName: "Custom")
        XCTAssertNil(customMissing)
        XCTAssertEqual(vm.brainState.cloudKeyInput, "my_demo_secret_token_9z8y")
        XCTAssertNotNil(vm.brainState.cloudNotice)

        // 3. Wave48BrainState Debug/Description must NEVER leak cloudKeyInput
        let stateDebug = String(reflecting: vm.brainState)
        XCTAssertFalse(stateDebug.contains("my_demo_secret_token_9z8y"))
        XCTAssertTrue(stateDebug.contains("[REDACTED]"))

        // 4. Valid key on preset provider persists ONLY masked placeholder (zero plaintext on disk) & probes route
        let secretSample = "demo_cloud_key_value_7m3p"
        vm.brainState.cloudKeyInput = secretSample
        await transport.setRoute(target: "flx_proxy", outbound: "JP-Tokyo", blocked: false)
        let decision = await vm.submitCloudBrainTest(provider: "gemini", displayName: "Gemini")
        XCTAssertEqual(decision?.target, "flx_proxy")
        XCTAssertEqual(vm.brainState.cloudKeyInput, "", "Plaintext input should be cleared once masked status is persisted")
        XCTAssertEqual(vm.brainState.lastRouteDecision?.selectedOutbound, "JP-Tokyo")

        let ep = try XCTUnwrap(vm.brainState.config.cloudEndpoints.first { $0.provider == "gemini" })
        XCTAssertEqual(ep.accountSlots.first?.label, "•••• 7m3p")
        let diskRaw = try String(contentsOf: store.fileURL, encoding: .utf8)
        XCTAssertFalse(diskRaw.contains(secretSample), "Plaintext access key must never be written to brains.json")
        XCTAssertTrue(diskRaw.contains("•••• 7m3p"))

        // 5. Real human-readable route decision copy for flx_proxy, direct, and blocked
        let flxText = vm.formatBrainRouteDecision(try XCTUnwrap(decision))
        XCTAssertTrue(flxText.contains("JP-Tokyo"))
        let directText = vm.formatBrainRouteDecision(BrainRouteDecisionView(target: "direct", region: "domestic_cn", selectedOutbound: nil, blocked: false))
        XCTAssertEqual(directText, vm.localeStore.ui("brain.cloud.route_result_direct"))
        let blockedText = vm.formatBrainRouteDecision(BrainRouteDecisionView(target: "direct", region: "overseas", selectedOutbound: nil, blocked: true))
        XCTAssertEqual(blockedText, vm.localeStore.ui("brain.cloud.route_result_blocked"))
    }

    // P1-2: pairRelayInput defaults to empty string (never prefilled with fake example domain)
    @MainActor
    func testPairRelayInputDefaultsEmptyAndOmitsFakeRelayInRpc() async throws {
        let dir = try makeTempDir()
        let transport = Wave57RecordingTransport()
        let (vm, _) = makeViewModel(transport: transport, dir: dir)

        XCTAssertEqual(vm.pairRelayInput, "", "pairRelayInput must default to empty string")
        await vm.createPairingCode()
        let pairCall = await transport.calls.first { $0.method == "pair.create" }
        XCTAssertNotNil(pairCall)
        XCTAssertNil(pairCall?.params["relay_url"], "Empty pairRelayInput must omit relay_url")
    }

    // P2-1 & P2-3: Unused copy keys removed & zero Swift force unwraps in clients/macos/Sources/
    func testUnusedCopyKeysRemovedAndZeroForceUnwrapsInSources() throws {
        for loc in ["en", "zh-Hans", "zh-Hant", "ja", "de", "ar"] {
            XCTAssertFalse(UiCopyCatalog.hasDirectTranslation(key: "settings.coming_soon", locale: loc))
            XCTAssertFalse(UiCopyCatalog.hasDirectTranslation(key: "settings.ai_models_hint", locale: loc))
        }
        let macosRoot = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
        let sourcesDir = macosRoot.appendingPathComponent("Sources")
        let forcePattern = try NSRegularExpression(pattern: #"([A-Za-z0-9_)\]]|\?)!(?!=)"#)
        let enumerator = FileManager.default.enumerator(at: sourcesDir, includingPropertiesForKeys: nil)
        while let url = enumerator?.nextObject() as? URL {
            guard url.pathExtension == "swift" else { continue }
            let content = try String(contentsOf: url, encoding: .utf8)
            XCTAssertFalse(content.contains("settings.coming_soon"), "Dead copy key referenced in \(url.lastPathComponent)")
            XCTAssertFalse(content.contains("settings.ai_models_hint"), "Dead copy key referenced in \(url.lastPathComponent)")
            for (idx, line) in content.split(separator: "\n", omittingEmptySubsequences: false).enumerated() {
                let code = String(line).components(separatedBy: "//").first ?? ""
                let ns = code as NSString
                let hit = forcePattern.firstMatch(in: code, range: NSRange(location: 0, length: ns.length))
                XCTAssertNil(hit, "Forbidden Swift force unwrap in \(url.lastPathComponent):\(idx + 1): \(line)")
            }
        }
    }

    // P2-2: pinTrafficViaPeer removes hardcoded example.com:443, falls back to selected node or safe hint
    @MainActor
    func testPinTrafficViaPeerUsesSelectedNodeOrSafeHintInsteadOfExampleCom() async throws {
        let dir = try makeTempDir()
        let transport = Wave57RecordingTransport()
        let (vm, _) = makeViewModel(transport: transport, dir: dir)
        let peer = MeshPeerRecord(
            identity: PublicPeerIdentity(
                nodeId: "peer-1", pubkeyHex: "abcd",
                pubkeyFingerprint: "fp:abcd", hostname: "MacBook-Air", virtualIp: "100.64.0.2"
            ),
            linkTruth: .directVerified,
            lastRttMs: 18
        )

        // 1. Empty probe target + no active real node -> safe hint, 0 RPC calls, never example.com:443
        vm.liquidProbeTarget = ""
        await vm.pinTrafficViaPeer(peer)
        let callsEmpty = await transport.calls
        XCTAssertTrue(callsEmpty.isEmpty, "Empty target without active node must not invoke liquid.policy")
        XCTAssertEqual(vm.liquidError, vm.localeStore.ui("devices.pin_target_required"))

        // 2. Empty probe target + active real outbound node -> uses node's real host:port
        vm.nodes = [OutboundNode(name: "JP-01", protocolName: "vless", server: "jp1.real-edge.net", port: 8443)]
        vm.status = StatusSnapshot(
            stateVersion: 1, mode: .rule, selectedOutbound: "JP-01", theme: .system,
            effectiveTheme: .light, locale: "zh-Hans", activeLocale: "zh-Hans",
            fakeIp: false, sniffing: false, killSwitch: false, nodeCount: 1,
            activeLeases: 0, activeIsolatedProxies: 0, pendingTx: nil
        )
        await vm.pinTrafficViaPeer(peer)
        let policyCall = await transport.calls.first { $0.method == "liquid.policy" }
        XCTAssertEqual(policyCall?.params["pin_target"]?.stringValue, "jp1.real-edge.net:8443")
    }

    // P2-4: resolveConfigRevealTarget safely handles existing file, missing file, missing parent (0700), and symlinks
    func testConfigRevealTargetFallbackAndSymlinkProtection() throws {
        let root = try makeTempDir()
        let missingConfig = root.appendingPathComponent("sovereign/apps/flx/config.json")
        let parentDir = missingConfig.deletingLastPathComponent()

        // 1. Neither file nor parent exists -> creates parent with 0700 and reveals parent dir
        let created = try XCTUnwrap(Wave54ConfigState.resolveConfigRevealTarget(path: missingConfig.path))
        XCTAssertFalse(created.isFile)
        XCTAssertEqual(created.path, parentDir.path)
        var st = stat()
        XCTAssertEqual(Darwin.lstat(parentDir.path, &st), 0)
        XCTAssertEqual(st.st_mode & 0o777, 0o700)

        // 2. Existing regular config.json -> reveals file directly
        try Data("{}".utf8).write(to: missingConfig)
        let existing = try XCTUnwrap(Wave54ConfigState.resolveConfigRevealTarget(path: missingConfig.path))
        XCTAssertTrue(existing.isFile)
        XCTAssertEqual(existing.path, missingConfig.path)

        // 3. Symlinked parent directory -> fail closed (nil)
        let decoy = root.appendingPathComponent("decoy-dir", isDirectory: true)
        try FileManager.default.createDirectory(at: decoy, withIntermediateDirectories: true)
        let symParent = root.appendingPathComponent("sym-parent")
        try FileManager.default.createSymbolicLink(at: symParent, withDestinationURL: decoy)
        XCTAssertNil(Wave54ConfigState.resolveConfigRevealTarget(path: symParent.appendingPathComponent("config.json").path))
    }
}
