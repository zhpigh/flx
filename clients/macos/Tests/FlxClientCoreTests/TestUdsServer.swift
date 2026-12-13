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
    private let lock = NSLock()
    private let queue = DispatchQueue(label: "dev.flx.tests.uds-server", attributes: .concurrent)

    private var stateVersion: UInt64 = 1
    private var mode: RoutingMode = .rule
    private var selectedOutbound: String = "jp-tokyo-01"
    private var theme: ThemePreference = .system
    private var locale: String = "system"
    private var nodes: [OutboundNode] = [
        OutboundNode(name: "direct", protocolName: "direct", server: "", port: 0),
        OutboundNode(name: "jp-tokyo-01", protocolName: "vless", server: "198.51.100.10", port: 443),
        OutboundNode(name: "sg-edge-02", protocolName: "hysteria2", server: "198.51.100.20", port: 8443)
    ]
    private var leases: [TempRuleLease] = []
    private var proxies: [IsolatedProxyInfo] = []
    private var pendingTx: PendingTransaction?
    private var auditEntries: [AuditEntry] = []
    private var nextSeq: UInt64 = 1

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

    private func dispatch(_ req: RpcRequest) -> ResponseEnvelope {
        let reqLocale = req.locale ?? "en"
        guard req.token == validToken else {
            return ResponseEnvelope(
                ok: false,
                code: .unauthorized,
                stepId: "auth",
                retryable: false,
                facts: .object([:]),
                activeLocale: reqLocale,
                direction: .ltr,
                messageKey: "err.unauthorized",
                params: [:],
                message: "Access denied because the capability token is missing or invalid.",
                nextAction: "Check your capability token file permissions and retry.",
                diagnostic: "invalid or expired capability token"
            )
        }

        lock.lock()
        defer { lock.unlock() }

        switch req.method {
        case "status":
            return okEnvelope(
                stepId: "status",
                facts: encodeToJSON(makeStatusSnapshot()),
                locale: reqLocale,
                messageKey: "status.running",
                params: ["mode": mode.rawValue, "outbound": selectedOutbound],
                message: "Control plane is running in \(mode.rawValue) mode via \(selectedOutbound)."
            )

        case "nodes.list":
            return okEnvelope(
                stepId: "nodes.list",
                facts: .object(["state_version": .int(Int64(stateVersion)), "nodes": encodeToJSON(nodes)]),
                locale: reqLocale,
                messageKey: "status.connected",
                params: ["version": "\(stateVersion)"],
                message: "Connected to control plane at version \(stateVersion)."
            )

        case "node.select":
            let outbound = req.params["outbound"]?.stringValue ?? ""
            guard nodes.contains(where: { $0.name == outbound }) else {
                return errEnvelope(code: .notFound, stepId: "node.select", locale: reqLocale, messageKey: "err.not_found")
            }
            selectedOutbound = outbound
            stateVersion += 1
            appendAudit(stage: "node.select", code: .ok, actorId: "human:macos", reason: "node select", key: "audit.node_selected", params: ["outbound": outbound])
            return okEnvelope(
                stepId: "node.select",
                facts: .object(["state_version": .int(Int64(stateVersion)), "committed": .bool(true)]),
                locale: reqLocale,
                messageKey: "audit.node_selected",
                params: ["outbound": outbound],
                message: "Selected primary outbound \(outbound)."
            )

        case "mode.set":
            let rawMode = req.params["mode"]?.stringValue ?? ""
            guard let nextMode = RoutingMode(rawValue: rawMode) else {
                return errEnvelope(code: .invalidArgument, stepId: "mode.set", locale: reqLocale, messageKey: "err.invalid_argument")
            }
            let actorKind = req.params["actor_kind"]?.stringValue ?? "human"
            if actorKind == "ai" {
                let tx = PendingTransaction(
                    txId: "tx_\(stateVersion + 1)",
                    snapshotId: "snap_\(stateVersion)",
                    actorId: "ai:\(req.params["actor_id"]?.stringValue ?? "agent")",
                    reason: req.params["reason"]?.stringValue ?? "ai mode switch",
                    deadlineMs: 10_000,
                    proposedMode: nextMode,
                    proposedOutbound: selectedOutbound
                )
                pendingTx = tx
                stateVersion += 1
                return ResponseEnvelope(
                    ok: true,
                    code: .approvalRequired,
                    stepId: "mode.set",
                    retryable: false,
                    facts: .object([
                        "state_version": .int(Int64(stateVersion)),
                        "committed": .bool(false),
                        "pending_tx": encodeToJSON(tx)
                    ]),
                    activeLocale: reqLocale,
                    direction: .ltr,
                    messageKey: "err.approval_required",
                    params: ["tx_id": tx.txId, "deadline_ms": "\(tx.deadlineMs)"],
                    message: "Change \(tx.txId) requires confirmation within \(tx.deadlineMs) ms.",
                    nextAction: "Verify connectivity and confirm transaction \(tx.txId).",
                    diagnostic: nil
                )
            }
            mode = nextMode
            stateVersion += 1
            appendAudit(stage: "mode.set", code: .ok, actorId: "human:macos", reason: "mode switch", key: "audit.mode_switch_confirmed", params: ["tx_id": "human_direct", "mode": nextMode.rawValue])
            return okEnvelope(
                stepId: "mode.set",
                facts: .object(["state_version": .int(Int64(stateVersion)), "committed": .bool(true)]),
                locale: reqLocale,
                messageKey: "audit.mode_switch_confirmed",
                params: ["tx_id": "human_direct", "mode": nextMode.rawValue],
                message: "Confirmed mode \(nextMode.rawValue)."
            )

        case "tx.confirm":
            let txId = req.params["tx_id"]?.stringValue ?? ""
            guard let tx = pendingTx, tx.txId == txId else {
                return errEnvelope(code: .notFound, stepId: "tx.confirm", locale: reqLocale, messageKey: "err.not_found")
            }
            mode = tx.proposedMode
            selectedOutbound = tx.proposedOutbound
            pendingTx = nil
            stateVersion += 1
            appendAudit(stage: "tx.confirm", code: .ok, actorId: "human:macos", reason: "confirm", key: "audit.mode_switch_confirmed", params: ["tx_id": txId, "mode": mode.rawValue])
            return okEnvelope(
                stepId: "tx.confirm",
                facts: .object(["state_version": .int(Int64(stateVersion)), "tx_id": .string(txId), "mode": .string(mode.rawValue), "selected_outbound": .string(selectedOutbound)]),
                locale: reqLocale,
                messageKey: "audit.mode_switch_confirmed",
                params: ["tx_id": txId, "mode": mode.rawValue],
                message: "Confirmed transaction \(txId); routing mode is now \(mode.rawValue)."
            )

        case "rollback":
            let snapId = req.params["snapshot_id"]?.stringValue ?? pendingTx?.snapshotId ?? "snap_0"
            pendingTx = nil
            mode = .rule
            stateVersion += 1
            appendAudit(stage: "rollback", code: .rollbackTriggered, actorId: "human:macos", reason: "rollback", key: "audit.manual_rollback", params: ["snapshot_id": snapId])
            return ResponseEnvelope(
                ok: true,
                code: .rollbackTriggered,
                stepId: "rollback",
                retryable: false,
                facts: .object(["state_version": .int(Int64(stateVersion)), "snapshot_id": .string(snapId), "mode": .string(mode.rawValue), "selected_outbound": .string(selectedOutbound)]),
                activeLocale: reqLocale,
                direction: .ltr,
                messageKey: "audit.manual_rollback",
                params: ["snapshot_id": snapId],
                message: "Rolled back configuration to snapshot \(snapId).",
                nextAction: nil,
                diagnostic: nil
            )

        case "diagnose":
            let url = req.params["url"]?.stringValue ?? "https://api.anthropic.com"
            let report = DiagnoseReport(
                url: url,
                host: "api.anthropic.com",
                port: 443,
                fakeIp: "198.18.0.12",
                matchedRule: "rule.ai_api",
                selectedOutbound: selectedOutbound,
                outboundProtocol: "vless",
                outcome: "HEALTHY",
                probeOk: true,
                latencyMs: 36,
                steps: [
                    DiagnoseStep(stepId: "fake_ip_map", ok: true, detail: LocalizedTriplet(key: "diag.fake_ip_map", params: ["host": "api.anthropic.com", "fake_ip": "198.18.0.12"], localized: "Mapped domain api.anthropic.com to Fake-IP 198.18.0.12.")),
                    DiagnoseStep(stepId: "rule_match", ok: true, detail: LocalizedTriplet(key: "diag.rule_match", params: ["rule": "rule.ai_api", "outbound": selectedOutbound], localized: "Matched rule rule.ai_api directing traffic to \(selectedOutbound).")),
                    DiagnoseStep(stepId: "outbound_select", ok: true, detail: LocalizedTriplet(key: "diag.outbound_select", params: ["outbound": selectedOutbound, "protocol": "vless"], localized: "Selected outbound \(selectedOutbound) (vless).")),
                    DiagnoseStep(stepId: "tcp_probe", ok: true, detail: LocalizedTriplet(key: "diag.tcp_probe_ok", params: ["target": "api.anthropic.com:443", "latency_ms": "36"], localized: "Reached api.anthropic.com:443 in 36 ms."))
                ],
                advice: LocalizedTriplet(key: "diag.advice.direct_ok", params: ["outbound": selectedOutbound], localized: "Connection is healthy through \(selectedOutbound)."),
                diagnostic: nil
            )
            return okEnvelope(
                stepId: "diagnose",
                facts: encodeToJSON(report),
                locale: reqLocale,
                messageKey: report.advice.key,
                params: report.advice.params,
                message: report.advice.localized
            )

        case "lease.list":
            return okEnvelope(
                stepId: "lease.list",
                facts: .object(["state_version": .int(Int64(stateVersion)), "leases": encodeToJSON(leases)]),
                locale: reqLocale,
                messageKey: "status.connected",
                params: ["version": "\(stateVersion)"],
                message: "Connected to control plane at version \(stateVersion)."
            )

        case "isolated_proxy.list":
            return okEnvelope(
                stepId: "isolated_proxy.list",
                facts: .object(["state_version": .int(Int64(stateVersion)), "proxies": encodeToJSON(proxies)]),
                locale: reqLocale,
                messageKey: "status.connected",
                params: ["version": "\(stateVersion)"],
                message: "Connected to control plane at version \(stateVersion)."
            )

        case "human.preempt":
            let count = leases.count + proxies.count
            leases.removeAll()
            proxies.removeAll()
            pendingTx = nil
            stateVersion += 1
            appendAudit(stage: "human_preemption", code: .ok, actorId: "human:owner", reason: "preempt", key: "audit.human_preemption", params: ["count": "\(count)"])
            return okEnvelope(
                stepId: "human.preempt",
                facts: .object(["state_version": .int(Int64(stateVersion)), "preempted": .int(Int64(count))]),
                locale: reqLocale,
                messageKey: "audit.human_preemption",
                params: ["count": "\(count)"],
                message: "Human operator preempted \(count) active agent leases."
            )

        case "preferences.set":
            if let t = req.params["theme"]?.stringValue, let parsed = ThemePreference(rawValue: t) {
                theme = parsed
            }
            if let l = req.params["locale"]?.stringValue {
                locale = l
            }
            stateVersion += 1
            appendAudit(stage: "preferences.set", code: .ok, actorId: "human:macos", reason: "prefs", key: "audit.preferences_updated", params: ["theme": theme.rawValue, "locale": locale])
            return okEnvelope(
                stepId: "preferences.set",
                facts: encodeToJSON(makeStatusSnapshot()),
                locale: reqLocale,
                messageKey: "audit.preferences_updated",
                params: ["theme": theme.rawValue, "locale": locale],
                message: "Updated preferences: theme=\(theme.rawValue), locale=\(locale)."
            )

        case "audit.list":
            return okEnvelope(
                stepId: "audit.list",
                facts: .object(["state_version": .int(Int64(stateVersion)), "entries": encodeToJSON(auditEntries)]),
                locale: reqLocale,
                messageKey: "status.connected",
                params: ["version": "\(stateVersion)"],
                message: "Connected to control plane at version \(stateVersion)."
            )

        default:
            return errEnvelope(code: .notFound, stepId: "rpc.dispatch", locale: reqLocale, messageKey: "err.not_found")
        }
    }

    private func makeStatusSnapshot() -> StatusSnapshot {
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

    private func appendAudit(stage: String, code: ResponseCode, actorId: String, reason: String, key: String, params: [String: String]) {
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

    private func okEnvelope(stepId: String, facts: JSONValue, locale: String, messageKey: String, params: [String: String], message: String) -> ResponseEnvelope {
        ResponseEnvelope(
            ok: true,
            code: .ok,
            stepId: stepId,
            retryable: false,
            facts: facts,
            activeLocale: locale,
            direction: .ltr,
            messageKey: messageKey,
            params: params,
            message: message,
            nextAction: nil,
            diagnostic: nil
        )
    }

    private func errEnvelope(code: ResponseCode, stepId: String, locale: String, messageKey: String) -> ResponseEnvelope {
        ResponseEnvelope(
            ok: false,
            code: code,
            stepId: stepId,
            retryable: false,
            facts: .object([:]),
            activeLocale: locale,
            direction: .ltr,
            messageKey: messageKey,
            params: [:],
            message: messageKey,
            nextAction: nil,
            diagnostic: nil
        )
    }

    private func encodeToJSON<T: Encodable>(_ value: T) -> JSONValue {
        guard let data = try? JSONEncoder().encode(value),
              let decoded = try? JSONDecoder().decode(JSONValue.self, from: data) else {
            return .null
        }
        return decoded
    }
}
