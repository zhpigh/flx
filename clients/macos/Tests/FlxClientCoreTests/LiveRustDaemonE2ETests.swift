// SPDX-License-Identifier: Apache-2.0

import Darwin
import Foundation
import XCTest
@testable import FlxClientCore

final class LiveRustDaemonE2ETests: XCTestCase {
    // MARK: - EmbeddedDaemonManager Unit Tests

    func testEmbeddedDaemonLaunchArgsNeverMutateHostSysProxy() {
        let cfg = EmbeddedDaemonConfig(
            binaryURL: URL(fileURLWithPath: "/Applications/flx.app/Contents/Helpers/flxctl"),
            runtimeDirectory: URL(fileURLWithPath: "/tmp/flx-unit-args", isDirectory: true)
        )
        let args = cfg.launchArguments()
        XCTAssertFalse(args.contains("--sysproxy"), "Embedded daemon must never implicitly pass --sysproxy")
        XCTAssertTrue(args.contains("--mixed-listen"))
        XCTAssertTrue(args.contains("127.0.0.1:0"))
        XCTAssertTrue(args.contains("--socket"))
        XCTAssertTrue(args.contains("--token-file"))
        XCTAssertTrue(args.contains("--profile"))
    }

    func testEmbeddedDaemonRejectsOverlongUnixSocketPath() {
        let longDir = URL(fileURLWithPath: "/tmp/" + String(repeating: "a", count: 110), isDirectory: true)
        let cfg = EmbeddedDaemonConfig(
            binaryURL: URL(fileURLWithPath: "/bin/echo"),
            runtimeDirectory: longDir
        )
        let mgr = EmbeddedDaemonManager(config: cfg)
        XCTAssertThrowsError(try mgr.start()) { err in
            guard case EmbeddedDaemonError.socketPathTooLong = err else {
                XCTFail("Expected socketPathTooLong, got \(err)")
                return
            }
        }
    }

    func testEmbeddedDaemonBinaryLocatorPrefersEnvAndAppBundleHelpers() throws {
        let tmp = try EmbeddedDaemonManager.makeIsolatedTempDirectory(prefix: "flx-loc")
        defer { try? FileManager.default.removeItem(at: tmp) }

        let appBundle = tmp.appendingPathComponent("flx.app", isDirectory: true)
        let helpersDir = appBundle.appendingPathComponent("Contents/Helpers", isDirectory: true)
        try FileManager.default.createDirectory(at: helpersDir, withIntermediateDirectories: true)
        let bundledBin = helpersDir.appendingPathComponent("flxctl")
        try Data("#!/bin/sh\nexit 0\n".utf8).write(to: bundledBin)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: bundledBin.path)

