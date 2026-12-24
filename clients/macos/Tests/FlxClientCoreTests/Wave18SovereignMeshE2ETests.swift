// SPDX-License-Identifier: Apache-2.0

import Foundation
import XCTest
@testable import FlxClientCore

final class Wave18SovereignMeshE2ETests: XCTestCase {
    private func makeIsolatedDefaults() -> UserDefaults {
        let suite = "dev.flx.tests.w18c.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defaults.removePersistentDomain(forName: suite)
        return defaults
    }

    func testWave18CopyParityAndP2ClosureLabels() {
        let locales = ["en", "zh-Hans", "zh-Hant", "ja", "de", "ar"]
        let requiredKeys = [
            "pair.copy_link", "pair.copy_short", "pair.permanent_hint", "pair.regenerated_toast",
            "devices.pending_title", "devices.approve_trust", "devices.reject",
            "devices.disconnect", "devices.reconnect", "devices.disconnected", "devices.ctx_forget",
            "fw.blocked_title", "fw.open_settings", "fw.recheck", "fw.cleared_title",
            "subs.share_peer_section", "subs.share_request_btn", "subs.share_pending_section",
            "subs.share_mode_nodes_only", "subs.share_mode_full", "subs.share_revoke_btn"
        ]
        for loc in locales {
            for key in requiredKeys {
                XCTAssertTrue(
                    UiCopyCatalog.hasDirectTranslation(key: key, locale: loc),
                    "Missing Wave 18C translation for '\(key)' in locale '\(loc)'"
                )
            }
        }
        // bot:lux P2-1 exact label parity: "复制链接" <-> "复制短码"
        XCTAssertEqual(UiCopyCatalog.translate(key: "pair.copy_link", chain: ["zh-Hans"]), "复制链接")
        XCTAssertEqual(UiCopyCatalog.translate(key: "pair.copy_short", chain: ["zh-Hans"]), "复制短码")
        XCTAssertEqual(UiCopyCatalog.translate(key: "pair.copy_link", chain: ["en"]), "Copy Link")
    }

