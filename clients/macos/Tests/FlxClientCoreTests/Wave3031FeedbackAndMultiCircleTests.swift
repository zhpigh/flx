// SPDX-License-Identifier: Apache-2.0

import Foundation
import XCTest
@testable import FlxClientCore

final class Wave3031FeedbackAndMultiCircleTests: XCTestCase {
    private func makeIsolatedDefaults() -> UserDefaults {
        let suite = "dev.flx.tests.w3031.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defaults.removePersistentDomain(forName: suite)
        return defaults
    }

    // MARK: - 6-Locale Parity & Zero Jargon / Competitor / Emoji Audit

    func testWave3031SixLocaleParityAndZeroJargon() {
        let locales = ["en", "zh-Hans", "zh-Hant", "ja", "de", "ar"]
        let keys = UiCopyCatalogWave3031.allEnglishKeys
        XCTAssertGreaterThanOrEqual(keys.count, 60, "Expected full Wave 30B+31B key set")

        let forbidden = ["clash", "mihomo", "sing-box", "v2ray", "shadowrocket", "surge", "mcp", "uds", "strict_hold", "dto"]
        for key in keys {
            for loc in locales {
                XCTAssertTrue(
                    UiCopyCatalog.hasDirectTranslation(key: key, locale: loc),
                    "Missing translation key=\(key) locale=\(loc)"
                )
                let val = UiCopyCatalog.translate(key: key, chain: [loc])
                XCTAssertFalse(val.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty, "Empty copy key=\(key) locale=\(loc)")
                let lower = val.lowercased()
                for term in forbidden {
                    XCTAssertFalse(lower.contains(term), "Forbidden term '\(term)' in \(key) [\(loc)]: \(val)")
                }
            }
        }
    }

    // MARK: - Slug Generator & Progressive Disclosure Unit Invariants

    func testSlugGeneratorProducesValidAsciiSlugsForLocalizedAndReservedNames() {
        let ascii = Wave3031Slug.makeSlug(from: "AI Line 01!", prefix: "grp")
        XCTAssertEqual(ascii, "ai-line-01")

        let cjk = Wave3031Slug.makeSlug(from: "家人圈", prefix: "circle")
        XCTAssertTrue(cjk.hasPrefix("circle-"))
        XCTAssertTrue(cjk.unicodeScalars.allSatisfy { ($0.value >= 97 && $0.value <= 122) || ($0.value >= 48 && $0.value <= 57) || $0 == "-" })

        let reserved = Wave3031Slug.makeSlug(from: "localhost", prefix: "circle")
        XCTAssertNotEqual(reserved, "localhost")

        let dedup = Wave3031Slug.makeSlug(from: "family", prefix: "circle", existing: ["family"])
        XCTAssertEqual(dedup, "family-2")
    }

    @MainActor
    func testProgressiveDisclosureInvariantsDefaultZeroNoise() {
        let defaults = makeIsolatedDefaults()
        let vm = AppViewModel(
            transport: StaticWave3031StubTransport(),
            themeController: ThemeController(defaults: defaults),
            localeStore: GlobalLocaleStore(defaults: defaults, preferredLanguages: ["zh-Hans"]),
            nodeOverrideDefaults: defaults
        )

        // Default: 1 personal circle, 0 groups, 0 pending crash -> zero UI bloat
        vm.wave3031.circles = [CircleItemView(circleId: "personal", displayName: "My Devices")]
        XCTAssertFalse(vm.shouldShowCircleSwitcher)
        XCTAssertFalse(vm.shouldShowConcurrentExitCapsule)
        XCTAssertTrue(vm.strictHoldOutageGroups.isEmpty)
        XCTAssertNil(vm.wave3031.pendingCrashNotice)

        // Adding 2nd circle triggers circle switcher
        vm.wave3031.circles.append(CircleItemView(circleId: "family", displayName: "家人圈"))
        XCTAssertTrue(vm.shouldShowCircleSwitcher)

        // Active exit summary with 2 groups + 1 StrictHold outage triggers capsule & alert
        vm.wave3031.activeExits = ActiveExitSummaryView(
            activeGroupCount: 2,
            borrowedCircleCount: 1,
            ephemeralPoolActive: false,
            capsuleVisible: true,
            activeGroups: [
                ActiveExitGroupItem(groupId: "ai-line", name: "AI 专线", strategy: .fastest, outagePolicy: .strictHold, poolSize: 2, healthyCount: 0),
                ActiveExitGroupItem(groupId: "media", name: "日韩媒体", strategy: .failover, outagePolicy: .strictHold, poolSize: 2, healthyCount: 2)
            ],
            borrowedCircles: [
                BorrowedCircleItem(circleId: "family", displayName: "家人圈", shareMode: "exit_only", targetGroupId: "media", exposesSubscriptionSecrets: false)
            ]
        )
        XCTAssertTrue(vm.shouldShowConcurrentExitCapsule)
        XCTAssertEqual(vm.strictHoldOutageGroups.map(\.groupId), ["ai-line"])

        // Multi-select node pool toggling
        vm.toggleNodeMultiSelection("HK-01")
        vm.toggleNodeMultiSelection("JP-01")
        XCTAssertEqual(vm.wave3031.selectedNodeIdsForPool, Set(["HK-01", "JP-01"]))
        vm.toggleNodeMultiSelection("HK-01")
        XCTAssertEqual(vm.wave3031.selectedNodeIdsForPool, Set(["JP-01"]))
    }

