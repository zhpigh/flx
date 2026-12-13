// SPDX-License-Identifier: Apache-2.0

import Foundation
import XCTest
@testable import FlxClientCore

final class UdsRpcClientTests: XCTestCase {
    func testStatusAndNodeSelectionOverRealUds() async throws {
        let server = try TestUdsServer()
        defer { server.stop() }

        let client = UdsRpcClient(
            socketPath: server.socketPath,
            tokenFilePath: server.tokenFilePath
        )

        let statusEnv = await client.status()
        XCTAssertTrue(statusEnv.ok)
        XCTAssertEqual(statusEnv.code, .ok)
        let snapshot = try XCTUnwrap(statusEnv.facts.decode(StatusSnapshot.self))
        XCTAssertEqual(snapshot.stateVersion, 1)
        XCTAssertEqual(snapshot.mode, .rule)
        XCTAssertEqual(snapshot.selectedOutbound, "jp-tokyo-01")

        let nodesEnv = await client.listNodes()
        XCTAssertTrue(nodesEnv.ok)
        let nodes = try XCTUnwrap(nodesEnv.facts["nodes"]?.decode([OutboundNode].self))
        XCTAssertEqual(nodes.count, 3)

        let selectEnv = await client.selectNode(outbound: "sg-edge-02")
        XCTAssertTrue(selectEnv.ok)
        XCTAssertEqual(selectEnv.code, .ok)
        XCTAssertEqual(selectEnv.facts["state_version"]?.uint64Value, 2)
    }

    func testModeSetTwoPhaseCommitAndConfirmOverRealUds() async throws {
        let server = try TestUdsServer()
        defer { server.stop() }

        let client = UdsRpcClient(
            socketPath: server.socketPath,
            tokenFilePath: server.tokenFilePath
        )

        // AI-initiated mode switch must trigger 2PC APPROVAL_REQUIRED
        let proposeEnv = await client.setMode(.global, actorKind: "ai", actorId: "codex")
        XCTAssertTrue(proposeEnv.ok)
        XCTAssertEqual(proposeEnv.code, .approvalRequired)
        XCTAssertEqual(proposeEnv.facts["committed"]?.boolValue, false)
        let tx = try XCTUnwrap(proposeEnv.facts["pending_tx"]?.decode(PendingTransaction.self))
        XCTAssertEqual(tx.proposedMode, .global)

        // Confirm transaction commits global mode and increments state_version
        let confirmEnv = await client.confirmTransaction(txId: tx.txId)
        XCTAssertTrue(confirmEnv.ok)
        XCTAssertEqual(confirmEnv.code, .ok)
        XCTAssertEqual(confirmEnv.facts["mode"]?.stringValue, "global")

        let statusAfterEnv = await client.status()
        let statusAfter = try XCTUnwrap(statusAfterEnv.facts.decode(StatusSnapshot.self))
        XCTAssertEqual(statusAfter.mode, .global)
        XCTAssertNil(statusAfter.pendingTx)
    }

    func testModeSetRollbackOverRealUds() async throws {
        let server = try TestUdsServer()
        defer { server.stop() }

        let client = UdsRpcClient(
            socketPath: server.socketPath,
            tokenFilePath: server.tokenFilePath
        )

        let proposeEnv = await client.setMode(.direct, actorKind: "ai", actorId: "codex")
        XCTAssertEqual(proposeEnv.code, .approvalRequired)

        let rollbackEnv = await client.rollback()
        XCTAssertTrue(rollbackEnv.ok)
        XCTAssertEqual(rollbackEnv.code, .rollbackTriggered)
        XCTAssertEqual(rollbackEnv.facts["mode"]?.stringValue, "rule")
    }

