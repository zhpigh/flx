// SPDX-License-Identifier: Apache-2.0

import XCTest
@testable import FlxIosModels

final class FlxIosWave3031Tests: XCTestCase {
    func testMultiCircleHardIsolationAndSingleCircleAutoHide() {
        let store = FlxIosWave3031Store()
        XCTAssertEqual(store.circles.count, 1)
        XCTAssertFalse(store.shouldShowCircleSwitcher)
        XCTAssertEqual(store.selectedCircle.circleId, "personal")
        XCTAssertEqual(store.selectedCircle.isolationPolicy, "hard_isolated")
        XCTAssertEqual(store.selectedCircle.vpnShareMode, .disabled)
        XCTAssertFalse(store.selectedCircle.exposesSubscriptionSecrets)

        let family = store.createCircle(displayName: "Family Home")
        XCTAssertTrue(store.shouldShowCircleSwitcher)
        XCTAssertNotEqual(family.subnetCidr, store.circles[0].subnetCidr)
        XCTAssertTrue(family.dnsSuffix.hasSuffix(".flx"))

        store.setCircleVpnShare(circleId: family.circleId, mode: .exitOnly, targetGroupId: "ai-pool")
        XCTAssertTrue(store.selectedCircle.isVpnShareEnabled)
        XCTAssertFalse(store.selectedCircle.exposesSubscriptionSecrets)
        XCTAssertTrue(store.activeExitSummary.capsuleVisible)
        XCTAssertEqual(store.activeExitSummary.borrowedCircleCount, 1)
    }

    func testCustomOutboundGroupStrictHoldFailClosedAndFallback() {
        let vm = FlxIosViewModel()
        let grp = FlxOutboundGroup(
            groupId: "ai-pool",
            name: "AI Pool",
            enabled: true,
            nodeIds: ["JP-Tokyo-01", "SG-Marina-01"],
            strategy: .fastest,
            outagePolicy: .strictHold,
            bindings: ["openai.com"]
        )
        XCTAssertEqual(grp.resolveExit(nodes: vm.nodes, defaultOutbound: "US-West-01"), "SG-Marina-01")

        let offlineNodes = [
            FlxOutboundNode(name: "JP-Tokyo-01", server: "203.0.113.10", port: 443, proto: "VLESS", regionIso: "JP", lastRttMs: nil),
            FlxOutboundNode(name: "SG-Marina-01", server: "203.0.113.11", port: 443, proto: "Hysteria2", regionIso: "SG", lastRttMs: 0)
        ]
        XCTAssertEqual(
            grp.resolveExit(nodes: offlineNodes, defaultOutbound: "US-West-01"),
            FlxOutboundGroup.strictHoldRejectOutbound
        )

        var fallbackGrp = grp
        fallbackGrp.outagePolicy = .fallbackDefault
        XCTAssertEqual(fallbackGrp.resolveExit(nodes: offlineNodes, defaultOutbound: "US-West-01"), "US-West-01")
    }