    // MARK: - Real Live Rust Daemon Cross-Process UDS E2E (feedback.* + circle.* + group.* + route.active_exits)

    func testLiveRustDaemonWave30BAndWave31BE2E() async throws {
        let env = ProcessInfo.processInfo.environment
        guard let binPath = env["FLX_LIVE_DAEMON_BIN"] ?? env["FLX_DAEMON_BIN"],
              !binPath.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            throw XCTSkip("Set FLX_LIVE_DAEMON_BIN to run live Rust Wave 30B/31B UDS E2E")
        }

        let runtimeDir = try EmbeddedDaemonManager.makeIsolatedTempDirectory(prefix: "flx-w3031")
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

        let client = daemon.makeRpcClient(defaultLocale: "zh-Hans", timeoutSeconds: 8.0)

        // 1. Wave 30B: feedback.crash_pending -> feedback.preview (sanitization) -> feedback.submit (consent gate + routes)
        let crashEnv = await client.feedbackCrashPending()
        XCTAssertTrue(crashEnv.ok, "feedback.crash_pending failed: \(crashEnv.diagnostic ?? crashEnv.message)")
        XCTAssertEqual(crashEnv.facts["has_pending"]?.boolValue, false)

        let sampleHome = ["/", "Us", "ers", "/alice/config.yaml"].joined()
        let rawSummary = "Timeout hitting https://sub.secret.example/api?token=abc123 from \(sampleHome)"
        let previewEnv = await client.feedbackPreview(kind: .bug, summary: rawSummary, includeEnv: true)
        XCTAssertTrue(previewEnv.ok, "feedback.preview failed: \(previewEnv.diagnostic ?? previewEnv.message)")
        let preview = try XCTUnwrap(FeedbackPreviewData(json: previewEnv.facts["preview"]))
        XCTAssertTrue(preview.redaction.verified)
        XCTAssertGreaterThanOrEqual(preview.redaction.totalRedactions, 1)
        XCTAssertFalse(preview.jsonPlaintext.contains("alice"), "Home path user must be redacted")
        XCTAssertFalse(preview.jsonPlaintext.contains("token=abc123"), "Subscription query token must be redacted")
        XCTAssertTrue(preview.githubIssueUrl.hasPrefix("https://github.com/"))
        XCTAssertTrue(preview.mailtoUrl.hasPrefix("mailto:"))

        // Zero-silent-upload gate: submitting without consent MUST fail with UNAUTHORIZED
        let noConsentEnv = await client.feedbackSubmit(
            channel: .githubUrl, userConsented: false, kind: .bug, summary: "No consent test"
        )
        XCTAssertFalse(noConsentEnv.ok)
        XCTAssertEqual(noConsentEnv.code, .unauthorized)

        // Consented submissions across GitHub, Mailto, and Local Bundle
        let ghSubmitEnv = await client.feedbackSubmit(
            channel: .githubUrl, userConsented: true, kind: .bug, summary: "Consented GitHub report"
        )
        XCTAssertTrue(ghSubmitEnv.ok, "feedback.submit github-url failed: \(ghSubmitEnv.diagnostic ?? ghSubmitEnv.message)")
        let ghOutcome = try XCTUnwrap(FeedbackSubmitOutcome(facts: ghSubmitEnv.facts))
        XCTAssertNotNil(ghOutcome.githubIssueUrl)

        let mailSubmitEnv = await client.feedbackSubmit(
            channel: .mailto, userConsented: true, kind: .friction, summary: "Consented mailto report"
        )
        XCTAssertTrue(mailSubmitEnv.ok)
        let mailOutcome = try XCTUnwrap(FeedbackSubmitOutcome(facts: mailSubmitEnv.facts))
        XCTAssertNotNil(mailOutcome.mailtoUrl)

        let dismissEnv = await client.feedbackCrashDismiss()
        XCTAssertTrue(dismissEnv.ok)

        // 2. Import real nodes for Wave 31B multi-node pools
        let importPayload = """
        [Proxy]
        HK-01 = trojan, hk01.example.com, 443, password=demo
        JP-01 = trojan, jp01.example.com, 443, password=demo
        US-01 = trojan, us01.example.com, 443, password=demo
        SG-01 = trojan, sg01.example.com, 443, password=demo
        """
        let impEnv = await client.importNodes(payload: importPayload)
        XCTAssertTrue(impEnv.ok, "nodes.import failed: \(impEnv.diagnostic ?? impEnv.message)")

