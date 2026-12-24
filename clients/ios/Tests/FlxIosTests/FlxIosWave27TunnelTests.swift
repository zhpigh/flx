// SPDX-License-Identifier: Apache-2.0

import XCTest
@testable import FlxIosModels

final class FlxIosWave27TunnelTests: XCTestCase {
    func testCgnat10064IpValidationRejectsReservedAddresses() {
        XCTAssertTrue(FlxCgnatMeshPlan.isValidCgnatHostIp("100.64.1.10"))
        XCTAssertTrue(FlxCgnatMeshPlan.isValidCgnatHostIp("100.127.254.254"))

        // Reject outside 100.64.0.0/10, .0/.255, base/top /24, and MagicDNS VIP 100.100.100.100
        XCTAssertFalse(FlxCgnatMeshPlan.isValidCgnatHostIp("100.63.1.1"))
        XCTAssertFalse(FlxCgnatMeshPlan.isValidCgnatHostIp("100.128.0.1"))
        XCTAssertFalse(FlxCgnatMeshPlan.isValidCgnatHostIp("100.64.0.5"))
        XCTAssertFalse(FlxCgnatMeshPlan.isValidCgnatHostIp("100.127.255.5"))
        XCTAssertFalse(FlxCgnatMeshPlan.isValidCgnatHostIp("100.100.100.100"))
        XCTAssertFalse(FlxCgnatMeshPlan.isValidCgnatHostIp("100.65.1.0"))
        XCTAssertFalse(FlxCgnatMeshPlan.isValidCgnatHostIp("100.65.1.255"))

        let fallback = FlxCgnatMeshPlan(localVirtualIp: "100.100.100.100")
        XCTAssertEqual(fallback.localVirtualIp, "100.64.1.10")
        XCTAssertEqual(FlxCgnatMeshPlan.formatReversePtr(ipv4: "100.64.2.9"), "9.2.64.100.in-addr.arpa")
    }

    func testMagicDnsForwardReverseAndThreeStateInvalidation() {
        var table = FlxMagicDnsTable()
        XCTAssertNil(FlxMagicDnsTable.normalizeSlug("../etc/passwd"))
        XCTAssertNil(FlxMagicDnsTable.normalizeSlug("evil.multi.label"))
        XCTAssertNil(FlxMagicDnsTable.normalizeSlug("localhost"))
        XCTAssertEqual(FlxMagicDnsTable.normalizeSlug("MacBook Pro 14"), "macbook-pro-14")

        let entry = table.upsert(peerId: "peer-1", deviceName: "MacBook Pro 14", virtualIp: "100.64.9.42")
        XCTAssertEqual(entry?.fqdn, "macbook-pro-14.flx")
        XCTAssertEqual(table.resolveForward("macbook-pro-14.flx"), "100.64.9.42")
        XCTAssertEqual(table.resolveReversePtr("42.9.64.100.in-addr.arpa"), "macbook-pro-14.flx")

        // Disconnected suspends resolution; reconnected restores; forgotten purges.
        table.setState(peerId: "peer-1", state: .disconnected)
        XCTAssertNil(table.resolveForward("macbook-pro-14.flx"))
        XCTAssertNil(table.resolveReversePtr("42.9.64.100.in-addr.arpa"))

        table.setState(peerId: "peer-1", state: .connected)
        XCTAssertEqual(table.resolveForward("macbook-pro-14.flx"), "100.64.9.42")

        table.setState(peerId: "peer-1", state: .forgotten)
        XCTAssertNil(table.resolveForward("macbook-pro-14.flx"))
    }

    func testTunnelSplitPlanCoversRuleGlobalCgnatAndMagicDns() {
        let lanCidrs = ["10.0.0.0/8", "127.0.0.0/8", "192.168.0.0/16"]
        let mesh = FlxCgnatMeshPlan(localVirtualIp: "100.64.8.20")

        let rulePlan = FlxTunnelRoutePlan.build(mode: .rule, excludedLanCidrs: lanCidrs, meshPlan: mesh)
        XCTAssertEqual(rulePlan.routingMode, .rule)
        XCTAssertEqual(rulePlan.ipv4Addresses, ["198.18.0.1", "100.64.8.20"])
        XCTAssertEqual(rulePlan.ipv4SubnetMasks, ["255.254.0.0", "255.192.0.0"])
        XCTAssertTrue(rulePlan.includedCidrs.contains("100.64.0.0/10"))
        XCTAssertTrue(rulePlan.includedCidrs.contains("198.18.0.0/15"))
        XCTAssertEqual(rulePlan.dnsServers, ["198.18.0.2", "100.100.100.100"])
        XCTAssertEqual(rulePlan.dnsSearchDomains, ["flx"])
        XCTAssertTrue(rulePlan.proxyExceptionList.contains("*.flx"))
        XCTAssertTrue(rulePlan.proxyExceptionList.contains("100.64.0.0/10"))
        XCTAssertTrue(rulePlan.excludedCidrs.contains("114.0.0.0/9"))

        let globalPlan = FlxTunnelRoutePlan.build(mode: .global, excludedLanCidrs: lanCidrs, meshPlan: mesh)
        XCTAssertEqual(globalPlan.routingMode, .global)
        XCTAssertEqual(globalPlan.excludedCidrs, lanCidrs)
        XCTAssertFalse(globalPlan.excludedCidrs.contains("114.0.0.0/9"))
    }

    func testPacketTunnelMemoryGuardEnforces15MbHardCeiling() {
        XCTAssertEqual(FlxTunnelMemoryBudget.hardLimitBytes, 15 * 1024 * 1024)
        XCTAssertEqual(FlxTunnelMemoryBudget.softWatermarkBytes, 12 * 1024 * 1024)

        let normal = FlxTunnelMemoryBudget.evaluate(footprintBytes: 8 * 1024 * 1024)
        XCTAssertEqual(normal.pressure, .normal)
        XCTAssertTrue(normal.withinBudget)
        XCTAssertEqual(normal.recommendedPacketBatchSize, 64)
        XCTAssertEqual(normal.recommendedDnsCacheEntries, 1024)

        let warning = FlxTunnelMemoryBudget.evaluate(footprintBytes: 13 * 1024 * 1024)
        XCTAssertEqual(warning.pressure, .warning)
        XCTAssertTrue(warning.withinBudget)
        XCTAssertLessThan(warning.recommendedPacketBatchSize, normal.recommendedPacketBatchSize)
        XCTAssertLessThan(warning.recommendedDnsCacheEntries, normal.recommendedDnsCacheEntries)

        let critical = FlxTunnelMemoryBudget.evaluate(footprintBytes: 15 * 1024 * 1024)
        XCTAssertEqual(critical.pressure, .critical)
        XCTAssertFalse(critical.withinBudget)

        let live = FlxTunnelMemoryBudget.evaluateCurrentProcess()
        XCTAssertEqual(live.hardLimitBytes, 15 * 1024 * 1024)
        XCTAssertGreaterThan(live.footprintBytes, 0)
    }
}