    func testPureNeutralCharcoalDarkPaletteHasZeroBlueTintAndNoPureBlack() throws {
        let thisFile = URL(fileURLWithPath: #filePath)
        let macosRoot = thisFile
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
        let paletteFile = macosRoot.appendingPathComponent("Sources/FlxMacApp/FlxThemePalette+SwiftUI.swift")
        let src = try String(contentsOf: paletteFile, encoding: .utf8)

        guard let darkRange = src.range(of: "static let dark = FlxCraftPalette("),
              let lightRange = src.range(of: "static let light = FlxCraftPalette(") else {
            XCTFail("Could not locate dark palette block")
            return
        }
        let darkBlock = String(src[darkRange.lowerBound..<lightRange.lowerBound])
        let neutralKeys = [
            "rail:", "listColumn:", "stage:", "cardSurface:", "cardSecondary:",
            "inputFill:", "chipActiveFill:", "chipActiveText:", "trackFill:",
            "thumbFill:", "textPrimary:", "textSecondary:", "textTertiary:", "popoverSurface:"
        ]
        let hexRegex = try NSRegularExpression(pattern: "0x([0-9A-Fa-f]{6})")
        var parsedTokens: [String: UInt32] = [:]
        for key in neutralKeys {
            guard let line = darkBlock.split(separator: "\n").first(where: { $0.contains(key) }) else {
                XCTFail("Missing dark palette token \(key)")
                continue
            }
            let s = String(line)
            let matches = hexRegex.matches(in: s, range: NSRange(s.startIndex..., in: s))
            guard let m = matches.first, let r = Range(m.range(at: 1), in: s),
                  let val = UInt32(s[r], radix: 16) else {
                XCTFail("Missing hex literal for dark token \(key): \(s)")
                continue
            }
            parsedTokens[key] = val
            let red = Int((val >> 16) & 0xFF)
            let green = Int((val >> 8) & 0xFF)
            let blue = Int(val & 0xFF)
            XCTAssertNotEqual(val, 0x000000, "Dark token \(key) must never be pure black #000000")
            XCTAssertEqual(abs(blue - red), 0, "Dark token \(key) (#\(s[r])) must have zero cool-blue bias |B-R| == 0")
            XCTAssertEqual(abs(green - red), 0, "Dark token \(key) (#\(s[r])) must be pure neutral charcoal")
        }
        // V1 pure-neutral obsidian dark surface ladder (flx-design.html SSOT)
        XCTAssertEqual(parsedTokens["stage:"], 0x0A0A0A)
        XCTAssertEqual(parsedTokens["rail:"], 0x131313)
        XCTAssertEqual(parsedTokens["listColumn:"], 0x111111)
        XCTAssertEqual(parsedTokens["cardSurface:"], 0x171717)
        XCTAssertEqual(parsedTokens["inputFill:"], 0x121212)
        XCTAssertEqual(parsedTokens["popoverSurface:"], 0x171717)

        // Wave 20 RSI #21 WCAG AA dark secondary/tertiary ink calibration (>= #828282, >= 4.5:1 on #0A0A0A..#161616)
        let tertiaryVal = try XCTUnwrap(parsedTokens["textTertiary:"])
        XCTAssertGreaterThanOrEqual(tertiaryVal, 0x828282, "Dark textTertiary must be >= #828282 for WCAG AA")
        let tertiaryRgba = FlxRGBA(hex: tertiaryVal)
        for surfaceKey in ["stage:", "rail:", "listColumn:", "cardSurface:"] {
            let bgRgba = FlxRGBA(hex: try XCTUnwrap(parsedTokens[surfaceKey]))
            let ratio = tertiaryRgba.wcagContrastRatio(against: bgRgba)
            XCTAssertGreaterThanOrEqual(ratio, 4.5, "Dark textTertiary vs \(surfaceKey) contrast \(ratio) < 4.5 WCAG AA")
        }
    }

    func testRsi20BoundedLzmaRejectsOversizedDecompressionBomb() throws {
        // Compress a 16 KiB repetitive buffer with native NSData(.lzma) and verify BoundedLzma
        // succeeds when cap >= 16 KiB and cleanly rejects (returns nil) when cap < 16 KiB.
        let payload = Data(repeating: 0x41, count: 16_384)
        let compressed = try (payload as NSData).compressed(using: .lzma) as Data
        XCTAssertEqual(BoundedLzma.decompress(compressed, maxOutputBytes: 16_384), payload)
        XCTAssertNil(BoundedLzma.decompress(compressed, maxOutputBytes: 4_096))
        XCTAssertNil(BoundedLzma.decompress(Data(), maxOutputBytes: 1_024))
    }

    @MainActor
    func testFirewallBlockedToOpenAutoClearedBannerAndDisconnectedDeviceRetained() async {
        let defaults = makeIsolatedDefaults()
        let transport = MockWave18FirewallTransport()
        let vm = AppViewModel(
            transport: transport,
            themeController: ThemeController(defaults: defaults),
            localeStore: GlobalLocaleStore(defaults: defaults, preferredLanguages: ["zh-Hans"]),
            toastAutoDismissSeconds: 0,
            nodeOverrideDefaults: defaults
        )

        await vm.diagnoseFirewall()
        XCTAssertEqual(vm.firewallDiagnosis?.status, .blocked)
        XCTAssertFalse(vm.showFirewallClearedBanner)

        transport.nextFirewallStatus = .open
        let rechecked = await vm.recheckFirewall()
        XCTAssertEqual(rechecked?.status, .open)
        XCTAssertTrue(vm.showFirewallClearedBanner)

        vm.trustedPeers = [
            TrustedPeerView(
                peerId: "peer-mac-1",
                pubkeyHex: "aaaa",
                pubkeyFingerprint: "fp:aaaa",
                deviceName: "Mac Studio",
                virtualIp: "100.64.18.10",
                lifecycleState: .disconnected
            )
        ]
        XCTAssertEqual(vm.unifiedMeshDevices.count, 1)
        XCTAssertFalse(vm.unifiedMeshDevices[0].isConnected)
        XCTAssertEqual(vm.unifiedMeshDevices[0].lifecycleState, .disconnected)
    }

    @MainActor
    func testLiveRustDaemonWave18ASovereignLifecycleE2E() async throws {
        let env = ProcessInfo.processInfo.environment
        guard let binPath = env["FLX_LIVE_DAEMON_BIN"] ?? env["FLX_DAEMON_BIN"],
              !binPath.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            throw XCTSkip("Set FLX_LIVE_DAEMON_BIN to run Wave 18A real Rust UDS E2E")
        }

        let runtimeDir = try EmbeddedDaemonManager.makeIsolatedTempDirectory(prefix: "flx-w18c")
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

        let defaults = makeIsolatedDefaults()
        let client = daemon.makeRpcClient(defaultLocale: "zh-Hans", timeoutSeconds: 8.0)
        let vm = AppViewModel(
            transport: client,
            themeController: ThemeController(defaults: defaults),
            localeStore: GlobalLocaleStore(defaults: defaults, preferredLanguages: ["zh-Hans"]),
            toastAutoDismissSeconds: 0,
            nodeOverrideDefaults: defaults
        )

        // 1. Permanent one-device-one-code pairing (no ttl_secs, never expires) + L-014 redaction
        await vm.createPairingCode()
        let perm = try XCTUnwrap(vm.activePairSession)
        XCTAssertEqual(perm.neverExpires, true)
        XCTAssertEqual(perm.expiresAt, 0)
        XCTAssertTrue(perm.shortCode?.hasPrefix("FLX-") == true)
        XCTAssertTrue(perm.effectivePairLink.hasPrefix("flx://pair?"))
        let lastEnv = try XCTUnwrap(vm.lastEnvelope)
        XCTAssertNil(lastEnv.facts["uri"])
        XCTAssertNil(lastEnv.facts["pair_link"])
        XCTAssertNil(lastEnv.facts["qr_payload"])
        XCTAssertNil(lastEnv.facts["short_code"])

        // 2. pair.inspect accepts both pair_link and short_code
        let inspectShort = await client.pairInspect(uri: try XCTUnwrap(perm.shortCode))
        XCTAssertTrue(inspectShort.ok)
        let shortDecoded = try XCTUnwrap(inspectShort.facts.decode(PairInspectResult.self))
        XCTAssertTrue(shortDecoded.valid)
        XCTAssertEqual(shortDecoded.neverExpires, true)

        // 3. First-time approval: pair.request -> pair.pending -> pair.approve
        let peerPub = String(repeating: "a", count: 64)
        let reqEnv = await client.pairRequest(
            code: try XCTUnwrap(perm.shortCode),
            peerPubkeyHex: peerPub,
            deviceName: "iPhone 16 Pro"
        )
        XCTAssertTrue(reqEnv.ok, "pair.request failed: \(reqEnv.diagnostic ?? reqEnv.message)")

        await vm.fetchPendingPairRequests()
        XCTAssertEqual(vm.pendingPairRequests.count, 1)
        let pendingReq = try XCTUnwrap(vm.pendingPairRequests.first)
        XCTAssertEqual(pendingReq.deviceName, "iPhone 16 Pro")

        let approved = await vm.approvePairRequest(pendingReq, isOwnDevice: false)
        let trustedPeer = try XCTUnwrap(approved)
        XCTAssertEqual(trustedPeer.lifecycleState, .connected)
        XCTAssertTrue(vm.pendingPairRequests.isEmpty)
        XCTAssertTrue(vm.trustedPeers.contains { $0.peerId == trustedPeer.peerId })

        // 4. pair.regenerate rotates epoch & preserves existing trusted peers
        let oldEpoch = perm.pairEpoch ?? 1
        await vm.regeneratePairingCredential()
        let regen = try XCTUnwrap(vm.activePairSession)
        XCTAssertGreaterThan(regen.pairEpoch ?? 0, oldEpoch)
        XCTAssertNil(vm.lastEnvelope?.facts["credential"])

        // 5. 3-state mesh lifecycle: disconnect (retained) -> reconnect (no rescan)
        let disc = await vm.disconnectTrustedPeer(peerId: trustedPeer.peerId)
        XCTAssertEqual(disc?.lifecycleState, .disconnected)
        XCTAssertTrue(vm.unifiedMeshDevices.contains { $0.id == trustedPeer.peerId && !$0.isConnected })

        let recon = await vm.reconnectTrustedPeer(peerId: trustedPeer.peerId)
        XCTAssertEqual(recon?.lifecycleState, .connected)
        XCTAssertTrue(vm.unifiedMeshDevices.contains { $0.id == trustedPeer.peerId && $0.isConnected })

        // 6. Sovereign subscription sharing: summaries (redacted) -> request -> nodes_only -> revoke
        let importEnv = await client.importNodes(
            payload: "vless://11111111-2222-3333-4444-555555555555@hk.flx.example:443#HK-Share-01"
        )
        XCTAssertTrue(importEnv.ok)

        let sumEnv = await client.meshSubSummaries(peerId: trustedPeer.peerId)
        XCTAssertTrue(sumEnv.ok)
        XCTAssertEqual(sumEnv.facts["redacted"]?.boolValue, true)

        let subReq = await vm.requestPeerSubscriptionSync(peerId: trustedPeer.peerId, group: "default")
        let reqObj = try XCTUnwrap(subReq)
        XCTAssertEqual(reqObj.state, .pending)

        let delivery = await vm.respondSubShareRequest(requestId: reqObj.requestId, mode: .nodesOnly)
        let del = try XCTUnwrap(delivery)
        XCTAssertTrue(del.urlStripped)
        XCTAssertFalse(del.subscriptionUrlIncluded)
        let grant = try XCTUnwrap(del.grant)
        XCTAssertTrue(vm.activeSubShareGrants.contains { $0.grantId == grant.grantId })

        let revokeOut = await vm.revokeSubShareGrant(grantId: grant.grantId)
        XCTAssertNotNil(revokeOut)
        XCTAssertTrue(vm.activeSubShareGrants.isEmpty)

        // 7. mesh.forget permanently removes peer
        let forgot = await vm.forgetTrustedPeer(peerId: trustedPeer.peerId)
        XCTAssertTrue(forgot)
        XCTAssertFalse(vm.trustedPeers.contains { $0.peerId == trustedPeer.peerId })

        // 8. Firewall read-only diagnosis & recheck loop + AI human-only rejection
        await vm.diagnoseFirewall()
        let fw1 = try XCTUnwrap(vm.firewallDiagnosis)
        XCTAssertEqual(fw1.os, "macos")
        XCTAssertTrue(fw1.readOnlyProbe)
        XCTAssertNotNil(fw1.settingsDeepLink)

        let fw2Raw = await vm.recheckFirewall()
        let fw2 = try XCTUnwrap(fw2Raw)
        XCTAssertEqual(fw2.recheckCount, fw1.recheckCount + 1)

        let aiRegenReject = await client.pairRegenerate(actorKind: "ai", actorId: "bot-1")
        XCTAssertFalse(aiRegenReject.ok)
        XCTAssertEqual(aiRegenReject.code, .unauthorized)
    }
}

