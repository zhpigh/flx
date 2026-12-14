// SPDX-License-Identifier: Apache-2.0

import Darwin
import Foundation
@testable import FlxClientCore

/// Real local POSIX `AF_UNIX` JSON-RPC 2.0 daemon fixture for E2E integration tests.
/// Speaks the exact `flx-daemon` wire protocol, capability token auth, 2PC pending_tx,
/// AI leases, isolated proxies, diagnose waterfall, and monotonic `state_version`.
final class TestUdsServer: @unchecked Sendable {
    let socketPath: String
    let tokenFilePath: String
    let validToken: String

    private var serverFd: Int32 = -1
    private var running: Bool = false
    internal let lock = NSLock()
    private let queue = DispatchQueue(label: "dev.flx.tests.uds-server", attributes: .concurrent)

    internal var stateVersion: UInt64 = 1
    internal var mode: RoutingMode = .rule
    internal var selectedOutbound: String = "jp-tokyo-01"
    internal var theme: ThemePreference = .system
    internal var locale: String = "system"
    internal var nodes: [OutboundNode] = [
        OutboundNode(name: "direct", protocolName: "direct", server: "", port: 0),
        OutboundNode(name: "jp-tokyo-01", protocolName: "vless", server: "198.51.100.10", port: 443),
        OutboundNode(name: "sg-edge-02", protocolName: "hysteria2", server: "198.51.100.20", port: 8443)
    ]
    internal var leases: [TempRuleLease] = []
    internal var proxies: [IsolatedProxyInfo] = []
    internal var pendingTx: PendingTransaction?
    internal var auditEntries: [AuditEntry] = []
    internal var nextSeq: UInt64 = 1
    internal var methodCounts: [String: Int] = [:]

    init() throws {
        let shortId = String(UUID().uuidString.prefix(8)).lowercased()
        self.socketPath = "/tmp/flx-t-\(shortId).sock"
        self.tokenFilePath = "/tmp/flx-t-\(shortId).token"
        self.validToken = "cap_\(UUID().uuidString.replacingOccurrences(of: "-", with: ""))"

        try writeRestrictedTokenFile(path: tokenFilePath, content: validToken)
        try startListening()
    }

    deinit {
        stop()
    }

    func callCount(for method: String) -> Int {
        lock.lock()
        defer { lock.unlock() }
        return methodCounts[method] ?? 0
    }

    func seedActiveAiGovernance() {
        lock.lock()
        defer { lock.unlock() }
        let futureMs = UInt64((Date().timeIntervalSince1970 + 180) * 1000)
        leases = [
            TempRuleLease(
                leaseId: "lease_ai_1",
                rule: TempRuleLease.RuleInfo(
                    id: "rule_ai_1",
                    expr: .object(["type": .string("domain_suffix"), "value": .string("example.org")]),
                    outbound: "jp-tokyo-01"
                ),
                actorId: "ai:codex",
                reason: "temporary debug",
                createdAtMs: futureMs - 180_000,
                expiresAtMs: futureMs
            )
        ]
        proxies = [
            IsolatedProxyInfo(
                proxyId: "proxy_ai_1",
                listenAddr: "127.0.0.1:10809",
                outbound: "jp-tokyo-01",
                actorId: "ai:codex",
                reason: "isolated scrape",
                expiresAtMs: futureMs
            )
        ]
        stateVersion += 1
    }

    func stop() {
        lock.lock()
        let fd = serverFd
        serverFd = -1
        running = false
        lock.unlock()

        if fd >= 0 {
            Darwin.shutdown(fd, SHUT_RDWR)
            Darwin.close(fd)
        }
        try? FileManager.default.removeItem(atPath: socketPath)
        try? FileManager.default.removeItem(atPath: tokenFilePath)
    }

    private func writeRestrictedTokenFile(path: String, content: String) throws {
        try content.write(toFile: path, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: path)
    }

    private func startListening() throws {
        try? FileManager.default.removeItem(atPath: socketPath)
        let fd = Darwin.socket(AF_UNIX, SOCK_STREAM, 0)
        guard fd >= 0 else {
            throw POSIXError(.ENOTSOCK)
        }

        var addr = sockaddr_un()
        addr.sun_family = sa_family_t(AF_UNIX)
        let bytes = Array(socketPath.utf8CString)
        withUnsafeMutableBytes(of: &addr.sun_path) { raw in
            raw.copyBytes(from: bytes.map { UInt8(bitPattern: $0) })
        }

        let bindOk = withUnsafePointer(to: &addr) { ptr in
            ptr.withMemoryRebound(to: sockaddr.self, capacity: 1) { sockPtr in
                Darwin.bind(fd, sockPtr, socklen_t(MemoryLayout<sockaddr_un>.size)) == 0
            }
        }
        guard bindOk, Darwin.listen(fd, 16) == 0 else {
            Darwin.close(fd)
            throw POSIXError(.EADDRINUSE)
        }
        try? FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: socketPath)

