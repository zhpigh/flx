// SPDX-License-Identifier: Apache-2.0

import Foundation
import XCTest
@testable import FlxIosModels

final class FlxIosWave2CTests: XCTestCase {
    func testThreeModesAndThreeStrategiesAndFourMobileTabs() {
        XCTAssertEqual(FlxRoutingMode.uiModes, [.rule, .global, .direct])
        XCTAssertEqual(FlxNodeStrategy.allCases, [.fastest, .failover, .random])
        XCTAssertEqual(FlxV1NavItem.mobileTabs, [.home, .proxy, .mesh, .settings])

        let vm = FlxIosViewModel()
        let v1 = FlxIosV1Store()
        vm.switchMode(.direct)
        v1.nodeStrategy = .random
        let cells = v1.buildHomeSummaryCells(viewModel: vm) { zh, _ in zh }
        XCTAssertEqual(cells[0].line2Value, "直连")
        XCTAssertEqual(cells[2].line2Value, "随机均衡")
    }

    func testAddUniversalClosedLoopTransitionsFromSceneZeroAndAudits() {
        let vm = FlxIosViewModel()
        vm.nodes.removeAll()
        vm.peers.removeAll()
        vm.connected = false

        let v1 = FlxIosV1Store()
        XCTAssertEqual(v1.detectUniversalKind("https://sub.example.com/flx").kind, .subscription)
        XCTAssertEqual(v1.detectUniversalKind("vless://uuid@host:443").kind, .node)
        XCTAssertEqual(v1.detectUniversalKind("flx://pair?t=AB12CD34").kind, .meshPair)

        XCTAssertTrue(v1.addUniversal("https://sub.example.com/flx", name: "Main", viewModel: vm))
        XCTAssertTrue(vm.connected)
        XCTAssertEqual(vm.nodes.count, 2)
        XCTAssertEqual(v1.subscriptions.count, 1)
        XCTAssertEqual(v1.auditLog.first?.action, "sub.fetch")
    }

    func testSubnetHelpToDeviceEditAndPeerDeleteConfirmationClosedLoops() {
        let vm = FlxIosViewModel()
        let v1 = FlxIosV1Store()

        XCTAssertFalse(v1.meshSelf.subnetSharingEnabled)
        v1.openSubnetEditFromHelp()
        XCTAssertTrue(v1.meshSelf.subnetSharingEnabled)
        XCTAssertEqual(v1.editingDeviceId, "self")
        XCTAssertEqual(v1.auditLog.first?.action, "mesh.subnet.enable_prompt")

        let peerId = vm.peers[0].id
        XCTAssertFalse(v1.deletePeer(peerId, confirmed: false, viewModel: vm))
        XCTAssertEqual(vm.peers.count, 1)
        XCTAssertTrue(v1.deletePeer(peerId, confirmed: true, viewModel: vm))
        XCTAssertTrue(vm.peers.isEmpty)
        XCTAssertEqual(v1.auditLog.first?.action, "mesh.peer.delete")
    }

    func testRuleGroupCrudAndInlineRuleActionMutation() {
        let v1 = FlxIosV1Store()
        let grp = v1.createRuleGroup(name: "Work Rules", duplicateFromId: "default")
        XCTAssertEqual(v1.activeRuleGroupId, grp.id)
        XCTAssertEqual(v1.activeRuleGroup.rules.count, 2)
        v1.setRuleAction(ruleId: "r-cn", action: "reject")
        XCTAssertEqual(v1.activeRuleGroup.rules.first(where: { $0.id == "r-cn" })?.action, "reject")
    }

    func testThreeTierResponsiveLayoutBreakpoints() {
        // Flip cover (320pt), folded iPhone Duo (400pt), unfolded iPhone Duo (740/840pt), tri-fold/iPad landscape (960/1194pt)
        XCTAssertEqual(FlxIosLayoutTier.resolve(widthPt: 320), .compact)
        XCTAssertEqual(FlxIosLayoutTier.resolve(widthPt: 375), .compact)
        XCTAssertEqual(FlxIosLayoutTier.resolve(widthPt: 400), .compact)
        XCTAssertEqual(FlxIosLayoutTier.resolve(widthPt: 599), .compact)
        XCTAssertEqual(FlxIosLayoutTier.resolve(widthPt: 600), .medium)
        XCTAssertEqual(FlxIosLayoutTier.resolve(widthPt: 740), .medium)
        XCTAssertEqual(FlxIosLayoutTier.resolve(widthPt: 840), .medium)
        XCTAssertEqual(FlxIosLayoutTier.resolve(widthPt: 899), .medium)
        XCTAssertEqual(FlxIosLayoutTier.resolve(widthPt: 900), .expanded)
        XCTAssertEqual(FlxIosLayoutTier.resolve(widthPt: 1194), .expanded)

        XCTAssertFalse(FlxIosLayoutTier.compact.usesSidebar)
        XCTAssertTrue(FlxIosLayoutTier.medium.usesSidebar)
        XCTAssertTrue(FlxIosLayoutTier.expanded.usesSidebar)
        XCTAssertEqual(FlxIosLayoutTier.expanded.stageMaxWidthPt, 820)
        XCTAssertEqual(FlxIosLayoutTier.expanded.stagePaddingPt, 24)
        XCTAssertEqual(FlxIosLayoutTier.medium.modalMaxWidthPt, 468)
        XCTAssertNil(FlxIosLayoutTier.compact.modalMaxWidthPt)
        XCTAssertEqual(FlxIosLayoutTier.expanded.meshColumns, 2)
        XCTAssertEqual(FlxIosLayoutTier.medium.meshColumns, 1)
    }
}