        let located = EmbeddedDaemonManager.locateDaemonBinary(
            explicitURL: nil,
            environment: [:],
            bundleURL: appBundle,
            executableURL: nil
        )
        XCTAssertEqual(located?.path, bundledBin.path)
    }

    // MARK: - 8-Step Real Swift <-> Rust Live Process UDS E2E (ZERO MOCK)

    func testLiveRustDaemonEightStepCrossProcessE2E() async throws {
        let env = ProcessInfo.processInfo.environment
        guard let binPath = env["FLX_LIVE_DAEMON_BIN"] ?? env["FLX_DAEMON_BIN"],
              !binPath.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            throw XCTSkip("Set FLX_LIVE_DAEMON_BIN to target/release/flxctl to run live Rust cross-process E2E")
        }

        let binaryURL = URL(fileURLWithPath: binPath)
        XCTAssertTrue(FileManager.default.isExecutableFile(atPath: binaryURL.path), "flxctl binary must be executable")

        let runtimeDir = try EmbeddedDaemonManager.makeIsolatedTempDirectory(prefix: "flx-e2e")
        let config = EmbeddedDaemonConfig(
            binaryURL: binaryURL,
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
        XCTAssertTrue(daemon.isRunning)
        let daemonPid = try XCTUnwrap(daemon.processIdentifier)
        XCTAssertGreaterThan(daemonPid, 0)

        let client = daemon.makeRpcClient(defaultLocale: "en", timeoutSeconds: 8.0)

        // 1. status: verify 6 themes, 200 locales, valid mixed_listen loopback port
        let statusEnv = await client.status()
        XCTAssertTrue(statusEnv.ok, "status failed: \(statusEnv.diagnostic ?? statusEnv.message)")
        XCTAssertEqual(statusEnv.code, .ok)
        let statusSnap = try XCTUnwrap(statusEnv.facts.decode(StatusSnapshot.self))
        XCTAssertEqual(statusSnap.availableThemes?.count, 6)
        XCTAssertEqual(statusSnap.supportedLocalesCount, 200)
        let mixedListen = try XCTUnwrap(statusSnap.mixedListen)
        XCTAssertTrue(mixedListen.hasPrefix("127.0.0.1:"), "mixed_listen must bind loopback: \(mixedListen)")
        let mixedPort = try XCTUnwrap(UInt16(mixedListen.split(separator: ":").last ?? ""))
        XCTAssertGreaterThan(mixedPort, 0)

        // 2. nodes.import: Shadowrocket + Surge + wg-quick + legacy weak crypto warnings
        let surgePayload = """
        [General]
        loglevel = notify
        [Proxy]
        sr-tokyo = trojan, tokyo.example.com, 443, password=demo
        corp-legacy-pptp = pptp, vpn.corp.example.com, 1723
        [Proxy Group]
        Auto = select, sr-tokyo, corp-legacy-pptp
        [Rule]
        DOMAIN-SUFFIX,anthropic.com,Auto
        FINAL,DIRECT
        """
        let surgeEnv = await client.importNodes(payload: surgePayload)
        XCTAssertTrue(surgeEnv.ok, "Surge/Shadowrocket import failed: \(surgeEnv.diagnostic ?? surgeEnv.message)")
        XCTAssertEqual(surgeEnv.code, .ok)
        let surgeResult = try XCTUnwrap(surgeEnv.facts.decode(NodesImportResult.self))
        XCTAssertGreaterThanOrEqual(surgeResult.imported, 2)
        XCTAssertFalse(surgeResult.legacyWarnings.isEmpty, "Legacy PPTP node must emit legacy_warnings")
        XCTAssertEqual(surgeResult.legacyWarnings.first?.protocolName, "pptp")

        let wgQuickPayload = """
        [Interface]
        PrivateKey = YWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWE=
        Address = 10.7.0.2/32
        DNS = 1.1.1.1

        [Peer]
        PublicKey = YmJiYmJiYmJiYmJiYmJiYmJiYmJiYmJiYmJiYmJiYmI=
        Endpoint = wg.example.com:51820
        AllowedIPs = 0.0.0.0/0
        """
        let wgEnv = await client.importNodes(payload: wgQuickPayload)
        XCTAssertTrue(wgEnv.ok, "wg-quick import failed: \(wgEnv.diagnostic ?? wgEnv.message)")
        let wgResult = try XCTUnwrap(wgEnv.facts.decode(NodesImportResult.self))
        XCTAssertEqual(wgResult.imported, 1)

        // 3. mode.set (AI 2PC APPROVAL_REQUIRED) -> human.preempt restores rule snapshot
        let proposeEnv = await client.setMode(.global, actorKind: "ai", actorId: "e2e-agent", reason: "test 2pc")
        XCTAssertTrue(proposeEnv.ok)
        XCTAssertEqual(proposeEnv.code, .approvalRequired)
        let pendingTx = try XCTUnwrap(proposeEnv.facts["pending_tx"]?.decode(PendingTransaction.self))
        XCTAssertEqual(pendingTx.proposedMode, .global)

        let preemptEnv = await client.humanPreempt(actorId: "owner", reason: "human preempt test")
        XCTAssertTrue(preemptEnv.ok)
        XCTAssertEqual(preemptEnv.code, .ok)

        let afterPreemptEnv = await client.status()
        let afterPreempt = try XCTUnwrap(afterPreemptEnv.facts.decode(StatusSnapshot.self))
        XCTAssertEqual(afterPreempt.mode, .rule)
        XCTAssertNil(afterPreempt.pendingTx)

        // 4. isolated_proxy.create / list / revoke
        let createProxyEnv = await client.createIsolatedProxy(outbound: "direct", ttlSecs: 60)
        XCTAssertTrue(createProxyEnv.ok)
        XCTAssertEqual(createProxyEnv.code, .ok)
        let createdProxy = try XCTUnwrap(createProxyEnv.facts["proxy"]?.decode(IsolatedProxyInfo.self))
        XCTAssertTrue(createdProxy.listenAddr.hasPrefix("127.0.0.1:"))

        let listProxyEnv = await client.listIsolatedProxies()
        XCTAssertTrue(listProxyEnv.ok)
        let listedProxies = try XCTUnwrap(listProxyEnv.facts["proxies"]?.decode([IsolatedProxyInfo].self))
        XCTAssertTrue(listedProxies.contains { $0.proxyId == createdProxy.proxyId })

        let revokeProxyEnv = await client.revokeIsolatedProxy(proxyId: createdProxy.proxyId)
        XCTAssertTrue(revokeProxyEnv.ok)
        XCTAssertEqual(revokeProxyEnv.code, .ok)

        let listAfterRevokeEnv = await client.listIsolatedProxies()
        let listedAfterRevoke = try XCTUnwrap(listAfterRevokeEnv.facts["proxies"]?.decode([IsolatedProxyInfo].self))
        XCTAssertFalse(listedAfterRevoke.contains { $0.proxyId == createdProxy.proxyId })

        // 5. heal.run (real loopback TCP bidirectional echo -> HealthyVerified + UntrustedExternal -> UNAUTHORIZED)
        let echoServer = try LoopbackTcpEchoServer()
        defer { echoServer.stop() }
        let echoTarget = "127.0.0.1:\(echoServer.port)"

        let healEnv = await client.runHeal(
            target: echoTarget,
            timeoutMs: 1500,
            minThroughputKbps: 1
        )
        XCTAssertTrue(healEnv.ok, "heal.run failed: \(healEnv.diagnostic ?? healEnv.message)")
        XCTAssertEqual(healEnv.code, .ok)
        let healReport = try XCTUnwrap(healEnv.facts["report"]?.decode(HealReport.self))
        XCTAssertEqual(healReport.state, .healthyVerified)
        XCTAssertGreaterThan(healReport.verifiedBidirectionalBytes, 0)

        let untrustedHealEnv = await client.runHeal(
            target: echoTarget,
            trust: "untrusted_external",
            actorKind: "ai",
            actorId: "untrusted-bot"
        )
        XCTAssertFalse(untrustedHealEnv.ok)
        XCTAssertEqual(untrustedHealEnv.code, .unauthorized)

        // 6. mesh.status / mesh.peers / mesh.expose (safe :17322 allowed, high-risk :17320 denied)
        let meshStatusEnv = await client.meshStatus()
        XCTAssertTrue(meshStatusEnv.ok)
        let meshSnap = try XCTUnwrap(meshStatusEnv.facts["mesh"]?.decode(MeshStatusSnapshot.self))
        XCTAssertFalse(meshSnap.localPubkeyFingerprint.isEmpty)
        XCTAssertTrue(meshSnap.magicDnsSuffix.hasSuffix(".flx.mesh"))

        let meshPeersEnv = await client.meshPeers()
        XCTAssertTrue(meshPeersEnv.ok)
        let meshPeers = try XCTUnwrap(meshPeersEnv.facts["peers"]?.decode([MeshPeerRecord].self))
        XCTAssertEqual(meshPeers.count, meshSnap.peerCount)

        let safeExposeEnv = await client.meshExpose(port: 17322, label: "mgo-sync")
        XCTAssertTrue(safeExposeEnv.ok, "Safe port 17322 should be exposed")
        XCTAssertEqual(safeExposeEnv.code, .ok)

        let highRiskExposeEnv = await client.meshExpose(port: 17320, label: "admin-console", allowHighRisk: false)
        XCTAssertFalse(highRiskExposeEnv.ok, "High-risk port 17320 must be denied by default")
        XCTAssertEqual(highRiskExposeEnv.code, .unauthorized)

        // 7. sysproxy.status (non-destructive read-only status)
        let sysProxyEnv = await client.sysproxyStatus()
        XCTAssertTrue(sysProxyEnv.ok)
        XCTAssertEqual(sysProxyEnv.code, .ok)
        let sysProxySnap = try XCTUnwrap(sysProxyEnv.facts.decode(SysProxyStatusReport.self))
        XCTAssertFalse(sysProxySnap.managedActive, "Default embedded daemon must never mutate host OS sysproxy")

        // 8. Wave 8A/8B Liquid Mesh: liquid.status -> liquid.route -> pinned_bypass -> liquid.policy
        let liquidStatusEnv = await client.liquidStatus()
        XCTAssertTrue(liquidStatusEnv.ok, "liquid.status failed: \(liquidStatusEnv.diagnostic ?? liquidStatusEnv.message)")
        XCTAssertEqual(liquidStatusEnv.code, .ok)
        let liquidSnap = try XCTUnwrap(liquidStatusEnv.facts["liquid"]?.decode(LiquidStatusSnapshot.self))
        XCTAssertFalse(liquidSnap.localNodeId.isEmpty)
        XCTAssertEqual(liquidSnap.shareEgress, .auto)

        let ghRouteEnv = await client.liquidRoute(target: "github.com", qosClass: "ControlTunnel")
        XCTAssertTrue(ghRouteEnv.ok, "liquid.route(github.com) failed: \(ghRouteEnv.diagnostic ?? ghRouteEnv.message)")
        XCTAssertEqual(ghRouteEnv.code, .ok)
        let ghDecision = try XCTUnwrap(ghRouteEnv.facts["decision"]?.decode(LiquidRouteDecision.self))
        XCTAssertEqual(ghDecision.target, "github.com")
        XCTAssertEqual(ghDecision.qosClass, .controlTunnel)
        XCTAssertEqual(ghDecision.selectedKind, .localDirect)
        XCTAssertEqual(ghDecision.endStateTruth, .verified)

        let loopbackRouteEnv = await client.liquidRoute(target: "127.0.0.1", qosClass: "ControlTunnel")
        XCTAssertTrue(loopbackRouteEnv.ok, "liquid.route(127.0.0.1) failed: \(loopbackRouteEnv.diagnostic ?? loopbackRouteEnv.message)")
        let loopbackDecision = try XCTUnwrap(loopbackRouteEnv.facts["decision"]?.decode(LiquidRouteDecision.self))
        XCTAssertEqual(loopbackDecision.selectedKind, .pinnedBypass)
        XCTAssertEqual(loopbackDecision.endStateTruth, .verified)

        let policyEnv = await client.liquidPolicy(shareEgress: .always)
        XCTAssertTrue(policyEnv.ok, "liquid.policy(always) failed: \(policyEnv.diagnostic ?? policyEnv.message)")
        XCTAssertEqual(policyEnv.code, .ok)
        let updatedLiquid = try XCTUnwrap(policyEnv.facts["liquid"]?.decode(LiquidStatusSnapshot.self))
        XCTAssertEqual(updatedLiquid.shareEgress, .always)

        let untrustedPolicyEnv = await client.liquidPolicy(
            shareEgress: .off,
            actorKind: "ai",
            actorId: "untrusted-bot",
            trust: "untrusted_external"
        )
        XCTAssertFalse(untrustedPolicyEnv.ok)
        XCTAssertEqual(untrustedPolicyEnv.code, .unauthorized)

        // 9. Wave 8A/8B One-Click Pairing: pair.create -> pair.inspect (domain-separated, zero plaintext audit)
        let pairCreateEnv = await client.pairCreate(relayUrl: "https://relay.example.com", ttlSecs: 180)
        XCTAssertTrue(pairCreateEnv.ok, "pair.create failed: \(pairCreateEnv.diagnostic ?? pairCreateEnv.message)")
        XCTAssertEqual(pairCreateEnv.code, .ok)
        let createdPair = try XCTUnwrap(pairCreateEnv.facts.decode(PairCreateResult.self))
        XCTAssertTrue(createdPair.uri.hasPrefix("flx://pair?"))
        XCTAssertEqual(createdPair.tokenFingerprintSha256.count, 64)
        XCTAssertTrue(createdPair.zeroAuditPlaintext)
        XCTAssertTrue(createdPair.authDomainSeparated)
        XCTAssertFalse(createdPair.debugDescription.contains("token="), "L-014: debugDescription must redact plaintext URI")
        let redactedPairEnv = pairCreateEnv.redactingPairingUri()
        XCTAssertNil(redactedPairEnv.facts["uri"], "L-014: redacted envelope must strip facts.uri")
        let redactedJson = String(data: try JSONEncoder().encode(redactedPairEnv), encoding: .utf8) ?? ""
        XCTAssertFalse(redactedJson.contains("flx://pair?"))
        XCTAssertFalse(redactedJson.contains("token="))

        let pairInspectEnv = await client.pairInspect(uri: createdPair.uri)
        XCTAssertTrue(pairInspectEnv.ok, "pair.inspect failed: \(pairInspectEnv.diagnostic ?? pairInspectEnv.message)")
        XCTAssertEqual(pairInspectEnv.code, .ok)
        let inspectedPair = try XCTUnwrap(pairInspectEnv.facts.decode(PairInspectResult.self))
        XCTAssertTrue(inspectedPair.valid)
        XCTAssertEqual(inspectedPair.tokenFingerprintSha256, createdPair.tokenFingerprintSha256)
        XCTAssertEqual(inspectedPair.routingTag, createdPair.routingTag)
        XCTAssertTrue(inspectedPair.authDomainSeparated)

        // 9b. Wave 49 Brain RPC live contract: override_mode="flx", wearable_relay IDs, TTL max, empty probe rejection
        let flxRoute = await client.callBrainRpc("brain.route_model", extra: ["model": .string("deepseek-chat"), "override_mode": .string(BrainNetworkRoute.viaFlx.rpcOverrideMode)])
        XCTAssertTrue(flxRoute.ok, "override_mode=flx must be accepted: \(flxRoute.diagnostic ?? flxRoute.message)")
        XCTAssertEqual(flxRoute.facts["decision"]?["target"]?.stringValue, "flx_proxy")
        let badMode = await client.callBrainRpc("brain.route_model", extra: ["model": .string("deepseek-chat"), "override_mode": .string("via_flx")])
        XCTAssertFalse(badMode.ok); XCTAssertEqual(badMode.code, .invalidArgument)
        let emptyProbe = await client.callBrainRpc("brain.route_model", extra: ["override_mode": .string("auto")])
        XCTAssertFalse(emptyProbe.ok); XCTAssertEqual(emptyProbe.code, .invalidArgument)

        let wearMissing = await client.callBrainRpc("brain.lease.issue", extra: ["kind": .string("wearable_relay"), "subject_id": .string("watch-u"), "allowed_models": .array([.string("gpt-4o")]), "max_calls": .int(5), "ttl_secs": .int(3600)])
        XCTAssertFalse(wearMissing.ok); XCTAssertEqual(wearMissing.code, .invalidArgument)
        let wearWithIds = await client.callBrainRpc("brain.lease.issue", extra: ["kind": .string("wearable_relay"), "subject_id": .string("watch-u"), "device_id": .string("watch-demo"), "parent_device_id": .string("local-host"), "allowed_models": .array([.string("gpt-4o")]), "max_calls": .int(5), "ttl_secs": .int(3600)])
        XCTAssertFalse(wearWithIds.ok); XCTAssertEqual(wearWithIds.code, .notFound)
        XCTAssertEqual(wearWithIds.facts["brain_error_code"]?.stringValue, "brain_device_not_found")

        let ttlOk = await client.callBrainRpc("brain.lease.issue", extra: ["kind": .string("pure_inference_sandbox"), "subject_id": .string("guest-24h"), "allowed_models": .array([.string("gpt-4o")]), "max_calls": .int(10), "ttl_secs": .int(86_400)])
        XCTAssertTrue(ttlOk.ok, "24h TTL must succeed: \(ttlOk.diagnostic ?? ttlOk.message)")
        let ttlOver = await client.callBrainRpc("brain.lease.issue", extra: ["kind": .string("pure_inference_sandbox"), "subject_id": .string("guest-7d"), "allowed_models": .array([.string("gpt-4o")]), "max_calls": .int(10), "ttl_secs": .int(604_800)])
        XCTAssertFalse(ttlOver.ok); XCTAssertEqual(ttlOver.code, .invalidArgument)

        // 10. EmbeddedDaemonManager.stop(): clean exit, 0 leftover socket/token, 0 zombie process
        daemon.stop()
        XCTAssertFalse(daemon.isRunning)
        XCTAssertNil(daemon.processIdentifier)
        XCTAssertEqual(Darwin.kill(daemonPid, 0), -1, "Daemon process \(daemonPid) must be fully terminated")
        XCTAssertEqual(errno, ESRCH, "Expected ESRCH (no residual process)")
        XCTAssertFalse(FileManager.default.fileExists(atPath: config.socketPath), "Socket must be removed")
        XCTAssertFalse(FileManager.default.fileExists(atPath: config.tokenFilePath), "Token file must be removed")
    }
}

