// SPDX-License-Identifier: Apache-2.0

import Darwin
import Foundation
import XCTest
@testable import FlxClientCore

/// Wave 10A/10B unit tests + real Swift <-> Rust cross-process UDS E2E covering:
/// - `nodes.test_latency` (production SSRF guard safely rejects `127.0.0.1` even when a local TCP listener is bound)
/// - `nodes.remove` (safe deletion + `direct` built-in protection)
/// - `sysproxy.apply` (strict dry-run mode `FLX_SYSPROXY_DRY_RUN=1` -> NEVER touches host Mac `networksetup`,
///   plus Human-only enforcement rejecting AI actors with `UNAUTHORIZED`)
/// - `traffic.stats` & `connections.list`
/// - `TrafficFormatter` speed formatting & smart subscription URL detection
final class Wave10RealUsabilityE2ETests: XCTestCase {
    func testTrafficFormatterAndSubscriptionUrlDetection() {
        XCTAssertEqual(TrafficFormatter.formatSpeed(0), "0 B/s")
        XCTAssertEqual(TrafficFormatter.formatSpeed(512), "512 B/s")
        XCTAssertEqual(TrafficFormatter.formatSpeed(12 * 1024), "12 KB/s")
        XCTAssertEqual(TrafficFormatter.formatSpeed(1_468_006), "1.4 MB/s")

        XCTAssertTrue(TrafficFormatter.isSubscriptionUrl("https://sub.example.org/clash?token=abc"))
        XCTAssertTrue(TrafficFormatter.isSubscriptionUrl("http://127.0.0.1:8080/feed"))
        XCTAssertFalse(TrafficFormatter.isSubscriptionUrl("vless://uuid@example.com:443#hk"))
        XCTAssertFalse(TrafficFormatter.isSubscriptionUrl("https://a.example/1\nhttps://b.example/2"))
        XCTAssertFalse(TrafficFormatter.isSubscriptionUrl("proxies:\n  - name: hk"))
    }

    @MainActor
    func testNodeGroupingFiltersBuiltinsAndSupportsSearch() {
        let suite = "dev.flx.tests.wave10.group.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defaults.removePersistentDomain(forName: suite)

        let vm = AppViewModel(
            transport: UdsRpcClient(socketPath: "/tmp/unused.sock", tokenFilePath: nil, explicitToken: "x"),
            themeController: ThemeController(defaults: defaults),
            localeStore: GlobalLocaleStore(defaults: defaults, preferredLanguages: ["zh-Hans"])
        )
        vm.nodes = [
            OutboundNode(name: "direct", protocolName: "direct", server: "", port: 0),
            OutboundNode(name: "reject", protocolName: "reject", server: "", port: 0),
            OutboundNode(name: "HK-01", protocolName: "vless", server: "1.1.1.1", port: 443, group: "Asia", lastRttMs: 32),
            OutboundNode(name: "SG-02", protocolName: "hysteria2", server: "2.2.2.2", port: 443, group: "Asia", lastRttMs: 65),
            OutboundNode(name: "US-01", protocolName: "wireguard", server: "3.3.3.3", port: 51820, group: nil)
        ]

        XCTAssertEqual(vm.userNodes.count, 3)
        XCTAssertEqual(vm.quickSwitchNodes.map(\.name), ["HK-01", "SG-02", "US-01"])

        let groups = vm.groupedUserNodes(defaultGroupTitle: "Default")
        XCTAssertEqual(groups.map(\.title), ["Asia", "Default"])
        XCTAssertEqual(groups[0].nodes.map(\.name), ["HK-01", "SG-02"])
        XCTAssertEqual(groups[1].nodes.map(\.name), ["US-01"])

        vm.nodeSearchQuery = "hy2"
        let filtered = vm.groupedUserNodes(defaultGroupTitle: "Default")
        XCTAssertEqual(filtered.count, 1)
        XCTAssertEqual(filtered[0].nodes.map(\.name), ["SG-02"])

        XCTAssertEqual(vm.latencyDisplay(for: vm.userNodes[0]), .measured(32))
        vm.latencyFailedNodes.insert("US-01")
        XCTAssertEqual(vm.latencyDisplay(for: vm.userNodes[2]), .timeout)

        for i in 0..<30 {
            vm.recordTrafficSample(Double(i * 1024), maxPoints: 24)
        }
        XCTAssertEqual(vm.trafficHistory.count, 24)
        XCTAssertEqual(vm.trafficHistory.first, Double(6 * 1024))
        XCTAssertEqual(vm.trafficHistory.last, Double(29 * 1024))
    }