    func testHumanPreemptClearsLeasesAndIsolatedProxies() async throws {
        let server = try TestUdsServer()
        defer { server.stop() }
        server.seedActiveAiGovernance()

        let client = UdsRpcClient(
            socketPath: server.socketPath,
            tokenFilePath: server.tokenFilePath
        )

        let leasesBeforeEnv = await client.listLeases()
        let proxiesBeforeEnv = await client.listIsolatedProxies()
        let leasesBefore = try XCTUnwrap(leasesBeforeEnv.facts["leases"]?.decode([TempRuleLease].self))
        let proxiesBefore = try XCTUnwrap(proxiesBeforeEnv.facts["proxies"]?.decode([IsolatedProxyInfo].self))
        XCTAssertEqual(leasesBefore.count, 1)
        XCTAssertEqual(proxiesBefore.count, 1)

        let preemptEnv = await client.humanPreempt()
        XCTAssertTrue(preemptEnv.ok)
        XCTAssertEqual(preemptEnv.code, .ok)
        XCTAssertEqual(preemptEnv.facts["preempted"]?.uint64Value, 2)

        let leasesAfterEnv = await client.listLeases()
        let proxiesAfterEnv = await client.listIsolatedProxies()
        let leasesAfter = try XCTUnwrap(leasesAfterEnv.facts["leases"]?.decode([TempRuleLease].self))
        let proxiesAfter = try XCTUnwrap(proxiesAfterEnv.facts["proxies"]?.decode([IsolatedProxyInfo].self))
        XCTAssertTrue(leasesAfter.isEmpty)
        XCTAssertTrue(proxiesAfter.isEmpty)
    }

    func testDiagnoseAndPreferencesAndAuditOverRealUds() async throws {
        let server = try TestUdsServer()
        defer { server.stop() }

        let client = UdsRpcClient(
            socketPath: server.socketPath,
            tokenFilePath: server.tokenFilePath
        )

        let diagEnv = await client.diagnose(url: "https://api.anthropic.com")
        XCTAssertTrue(diagEnv.ok)
        XCTAssertEqual(diagEnv.code, .ok)
        let report = try XCTUnwrap(diagEnv.facts.decode(DiagnoseReport.self))
        XCTAssertEqual(report.host, "api.anthropic.com")
        XCTAssertEqual(report.steps.count, 4)
        XCTAssertEqual(report.latencyMs, 36)
        XCTAssertTrue(report.probeOk)

        let prefEnv = await client.setPreferences(theme: .dark, localePref: "zh-Hant")
        XCTAssertTrue(prefEnv.ok)
        let updated = try XCTUnwrap(prefEnv.facts.decode(StatusSnapshot.self))
        XCTAssertEqual(updated.theme, .dark)
        XCTAssertEqual(updated.locale, "zh-Hant")

        let auditEnv = await client.listAudit()
        XCTAssertTrue(auditEnv.ok)
        let entries = try XCTUnwrap(auditEnv.facts["entries"]?.decode([AuditEntry].self))
        XCTAssertFalse(entries.isEmpty)
        XCTAssertEqual(entries.last?.stage, "preferences.set")
    }

    func testUnauthorizedTokenIsRejected() async throws {
        let server = try TestUdsServer()
        defer { server.stop() }

        let badClient = UdsRpcClient(
            socketPath: server.socketPath,
            tokenFilePath: nil,
            explicitToken: "invalid-token-value"
        )

        let env = await badClient.status()
        XCTAssertFalse(env.ok)
        XCTAssertEqual(env.code, .unauthorized)
        XCTAssertEqual(env.stepId, "auth")
        XCTAssertFalse(env.retryable)
    }

    func testUnreachableDaemonReturnsRetryableEnvelope() async {
        let client = UdsRpcClient(
            socketPath: "/tmp/flx-nonexistent-\(UUID().uuidString.prefix(8)).sock",
            tokenFilePath: nil,
            explicitToken: "dummy"
        )

        let env = await client.status()
        XCTAssertFalse(env.ok)
        XCTAssertEqual(env.code, .daemonUnreachable)
        XCTAssertTrue(env.retryable)
    }
}
