// SPDX-License-Identifier: Apache-2.0

import Foundation
import XCTest
@testable import FlxIosModels

final class FlxIosWave3031Tests: XCTestCase {
    func testMultiCircleHardIsolationVpnShareIntegrityAndReservedSlugs() {
        let store = FlxIosWave3031Store()
        XCTAssertEqual(store.circles.count, 1)
        XCTAssertFalse(store.shouldShowCircleSwitcher)
        XCTAssertEqual(store.selectedCircle.circleId, "personal")
        XCTAssertEqual(store.selectedCircle.isolationPolicy, "hard_isolated")
        XCTAssertEqual(store.selectedCircle.vpnShareMode, .disabled)
        XCTAssertFalse(store.selectedCircle.exposesSubscriptionSecrets)

        // P2-2: reserved slugs must never be allocated
        let reserved = store.createCircle(displayName: "localhost")
        XCTAssertNotEqual(reserved.circleId, "localhost")
        let family = store.createCircle(displayName: "Family Home")
        XCTAssertTrue(store.shouldShowCircleSwitcher)
        XCTAssertNotEqual(family.subnetCidr, store.circles[0].subnetCidr)
        XCTAssertTrue(family.dnsSuffix.hasSuffix(".flx"))

        // P2-1: enabling VPN share without an existing target_group_id must fail closed
        XCTAssertFalse(store.setCircleVpnShare(circleId: family.circleId, mode: .exitOnly, targetGroupId: "missing-grp"))
        XCTAssertEqual(store.selectedCircle.vpnShareMode, .disabled)

        let grp = store.upsertGroup(name: "AI Pool", nodeIds: ["JP-Tokyo-01", "SG-Marina-01"])
        XCTAssertTrue(store.setCircleVpnShare(circleId: family.circleId, mode: .exitOnly, targetGroupId: grp.groupId))
        XCTAssertTrue(store.selectedCircle.isVpnShareEnabled)
        XCTAssertFalse(store.selectedCircle.exposesSubscriptionSecrets)
        XCTAssertTrue(store.activeExitSummary.capsuleVisible)
        XCTAssertEqual(store.activeExitSummary.borrowedCircleCount, 1)

        // P2-1: deleting a group must clear circles bound to it
        store.deleteGroup(groupId: grp.groupId)
        XCTAssertEqual(store.selectedCircle.vpnShareMode, .disabled)
        XCTAssertNil(store.selectedCircle.vpnShareTargetGroupId)

        // P1-4: circle peer isolation
        let vm = FlxIosViewModel()
        let personalPeers = vm.peers.filter { $0.circleId == "personal" }
        let isolatedPeers = vm.peers.filter { $0.circleId == family.circleId }
        XCTAssertFalse(personalPeers.isEmpty)
        XCTAssertTrue(isolatedPeers.isEmpty)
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

    func testAuthoritativeFeedbackContractVectorsAndFailClosedVerifyClean() throws {
        let vecUrl = locateContractVectorsUrl()
        let data = try Data(contentsOf: vecUrl)
        let root = try XCTUnwrap(JSONSerialization.jsonObject(with: data) as? [String: Any])

        let redVectors = try XCTUnwrap(root["redaction_vectors"] as? [[String: Any]])
        XCTAssertGreaterThanOrEqual(redVectors.count, 4)
        for v in redVectors {
            let name = try XCTUnwrap(v["name"] as? String)
            let raw = try XCTUnwrap(v["raw_input"] as? String)
            let expected = try XCTUnwrap(v["expected_sanitized"] as? String)
            let maxChars = try XCTUnwrap(v["max_chars"] as? Int)
            let minRed = try XCTUnwrap(v["expected_min_redactions"] as? Int)
            let known = (v["known_terms"] as? [String]) ?? []
            let forbidden = (v["forbidden_substrings"] as? [String]) ?? []

            let (clean, report) = FlxSovereignFeedbackSanitizer.sanitizeText(raw, knownHosts: known, maxChars: maxChars)
            XCTAssertEqual(clean, expected, "Vector \(name) mismatch")
            XCTAssertTrue(report.verified, "Vector \(name) must verify clean")
            XCTAssertGreaterThanOrEqual(report.totalRedactions, minRed, "Vector \(name) redaction count")

            let pv = try XCTUnwrap(FlxSovereignFeedbackSanitizer.buildPreview(
                kind: .bug, rawSummary: raw, locale: "zh-Hans", theme: "dark", knownHosts: known
            ))
            XCTAssertTrue(pv.redaction.verified, "Preview for \(name) must verify clean")
            for bad in forbidden {
                XCTAssertFalse(pv.jsonPlaintext.contains(bad), "Vector \(name) leaked \(bad)")
                XCTAssertFalse(pv.markdownBundle.contains(bad), "Vector \(name) leaked \(bad)")
            }
        }

        let cjkVectors = try XCTUnwrap(root["utf8_cjk_vectors"] as? [[String: Any]])
        for v in cjkVectors {
            let name = try XCTUnwrap(v["name"] as? String)
            let known = (v["known_terms"] as? [String]) ?? []
            if let summary = v["summary"] as? String {
                let pv = try XCTUnwrap(FlxSovereignFeedbackSanitizer.buildPreview(
                    kind: .bug, rawSummary: summary, locale: "zh-Hans", theme: "dark", knownHosts: known
                ))
                XCTAssertTrue(pv.redaction.verified)
                for req in (v["expected_contains"] as? [String]) ?? [] {
                    XCTAssertTrue(pv.sanitizedSummary.contains(req), "\(name) missing \(req)")
                }
                for bad in (v["forbidden_substrings"] as? [String]) ?? [] {
                    XCTAssertFalse(pv.jsonPlaintext.contains(bad), "\(name) leaked \(bad)")
                }
            } else if let phrase = v["repeat_phrase"] as? String, let count = v["repeat_count"] as? Int {
                let full = String(repeating: phrase, count: count)
                let pv = try XCTUnwrap(FlxSovereignFeedbackSanitizer.buildPreview(
                    kind: .bug, rawSummary: full, locale: "zh-Hans", theme: "dark", knownHosts: known
                ))
                XCTAssertTrue(pv.redaction.verified)
                XCTAssertLessThanOrEqual(pv.sanitizedSummary.count, (v["expected_max_summary_chars"] as? Int) ?? 500)
                XCTAssertLessThanOrEqual(pv.githubIssueUrl.count, (v["expected_github_url_max_len"] as? Int) ?? 2000)
                XCTAssertLessThanOrEqual(pv.mailtoUrl.count, (v["expected_mailto_url_max_len"] as? Int) ?? 1800)
                XCTAssertFalse(pv.githubIssueUrl.hasSuffix("%"))
                XCTAssertFalse(pv.mailtoUrl.hasSuffix("%"))
            }
        }

        // Wave 35 extended secrets & fail-closed verifyClean negative controls
        let extra = "wireguard://k@1.2.3.4:51820 https%3A%2F%2Fsub.evil.example%2Fsub%3Ftoken%3Ds9 "
            + "AKIAIOSFODNN7EXAMPLE xoxb-1234567890-abcdef github_pat_1234567890abcdef "
            + "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiJ1c2VyIn0.sig_secret_99 Basic dXNlcjpwYXNz "
            + "+AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA= AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA "
            + "2001:db8::42 /users/MixedUser/cfg -----begin rsa key-----\nUNCLOSED"
        let pv = try XCTUnwrap(FlxSovereignFeedbackSanitizer.buildPreview(kind: .bug, rawSummary: extra))
        XCTAssertTrue(pv.redaction.verified)
        for bad in ["wireguard://", "sub.evil.example", "AKIAIOSFODNN7EXAMPLE", "xoxb-1234567890",
                    "github_pat_1234567890", "sig_secret_99", "dXNlcjpwYXNz",
                    "+AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=", "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
                    "2001:db8::42", "MixedUser", "UNCLOSED"] {
            XCTAssertFalse(pv.jsonPlaintext.contains(bad), "Leaked \(bad)")
        }

        for unclean in [
            "{\"summary\":\"https://evil.example/x\"}",
            "{\"summary\":\"https%3A%2F%2Fevil.example%2Fx\"}",
            "{\"summary\":\"-----BEGIN " + "OPENSSH PRIVATE KEY-----\"}",
            "{\"summary\":\"password=secret123\"}",
            "{\"summary\":\"203.0.113.9\"}",
            "{\"summary\":\"+AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=\"}",
            "{\"summary\":\"AKIAIOSFODNN7EXAMPLE\"}"
        ] {
            XCTAssertNotNil(FlxSovereignFeedbackSanitizer.verifyClean(unclean), "verifyClean failed open on \(unclean)")
        }
    }

    func testFeedbackEditResetsPreviewAndConsentGate() {
        let store = FlxIosWave3031Store()
        store.feedbackSummary = "Roam timeout on cellular"
        let prev = store.generateFeedbackPreview()
        XCTAssertNotNil(prev)
        XCTAssertEqual(store.submitFeedback(channel: .anonymousRelay), .denied(code: "UNAUTHORIZED:ConsentRequired"))
        store.feedbackUserConsented = true
        XCTAssertEqual(store.submitFeedback(channel: .anonymousRelay), .allowed(channel: .anonymousRelay))

        // P1-2: Editing summary must clear preview & reset userConsented to false
        store.feedbackSummary = "Modified summary after consent"
        XCTAssertNil(store.feedbackPreview)
        XCTAssertFalse(store.feedbackUserConsented)
        XCTAssertEqual(store.submitFeedback(channel: .anonymousRelay), .denied(code: "UNAUTHORIZED:ConsentRequired"))
    }

    func testWave3031IpcRpcContractPayloads() {
        let cList = FlxIosRpcBuilder.circleList()
        let cCreate = FlxIosRpcBuilder.circleCreate(circleId: "family", displayName: "Family")
        let cShare = FlxIosRpcBuilder.circleSetVpnShare(circleId: "family", mode: .exitOnly, targetGroupId: "ai-pool")
        // P0-2: circle.add_bridge exact daemon AddBridgeDto keys
        let cBridge = FlxIosRpcBuilder.circleAddBridge(
            srcCircle: "personal", srcPeer: "mac-01", dstCircle: "family", dstPeer: "nas-01", dstPort: 443
        )
        XCTAssertTrue(cList.contains("\"circle.list\""))
        XCTAssertTrue(cCreate.contains("\"circle.create\""))
        XCTAssertTrue(cShare.contains("\"circle.set_vpn_share\"") && cShare.contains("\"exit_only\""))
        XCTAssertTrue(cBridge.contains("\"circle.add_bridge\""))
        XCTAssertTrue(cBridge.contains("\"src_circle\":\"personal\""))
        XCTAssertTrue(cBridge.contains("\"src_peer\":\"mac-01\""))
        XCTAssertTrue(cBridge.contains("\"dst_circle\":\"family\""))
        XCTAssertTrue(cBridge.contains("\"dst_peer\":\"nas-01\""))
        XCTAssertTrue(cBridge.contains("\"dst_port\":443"))
        XCTAssertFalse(cBridge.contains("source_circle_id"))
        XCTAssertFalse(cBridge.contains("target_circle_id"))
        XCTAssertFalse(cBridge.contains("allowed_ports"))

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

    private func locateContractVectorsUrl() -> URL {
        let testFile = URL(fileURLWithPath: #filePath)
        let repoRoot = testFile
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
        return repoRoot.appendingPathComponent("contracts/feedback-contract-vectors.json")
    }
}
