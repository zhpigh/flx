// SPDX-License-Identifier: Apache-2.0

import XCTest
@testable import FlxTvModels

final class FlxTvWave18Tests: XCTestCase {
    func testTvPureTwoModeAndAutoSelectPlaceholderFilter() {
        XCTAssertEqual(FlxTvRoutingMode.uiModes, [.rule, .global])
        let vm = FlxTvViewModel()
        vm.switchMode(.direct)
        XCTAssertEqual(vm.mode, .rule)
        vm.switchMode(.global)
        XCTAssertEqual(vm.mode, .global)

        vm.nodes.insert(
            FlxTvNode(name: "Traffic Reset: 10 Days", server: "127.0.0.53", port: 443, proto: "VLESS", regionIso: "XX", lastRttMs: 2),
            at: 0
        )
        XCTAssertEqual(vm.fastestNode?.name, "SG-Marina-01")
    }

    func testTvPermanentPairingBorrowEgressAndThreeStateLifecycle() {
        let vm = FlxTvViewModel()
        XCTAssertTrue(vm.pairCode.permanent)
        XCTAssertEqual(vm.pairCode.ttlSecs, 0)
        XCTAssertFalse(vm.pairCode.showAdvancedRelay)
        XCTAssertEqual(vm.pairCode.shortCode, "TV84-K2M9")

        vm.regeneratePermanentPair(newTag: "TV11AA22")
        XCTAssertEqual(vm.pairCode.shortCode, "TV11-AA22")

        vm.borrowPeerEgress(peerId: "peer-mac")
        XCTAssertEqual(vm.selectedOutbound, "mesh:peer-mac")

        vm.disconnectPeerKeepRecord(peerId: "peer-mac")
        XCTAssertEqual(vm.peers.first?.state, .disconnected)
        vm.reconnectPeer(peerId: "peer-mac")
        XCTAssertEqual(vm.peers.first?.state, .connected)
        vm.forgetPeer(peerId: "peer-mac")
        XCTAssertTrue(vm.peers.isEmpty)
    }
}