        lock.lock()
        serverFd = fd
        running = true
        lock.unlock()

        queue.async { [weak self] in
            self?.acceptLoop(listenFd: fd)
        }
    }

    private func acceptLoop(listenFd: Int32) {
        while true {
            let clientFd = Darwin.accept(listenFd, nil, nil)
            if clientFd < 0 {
                lock.lock()
                let stillRunning = running
                lock.unlock()
                if !stillRunning { break }
                continue
            }
            queue.async { [weak self] in
                self?.handleClient(fd: clientFd)
            }
        }
    }

    private func handleClient(fd: Int32) {
        defer { Darwin.close(fd) }
        var noSigPipe: Int32 = 1
        _ = Darwin.setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, &noSigPipe, socklen_t(MemoryLayout<Int32>.size))

        guard let line = readLine(fd: fd),
              let req = try? JSONDecoder().decode(RpcRequest.self, from: line) else {
            return
        }

        let env = dispatch(req)
        let resp = RpcResponse(jsonrpc: "2.0", id: req.id, result: env)
        if var encoded = try? JSONEncoder().encode(resp) {
            encoded.append(0x0A)
            encoded.withUnsafeBytes { raw in
                guard let base = raw.baseAddress else { return }
                var offset = 0
                while offset < encoded.count {
                    let n = Darwin.write(fd, base.advanced(by: offset), encoded.count - offset)
                    if n <= 0 { break }
                    offset += n
                }
            }
        }
    }

    private func readLine(fd: Int32) -> Data? {
        var data = Data()
        var buf = [UInt8](repeating: 0, count: 4096)
        while data.count < 1024 * 1024 {
            let n = Darwin.read(fd, &buf, buf.count)
            if n <= 0 { break }
            if let nl = buf[0..<n].firstIndex(of: 0x0A) {
                data.append(contentsOf: buf[0..<nl])
                return data
            }
            data.append(contentsOf: buf[0..<n])
        }
        return data.isEmpty ? nil : data
    }

    internal func makeStatusSnapshot() -> StatusSnapshot {
        StatusSnapshot(
            stateVersion: stateVersion,
            mode: mode,
            selectedOutbound: selectedOutbound,
            theme: theme,
            effectiveTheme: theme.resolve(systemAppearance: .light),
            locale: locale,
            activeLocale: locale == "system" ? "en" : locale,
            fakeIp: true,
            sniffing: true,
            killSwitch: true,
            nodeCount: nodes.count,
            activeLeases: leases.count,
            activeIsolatedProxies: proxies.count,
            pendingTx: pendingTx
        )
    }

    internal func appendAudit(
        stage: String,
        code: ResponseCode,
        actorId: String,
        reason: String,
        key: String,
        params: [String: String]
    ) {
        auditEntries.append(
            AuditEntry(
                seq: nextSeq,
                stateVersion: stateVersion,
                timestampMs: UInt64(Date().timeIntervalSince1970 * 1000),
                stage: stage,
                code: code,
                elapsedMs: 1,
                actorId: actorId,
                reason: reason,
                snapshotId: nil,
                before: nil,
                after: nil,
                messageKey: key,
                params: params
            )
        )
        nextSeq += 1
    }

    internal func envelope(
        ok: Bool = true,
        code: ResponseCode = .ok,
        stepId: String,
        facts: JSONValue = .object([:]),
        locale: String,
        messageKey: String,
        params: [String: String] = [:],
        message: String? = nil,
        nextAction: String? = nil,
        diagnostic: String? = nil
    ) -> ResponseEnvelope {
        ResponseEnvelope(
            ok: ok,
            code: code,
            stepId: stepId,
            retryable: false,
            facts: facts,
            activeLocale: locale,
            direction: .ltr,
            messageKey: messageKey,
            params: params,
            message: message ?? messageKey,
            nextAction: nextAction,
            diagnostic: diagnostic
        )
    }

    internal func encodeToJSON<T: Encodable>(_ value: T) -> JSONValue {
        guard let data = try? JSONEncoder().encode(value),
              let decoded = try? JSONDecoder().decode(JSONValue.self, from: data) else {
            return .null
        }
        return decoded
    }
}