    func testLiveRustDaemonWave10RealUsabilityE2E() async throws {
        let env = ProcessInfo.processInfo.environment
        guard let binPath = env["FLX_LIVE_DAEMON_BIN"] ?? env["FLX_DAEMON_BIN"],
              !binPath.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            throw XCTSkip("Set FLX_LIVE_DAEMON_BIN to run Wave 10A real Rust UDS E2E")
        }

        let runtimeDir = try EmbeddedDaemonManager.makeIsolatedTempDirectory(prefix: "flx-w10")
        let config = EmbeddedDaemonConfig(
            binaryURL: URL(fileURLWithPath: binPath),
            runtimeDirectory: runtimeDir,
            mixedListenAddr: "127.0.0.1:0",
            confirmMs: 10_000,
            startupTimeoutSeconds: 8.0,
            shutdownTimeoutSeconds: 3.0,
            removeRuntimeDirectoryOnStop: true,
            extraEnvironment: ["FLX_SYSPROXY_DRY_RUN": "1"]
        )
        let daemon = EmbeddedDaemonManager(config: config)
        defer { daemon.stop() }

        try daemon.start()
        let daemonPid = try XCTUnwrap(daemon.processIdentifier)
        let client = daemon.makeRpcClient(defaultLocale: "zh-Hans", timeoutSeconds: 8.0)

        // Start a real local TCP listener to prove production flxctl's Wave 80 P0 SSRF guard
        // safely refuses to probe 127.0.0.1 even when a loopback socket is actively accepting.
        let listener = try LoopbackTcpAcceptor()
        defer { listener.stop() }

        let surgeConfig = """
        [Proxy]
        local-fast = trojan, 127.0.0.1, \(listener.port), password=test
        dead-node = trojan, 127.0.0.1, 1, password=test
        """
        let importEnv = await client.importNodes(payload: surgeConfig)
        XCTAssertTrue(importEnv.ok, "Import failed: \(importEnv.diagnostic ?? importEnv.message)")

        // 1. nodes.test_latency: production flxctl enforces Wave 80 P0 SSRF guard on 127.0.0.1
        let latEnv = await client.testNodesLatency(names: ["local-fast", "dead-node"], timeoutMs: 600)
        XCTAssertTrue(latEnv.ok, "nodes.test_latency failed: \(latEnv.diagnostic ?? latEnv.message)")
        XCTAssertEqual(latEnv.code, .ok)
        let latResp = try XCTUnwrap(latEnv.facts.decode(NodesLatencyResponse.self))
        XCTAssertEqual(latResp.testedCount, 2)
        let fastResult = try XCTUnwrap(latResp.results.first { $0.name == "local-fast" })
        XCTAssertFalse(fastResult.reachable, "Production flxctl must block 127.0.0.1 latency probe (Wave 80 P0 SSRF guard)")
        XCTAssertNil(fastResult.rttMs)

        // Verify SSRF-rejected loopback probe does not cache a latency value in nodes.list
        let listEnv = await client.listNodes()
        let nodes = try XCTUnwrap(listEnv.facts["nodes"]?.decode([OutboundNode].self))
        let listedFast = try XCTUnwrap(nodes.first { $0.name == "local-fast" })
        XCTAssertNil(listedFast.lastRttMs)

