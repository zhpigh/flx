// SPDX-License-Identifier: Apache-2.0

import XCTest
@testable import FlxIosModels

final class FlxIosWave18Tests: XCTestCase {
    func testThreeModeForegroundSwitch() {
        XCTAssertEqual(FlxRoutingMode.uiModes, [.rule, .global, .direct])
        XCTAssertEqual(FlxRoutingMode.normalizeForeground("direct"), .direct)
        XCTAssertEqual(FlxRoutingMode.normalizeForeground("global"), .global)

        let vm = FlxIosViewModel()
        vm.switchMode(.direct)
        XCTAssertEqual(vm.mode, .direct)
        vm.switchMode(.global)
        XCTAssertEqual(vm.mode, .global)
        vm.switchMode(.rule)
        XCTAssertEqual(vm.mode, .rule)
    }

    func testAutoSelectSkipsPlaceholderAndRuleOnlyNodes() {
        let nodes = [
            FlxOutboundNode(name: "Traffic Reset: 29 Days Left", server: "127.0.0.53", port: 443, proto: "VLESS", regionIso: "XX", lastRttMs: 3),
            FlxOutboundNode(name: "26.59 GB | 200 GB", server: "198.18.0.8", port: 443, proto: "VLESS", regionIso: "XX", lastRttMs: 5),
            FlxOutboundNode(name: "剩余流量 120 GB", server: "203.0.113.99", port: 443, proto: "VLESS", regionIso: "XX", lastRttMs: 4),
            FlxOutboundNode(name: "US-RuleOnly", server: "203.0.113.10", port: 443, proto: "VLESS", regionIso: "US", lastRttMs: 10),
            FlxOutboundNode(name: "SG-Fast", server: "203.0.113.11", port: 443, proto: "Hysteria2", regionIso: "SG", lastRttMs: 24),
            FlxOutboundNode(name: "JP-Tokyo", server: "203.0.113.12", port: 443, proto: "VLESS", regionIso: "JP", lastRttMs: 45)
        ]
        let policies: [String: FlxNodePolicy] = [
            "US-RuleOnly": FlxNodePolicy(nodeName: "US-RuleOnly", modeOverride: .ruleOnly)
        ]
        let fastest = FlxNodePipeline.resolveAutoFastest(nodes: nodes, policies: policies)
        XCTAssertEqual(fastest?.name, "SG-Fast")

        let sorted = FlxNodePipeline.filterAndSort(nodes: nodes, filterScope: .reachable, sortMode: .latencyAsc)
        XCTAssertEqual(sorted.map(\.name), ["US-RuleOnly", "SG-Fast", "JP-Tokyo"])
    }

    func testFourLayerRulesAndPerNodePolicyAttribution() {
        let vm = FlxIosViewModel()
        XCTAssertEqual(vm.evaluateRuleLocally(target: "127.0.0.1").matchedLayer, .antiSelfLockout)
        XCTAssertEqual(vm.evaluateRuleLocally(target: "https://gemini.google.com/app").matchedLayer, .userRule)

        vm.selectedOutbound = "JP-Tokyo-01"
        vm.nodePolicies["JP-Tokyo-01"] = FlxNodePolicy(
            nodeName: "JP-Tokyo-01",
            modeOverride: .followGlobal,
            allowOnly: [FlxRuleCondition(type: .apiEndpoint, value: "api.example.com", host: "api.example.com", port: 443, pathPrefix: "/v1")],
            directBypass: [FlxRuleCondition(type: .domainSuffix, value: "direct.example.org")]
        )
        let bypassRes = vm.evaluateRuleLocally(target: "https://direct.example.org/status")
        XCTAssertEqual(bypassRes.matchedLayer, .nodePolicy)
        XCTAssertEqual(bypassRes.resolvedOutbound, "direct")

        let allowRes = vm.evaluateRuleLocally(target: "https://api.example.com/v1")
        XCTAssertEqual(allowRes.matchedLayer, .nodePolicy)
        XCTAssertEqual(allowRes.resolvedOutbound, "JP-Tokyo-01")
    }

    func testPermanentPairingThreeStateLifecycleAndSubscriptionSovereignty() {
        let vm = FlxIosViewModel()
        XCTAssertTrue(vm.pairSession.permanent)
        XCTAssertEqual(vm.pairSession.ttlSecs, 0)
        XCTAssertFalse(vm.pairSession.showAdvancedRelay)
        XCTAssertEqual(vm.pairSession.shortCode, "A4F9-C2E1")

        vm.regeneratePermanentPairCode(newTag: "DEAD1234")
        XCTAssertEqual(vm.pairSession.shortCode, "DEAD-1234")

        vm.disconnectPeerKeepingRecord(peerId: "peer-macbook")
        XCTAssertEqual(vm.peers.first?.lifecycleState, .disconnected)
        vm.reconnectPeer(peerId: "peer-macbook")
        XCTAssertEqual(vm.peers.first?.lifecycleState, .connected)
        vm.forgetPeer(peerId: "peer-macbook")
        XCTAssertTrue(vm.peers.isEmpty)

        vm.pendingShareRequests = [
            FlxSubShareRequest(id: "req-1", peerId: "peer-friend", peerDisplayName: "Friend Phone", group: "Primary", ownership: .other)
        ]
        let rpc = vm.resolveShareRequest(requestId: "req-1", decision: .nodesOnly)
        XCTAssertTrue(rpc.contains("\"nodes_only\""))
        XCTAssertTrue(rpc.contains("\"sub.share.decide\""))
        XCTAssertTrue(vm.pendingShareRequests.isEmpty)
        XCTAssertTrue(vm.subscriptionSummaries.allSatisfy(\.urlHidden))
    }

    func testRpcPayloadsAlignWithContractVectors() {
        let setPolicyJson = FlxIosRpcBuilder.setNodePolicy(
            FlxNodePolicy(
                nodeName: "JP-Tokyo-01",
                modeOverride: .followGlobal,
                allowOnly: [FlxRuleCondition(type: .apiEndpoint, value: "api.example.com", host: "api.example.com", port: 443, pathPrefix: "/v1")],
                directBypass: [FlxRuleCondition(type: .domainSuffix, value: "direct.example.org")]
            )
        )
        XCTAssertTrue(setPolicyJson.contains("\"rules.set\""))
        XCTAssertTrue(setPolicyJson.contains("\"set_node_policy\""))
        XCTAssertTrue(setPolicyJson.contains("\"api_endpoint\""))
        XCTAssertTrue(setPolicyJson.contains("\"direct_bypass\""))

        let testJson = FlxIosRpcBuilder.testRule(target: "https://gemini.google.com/app", app: "Safari")
        XCTAssertTrue(testJson.contains("\"rules.test\""))

        let regenJson = FlxIosRpcBuilder.regeneratePair()
        XCTAssertTrue(regenJson.contains("\"pair.regenerate\""))
    }
}