private final class MockWave18FirewallTransport: FlxRpcTransport, @unchecked Sendable {
    var nextFirewallStatus: FirewallStatus = .blocked
    private var recheckCount: Int64 = 0

    func call(method: String, params: JSONValue, locale: String?) async -> ResponseEnvelope {
        if method == "firewall.recheck" { recheckCount += 1 }
        let fw: JSONValue = .object([
            "os": .string("macos"),
            "status": .string(nextFirewallStatus.rawValue),
            "supports_one_click_fix": .bool(false),
            "settings_deep_link": .string("x-apple.systempreferences:com.apple.Network-Settings.extension"),
            "read_only_probe": .bool(true),
            "recheck_count": .int(recheckCount),
            "probe_source": .string("macos_socketfilterfw_readonly"),
            "summary_key": .string("fw.status.\(nextFirewallStatus.rawValue)"),
            "summary": .string("Firewall check"),
            "guidance_steps": .array([
                .object(["step": .int(1), "message_key": .string("fw.step.open_settings"), "text": .string("Open Settings")])
            ])
        ])
        return ResponseEnvelope(
            ok: true, code: .ok, stepId: method, retryable: false,
            facts: .object(["state_version": .int(1), "firewall": fw]),
            activeLocale: locale ?? "zh-Hans", direction: .ltr,
            messageKey: "status.connected", params: [:], message: "OK",
            nextAction: nil, diagnostic: nil
        )
    }
}