/// Real POSIX loopback TCP echo responder so `heal.run` verifies real bidirectional bytes (ZERO MOCK).
private final class LoopbackTcpEchoServer: @unchecked Sendable {
    let port: UInt16
    private let listenFd: Int32
    private var running = true
    private let queue = DispatchQueue(label: "dev.flx.tests.loopback-echo")

    init() throws {
        let fd = Darwin.socket(AF_INET, SOCK_STREAM, 0)
        guard fd >= 0 else { throw POSIXError(.EIO) }
        var reuse: Int32 = 1
        _ = Darwin.setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &reuse, socklen_t(MemoryLayout<Int32>.size))

        var addr = sockaddr_in()
        addr.sin_len = UInt8(MemoryLayout<sockaddr_in>.size)
        addr.sin_family = sa_family_t(AF_INET)
        addr.sin_port = 0
        addr.sin_addr = in_addr(s_addr: inet_addr("127.0.0.1"))

        let bindRes = withUnsafePointer(to: &addr) { ptr in
            ptr.withMemoryRebound(to: sockaddr.self, capacity: 1) {
                Darwin.bind(fd, $0, socklen_t(MemoryLayout<sockaddr_in>.size))
            }
        }
        guard bindRes == 0, Darwin.listen(fd, 8) == 0 else {
            Darwin.close(fd)
            throw POSIXError(.EADDRINUSE)
        }

        var bound = sockaddr_in()
        var len = socklen_t(MemoryLayout<sockaddr_in>.size)
        _ = withUnsafeMutablePointer(to: &bound) { ptr in
            ptr.withMemoryRebound(to: sockaddr.self, capacity: 1) {
                Darwin.getsockname(fd, $0, &len)
            }
        }
        self.listenFd = fd
        self.port = UInt16(bigEndian: bound.sin_port)

        queue.async { [weak self] in
            self?.acceptLoop()
        }
    }

    private func acceptLoop() {
        while running {
            let clientFd = Darwin.accept(listenFd, nil, nil)
            if clientFd < 0 { break }
            var buf = [UInt8](repeating: 0, count: 8192)
            while true {
                let n = Darwin.read(clientFd, &buf, buf.count)
                if n <= 0 { break }
                var written = 0
                while written < n {
                    let w = buf.withUnsafeBytes { raw in
                        Darwin.write(clientFd, raw.baseAddress!.advanced(by: written), n - written)
                    }
                    if w <= 0 { break }
                    written += w
                }
            }
            Darwin.close(clientFd)
        }
    }

    func stop() {
        running = false
        Darwin.shutdown(listenFd, SHUT_RDWR)
        Darwin.close(listenFd)
    }
}