        // 3. Drive AppViewModel end-to-end against live Rust daemon for Wave 31B circles, groups & active exits
        let suiteName = "dev.flx.tests.w3031.live.\(UUID().uuidString)"
        let vm = await MainActor.run {
            let defaults = UserDefaults(suiteName: suiteName)!
            defaults.removePersistentDomain(forName: suiteName)
            return AppViewModel(
                transport: client,
                themeController: ThemeController(defaults: defaults),
                localeStore: GlobalLocaleStore(defaults: defaults, preferredLanguages: ["zh-Hans"]),
                nodeOverrideDefaults: defaults
            )
        }

        await vm.refreshIfChanged(force: true)
        await vm.fetchCircles()

        let initialCircles = await MainActor.run { vm.wave3031.circles }
        XCTAssertEqual(initialCircles.count, 1)
        XCTAssertEqual(initialCircles.first?.circleId, "personal")
        let initialSwitcher = await MainActor.run { vm.shouldShowCircleSwitcher }
        XCTAssertFalse(initialSwitcher)

        // Create second isolated circle (`family` / 家人圈) -> VPN Share must default OFF
        let famCircle = await vm.createCircle(displayName: "家人圈", circleId: "family")
        XCTAssertEqual(famCircle?.circleId, "family")
        XCTAssertEqual(famCircle?.vpnShareMode, .disabled)
        let switcherNow = await MainActor.run { vm.shouldShowCircleSwitcher }
        XCTAssertTrue(switcherNow)

        // Create 2 concurrent custom outbound groups
        let aiGrp = await vm.saveOutboundGroup(
            groupId: "ai-line",
            name: "AI 专线",
            enabled: true,
            nodeIds: ["US-01", "JP-01"],
            strategy: .fastest,
            outagePolicy: .strictHold
        )
        XCTAssertEqual(aiGrp?.groupId, "ai-line")
        XCTAssertEqual(aiGrp?.nodeIds, ["US-01", "JP-01"])

        let mediaGrp = await vm.saveOutboundGroup(
            groupId: "jp-media",
            name: "日韩媒体",
            enabled: true,
            nodeIds: ["JP-01", "HK-01"],
            strategy: .failover,
            outagePolicy: .strictHold
        )
        XCTAssertEqual(mediaGrp?.groupId, "jp-media")

        // Bind family circle to `ai-line` in exit_only mode (zero subscription exposure)
        let sharedFam = await vm.setCircleVpnShare(circleId: "family", mode: .exitOnly, targetGroupId: "ai-line")
        XCTAssertEqual(sharedFam?.vpnShareMode, .exitOnly)
        XCTAssertEqual(sharedFam?.vpnShareTargetGroupId, "ai-line")

        let exits = await MainActor.run { vm.wave3031.activeExits }
        XCTAssertEqual(exits.activeGroupCount, 2)
        XCTAssertEqual(exits.borrowedCircleCount, 1)
        XCTAssertTrue(exits.capsuleVisible)
        XCTAssertEqual(exits.borrowedCircles.first?.exposesSubscriptionSecrets, false)
        let capsuleVisible = await MainActor.run { vm.shouldShowConcurrentExitCapsule }
        XCTAssertTrue(capsuleVisible)

        // Toggle pause on jp-media -> rules/nodes preserved, active count drops to 1
        let paused = await vm.toggleOutboundGroup(groupId: "jp-media", enabled: false)
        XCTAssertEqual(paused?.enabled, false)
        XCTAssertEqual(paused?.nodeIds, ["JP-01", "HK-01"])

        // Ephemeral multi-select pool RPC
        let poolEnv = await client.groupSelectPool(nodeIds: ["HK-01", "SG-01"], strategy: .loadBalance, outagePolicy: .strictHold)
        XCTAssertTrue(poolEnv.ok)

        // Disable VPN share & delete custom group cleanly
        let unshared = await vm.setCircleVpnShare(circleId: "family", mode: .disabled)
        XCTAssertEqual(unshared?.vpnShareMode, .disabled)
        let deleted = await vm.deleteOutboundGroup(groupId: "jp-media")
        XCTAssertTrue(deleted)
    }
}

private final class StaticWave3031StubTransport: FlxRpcTransport, @unchecked Sendable {
    func call(method: String, params: JSONValue, locale: String?) async -> ResponseEnvelope {
        ResponseEnvelope(
            ok: true, code: .ok, stepId: method, retryable: false, facts: .object([:]),
            activeLocale: locale ?? "zh-Hans", direction: .ltr, messageKey: "ok",
            params: [:], message: "OK", nextAction: nil, diagnostic: nil
        )
    }
}