    func testSovereignFeedbackSanitizationAndZeroSilentReportingGate() {
        let store = FlxIosWave3031Store()
        let sampleToken = "ghp_" + "1234567890abcdefghij"
        let samplePath = "/Users/" + "alice_dev/Documents/cfg"
        let samplePem = "-----BEGIN " + "PRIVATE KEY-----\nMIIEvAIBADAN\n-----END " + "PRIVATE KEY-----"
        store.feedbackKind = .bug
        store.feedbackSummary = "Failed https://sub.secret-airport.example/sub?t=abc "
            + "vless://550e8400-e29b-41d4-a716-446655440000@hk-edge.private.net:443 "
            + "Bearer eyJhbGciOiJIUzI1NiJ9.payload.sig_99 password=TopSecret42 \(sampleToken) "
            + "at 203.0.113.42 path \(samplePath) \(samplePem) 中文脱敏测试"

        let preview = store.generateFeedbackPreview(knownHosts: ["hk-edge.private.net"], locale: "zh-Hans", theme: "dark")
        XCTAssertNotNil(preview)
        guard let preview else { return }
        XCTAssertEqual(preview.schemaVersion, "sovereign.feedback.v1")
        XCTAssertTrue(preview.redaction.verified)
        XCTAssertGreaterThanOrEqual(preview.redaction.totalRedactions, 7)
        XCTAssertTrue(preview.relayWithinLimit)
        XCTAssertTrue(preview.sanitizedSummary.contains("中文脱敏测试"))

        for bad in ["secret-airport.example", "vless://", "550e8400", "sig_99", "TopSecret42", sampleToken, "203.0.113.42", "alice_dev", "hk-edge.private.net", "MIIEvAIBADAN"] {
            XCTAssertFalse(preview.jsonPlaintext.contains(bad), "Leaked \(bad)")
            XCTAssertFalse(preview.markdownBundle.contains(bad), "Leaked \(bad)")
        }
        XCTAssertTrue(preview.githubIssueUrl.hasPrefix("https://github.com/flx-network/flx/issues/new?"))
        XCTAssertLessThanOrEqual(preview.githubIssueUrl.count, FlxSovereignFeedbackSanitizer.maxGithubUrlLen)
        XCTAssertTrue(preview.mailtoUrl.hasPrefix("mailto:feedback@flx.network?"))
        XCTAssertLessThanOrEqual(preview.mailtoUrl.count, FlxSovereignFeedbackSanitizer.maxMailtoUrlLen)

        // Consent gate must fail closed when userConsented == false
        XCTAssertEqual(
            store.submitFeedback(channel: .anonymousRelay),
            .denied(code: "UNAUTHORIZED:ConsentRequired")
        )
        store.feedbackUserConsented = true
        XCTAssertEqual(
            store.submitFeedback(channel: .anonymousRelay),
            .allowed(channel: .anonymousRelay)
        )
    }

    func testWave3031IpcRpcContractPayloads() {
        let cList = FlxIosRpcBuilder.circleList()
        let cCreate = FlxIosRpcBuilder.circleCreate(circleId: "family", displayName: "Family")
        let cShare = FlxIosRpcBuilder.circleSetVpnShare(circleId: "family", mode: .exitOnly, targetGroupId: "ai-pool")
        let cBridge = FlxIosRpcBuilder.circleAddBridge(sourceCircleId: "personal", targetCircleId: "family", allowedPorts: [443])
        XCTAssertTrue(cList.contains("\"circle.list\""))
        XCTAssertTrue(cCreate.contains("\"circle.create\""))
        XCTAssertTrue(cShare.contains("\"circle.set_vpn_share\"") && cShare.contains("\"exit_only\""))
        XCTAssertTrue(cBridge.contains("\"circle.add_bridge\""))

        let gUp = FlxIosRpcBuilder.groupUpsert(
            FlxOutboundGroup(groupId: "ai-pool", name: "AI Pool", nodeIds: ["SG-Marina-01"], outagePolicy: .strictHold)
        )
        let gPool = FlxIosRpcBuilder.groupSelectPool(nodeIds: ["SG-Marina-01", "JP-Tokyo-01"])
        let activeExits = FlxIosRpcBuilder.routeActiveExits()
        XCTAssertTrue(gUp.contains("\"group.upsert\"") && gUp.contains("\"strict_hold\""))
        XCTAssertTrue(gPool.contains("\"group.select_pool\""))
        XCTAssertTrue(activeExits.contains("\"route.active_exits\""))

        let fbPrev = FlxIosRpcBuilder.feedbackPreview(kind: .bug, summary: "Wi-Fi roam timeout")
        let fbSub = FlxIosRpcBuilder.feedbackSubmit(channel: .anonymousRelay, userConsented: true, summary: "Wi-Fi roam timeout")
        let fbCrash = FlxIosRpcBuilder.feedbackCrashPending()
        let fbDismiss = FlxIosRpcBuilder.feedbackCrashDismiss()
        XCTAssertTrue(fbPrev.contains("\"feedback.preview\""))
        XCTAssertTrue(fbSub.contains("\"feedback.submit\"") && fbSub.contains("\"user_consented\":true"))
        XCTAssertTrue(fbCrash.contains("\"feedback.crash_pending\""))
        XCTAssertTrue(fbDismiss.contains("\"feedback.crash_dismiss\""))
    }
}
