// SPDX-License-Identifier: Apache-2.0

import XCTest
@testable import FlxWatchCore

final class FlxWatchWave18Tests: XCTestCase {
    func testWatchTwoModeSwitchAndAutoSelectExit() {
        XCTAssertEqual(FlxWatchRoutingMode.uiModes, [.rule, .global])
        XCTAssertEqual(FlxWatchRoutingMode.normalizeForeground("direct"), .rule)
        XCTAssertEqual(FlxWatchRoutingMode.normalizeForeground("global"), .global)

        let vm = FlxWatchViewModel()
        XCTAssertEqual(vm.selectedOutbound, FlxWatchCompanionRpc.autoFastestOutbound)
        vm.switchMode(.global)
        XCTAssertEqual(vm.mode, .global)
        XCTAssertTrue(vm.lastRpcDispatched.contains("\"mode.set\""))
        XCTAssertTrue(vm.lastRpcDispatched.contains("\"global\""))

        vm.selectExit("JP-Tokyo-01")
        XCTAssertEqual(vm.dialSnapshot.exitIso, "JP")
        vm.toggleTunnel()
        XCTAssertFalse(vm.connected)
        XCTAssertNil(vm.dialSnapshot.rttMs)
    }

    func testWristFirstTimePairApprovalAndSubscriptionShareDecision() {
        let vm = FlxWatchViewModel()
        vm.pendingPairApproval = FlxWatchPairApprovalRequest(
            id: "req-pair-1",
            peerId: "peer-ipad",
            peerDisplayName: "iPad Pro",
            shortCode: "A4F9-C2E1",
            pubkeyFingerprint: "sha256:9c21",
            requestedAtUnix: 1_797_312_000
        )
        XCTAssertEqual(vm.dialSnapshot.pendingApprovals, 1)

        vm.respondToPairApproval(approve: true)
        XCTAssertNil(vm.pendingPairApproval)
        XCTAssertEqual(vm.lastPeerState, .connected)
        XCTAssertTrue(vm.lastRpcDispatched.contains("\"pair.approve\""))
        XCTAssertTrue(vm.lastRpcDispatched.contains("\"approve\":true"))

        vm.pendingSharePrompt = FlxWatchSubSharePrompt(
            id: "sub-req-1",
            peerDisplayName: "Guest Phone",
            group: "Primary",
            nodeCount: 12
        )
        vm.respondToSubShare(decision: .nodesOnly)
        XCTAssertNil(vm.pendingSharePrompt)
        XCTAssertTrue(vm.lastRpcDispatched.contains("\"sub.share.decide\""))
        XCTAssertTrue(vm.lastRpcDispatched.contains("\"nodes_only\""))
    }
}