        // 2. nodes.remove: delete user node + protect built-in direct
        let removeEnv = await client.removeNode(name: "dead-node")
        XCTAssertTrue(removeEnv.ok, "nodes.remove failed: \(removeEnv.diagnostic ?? removeEnv.message)")
        let removeRes = try XCTUnwrap(removeEnv.facts.decode(NodeRemoveResult.self))
        XCTAssertTrue(removeRes.removed)
        XCTAssertEqual(removeRes.name, "dead-node")

        let removeDirectEnv = await client.removeNode(name: "direct")
        XCTAssertFalse(removeDirectEnv.ok, "Built-in direct node must be protected from removal")

        // 3. sysproxy.apply (dry-run): Human enable/disable succeeds without mutating host OS; AI rejected
        let aiSysProxyEnv = await client.applySysProxy(enable: true, actorKind: "ai", actorId: "bot")
        XCTAssertFalse(aiSysProxyEnv.ok)
        XCTAssertEqual(aiSysProxyEnv.code, .unauthorized)

        let enableEnv = await client.applySysProxy(enable: true, actorKind: "human", actorId: "macos-test")
        XCTAssertTrue(enableEnv.ok, "sysproxy.apply(true) failed: \(enableEnv.diagnostic ?? enableEnv.message)")
        let enabledRes = try XCTUnwrap(enableEnv.facts.decode(SysProxyApplyResult.self))
        XCTAssertTrue(enabledRes.sysproxyEnabled)
        XCTAssertTrue(enabledRes.dryRun, "Test MUST run in dry-run mode to protect host networksetup")
        XCTAssertTrue(enabledRes.snapshotExists)

        let disableEnv = await client.applySysProxy(enable: false, actorKind: "human", actorId: "macos-test")
        XCTAssertTrue(disableEnv.ok, "sysproxy.apply(false) failed: \(disableEnv.diagnostic ?? disableEnv.message)")
        let disabledRes = try XCTUnwrap(disableEnv.facts.decode(SysProxyApplyResult.self))
        XCTAssertFalse(disabledRes.sysproxyEnabled)
        XCTAssertTrue(disabledRes.dryRun)

        // 4. traffic.stats & connections.list
        let statsEnv = await client.trafficStats()
        XCTAssertTrue(statsEnv.ok)
        XCTAssertEqual(statsEnv.code, .ok)
        let stats = try XCTUnwrap(statsEnv.facts.decode(TrafficStats.self))
        XCTAssertGreaterThanOrEqual(stats.activeConnections, 0)

        let connsEnv = await client.listConnections()
        XCTAssertTrue(connsEnv.ok)
        XCTAssertEqual(connsEnv.code, .ok)
        let conns = try XCTUnwrap(connsEnv.facts.decode(ConnectionsListResult.self))
        XCTAssertGreaterThanOrEqual(conns.activeConnections, 0)

        // 5. Clean daemon termination
        daemon.stop()
        XCTAssertEqual(Darwin.kill(daemonPid, 0), -1)
        XCTAssertEqual(errno, ESRCH)
    }
}

/// Lightweight local TCP listener verifying production `nodes.test_latency` blocks loopback SSRF even on a live port.
private final class LoopbackTcpAcceptor: @unchecked Sendable {
    let port: UInt16
    private let listenFd: Int32
    private var running = true
    private let queue = DispatchQueue(label: "dev.flx.tests.wave10-tcp")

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

        let ok = withUnsafePointer(to: &addr) { ptr in
            ptr.withMemoryRebound(to: sockaddr.self, capacity: 1) {
                Darwin.bind(fd, $0, socklen_t(MemoryLayout<sockaddr_in>.size)) == 0
            }
        }
        guard ok, Darwin.listen(fd, 8) == 0 else {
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
            while let self, self.running {
                let c = Darwin.accept(self.listenFd, nil, nil)
                if c < 0 { break }
                Darwin.close(c)
            }
        }
    }

    func stop() {
        running = false
        Darwin.shutdown(listenFd, SHUT_RDWR)
        Darwin.close(listenFd)
    }
}
