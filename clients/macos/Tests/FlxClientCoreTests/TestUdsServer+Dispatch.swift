// SPDX-License-Identifier: Apache-2.0

import Foundation
@testable import FlxClientCore

extension TestUdsServer {
    internal func dispatch(_ req: RpcRequest) -> ResponseEnvelope {
        let reqLocale = req.locale ?? "en"
        guard req.token == validToken else {
            return envelope(
                ok: false,
                code: .unauthorized,
                stepId: "auth",
                locale: reqLocale,
                messageKey: "err.unauthorized",
                message: "Access denied because the capability token is missing or invalid.",
                nextAction: "Check your capability token file permissions and retry.",
                diagnostic: "invalid or expired capability token"
            )
        }

        lock.lock()
        defer { lock.unlock() }
        methodCounts[req.method, default: 0] += 1

        switch req.method {
        case "status":
            return envelope(
                stepId: "status",
                facts: encodeToJSON(makeStatusSnapshot()),
                locale: reqLocale,
                messageKey: "status.running",
                params: ["mode": mode.rawValue, "outbound": selectedOutbound],
                message: "Control plane is running in \(mode.rawValue) mode via \(selectedOutbound)."
            )

        case "nodes.list":
            return versionedListEnvelope(stepId: "nodes.list", key: "nodes", payload: nodes, locale: reqLocale)

        case "lease.list":
            return versionedListEnvelope(stepId: "lease.list", key: "leases", payload: leases, locale: reqLocale)

        case "isolated_proxy.list":
            return versionedListEnvelope(stepId: "isolated_proxy.list", key: "proxies", payload: proxies, locale: reqLocale)

        case "audit.list":
            return versionedListEnvelope(stepId: "audit.list", key: "entries", payload: auditEntries, locale: reqLocale)

        case "node.select":
            let outbound = req.params["outbound"]?.stringValue ?? ""
            guard nodes.contains(where: { $0.name == outbound }) else {
                return envelope(ok: false, code: .notFound, stepId: "node.select", locale: reqLocale, messageKey: "err.not_found")
            }
            selectedOutbound = outbound
            stateVersion += 1
            appendAudit(stage: "node.select", code: .ok, actorId: "human:macos", reason: "node select", key: "audit.node_selected", params: ["outbound": outbound])
            return envelope(
                stepId: "node.select",
                facts: .object(["state_version": .int(Int64(stateVersion)), "committed": .bool(true)]),
                locale: reqLocale,
                messageKey: "audit.node_selected",
                params: ["outbound": outbound],
                message: "Selected primary outbound \(outbound)."
            )

        case "mode.set":
            return handleModeSet(req, locale: reqLocale)

        case "tx.confirm":
            let txId = req.params["tx_id"]?.stringValue ?? ""
            guard let tx = pendingTx, tx.txId == txId else {
                return envelope(ok: false, code: .notFound, stepId: "tx.confirm", locale: reqLocale, messageKey: "err.not_found")
            }
            mode = tx.proposedMode
            selectedOutbound = tx.proposedOutbound
            pendingTx = nil
            stateVersion += 1
            appendAudit(stage: "tx.confirm", code: .ok, actorId: "human:macos", reason: "confirm", key: "audit.mode_switch_confirmed", params: ["tx_id": txId, "mode": mode.rawValue])
            return envelope(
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
            return envelope(
                code: .rollbackTriggered,
                stepId: "rollback",
                facts: .object(["state_version": .int(Int64(stateVersion)), "snapshot_id": .string(snapId), "mode": .string(mode.rawValue), "selected_outbound": .string(selectedOutbound)]),
                locale: reqLocale,
                messageKey: "audit.manual_rollback",
                params: ["snapshot_id": snapId],
                message: "Rolled back configuration to snapshot \(snapId)."
            )

        case "diagnose":
            return handleDiagnose(req, locale: reqLocale)

        case "human.preempt":
            let count = leases.count + proxies.count
            leases.removeAll()
            proxies.removeAll()
            pendingTx = nil
            stateVersion += 1
            appendAudit(stage: "human_preemption", code: .ok, actorId: "human:owner", reason: "preempt", key: "audit.human_preemption", params: ["count": "\(count)"])
            return envelope(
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
            return envelope(
                stepId: "preferences.set",
                facts: encodeToJSON(makeStatusSnapshot()),
                locale: reqLocale,
                messageKey: "audit.preferences_updated",
                params: ["theme": theme.rawValue, "locale": locale],
                message: "Updated preferences: theme=\(theme.rawValue), locale=\(locale)."
            )

        default:
            return envelope(ok: false, code: .notFound, stepId: "rpc.dispatch", locale: reqLocale, messageKey: "err.not_found")
        }
    }

    private func versionedListEnvelope<T: Encodable>(
        stepId: String,
        key: String,
        payload: T,
        locale: String
    ) -> ResponseEnvelope {
        envelope(
            stepId: stepId,
            facts: .object(["state_version": .int(Int64(stateVersion)), key: encodeToJSON(payload)]),
            locale: locale,
            messageKey: "status.connected",
            params: ["version": "\(stateVersion)"],
            message: "Connected to control plane at version \(stateVersion)."
        )
    }

    private func handleModeSet(_ req: RpcRequest, locale: String) -> ResponseEnvelope {
        let rawMode = req.params["mode"]?.stringValue ?? ""
        guard let nextMode = RoutingMode(rawValue: rawMode) else {
            return envelope(ok: false, code: .invalidArgument, stepId: "mode.set", locale: locale, messageKey: "err.invalid_argument")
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
            return envelope(
                code: .approvalRequired,
                stepId: "mode.set",
                facts: .object([
                    "state_version": .int(Int64(stateVersion)),
                    "committed": .bool(false),
                    "pending_tx": encodeToJSON(tx)
                ]),
                locale: locale,
                messageKey: "err.approval_required",
                params: ["tx_id": tx.txId, "deadline_ms": "\(tx.deadlineMs)"],
                message: "Change \(tx.txId) requires confirmation within \(tx.deadlineMs) ms.",
                nextAction: "Verify connectivity and confirm transaction \(tx.txId)."
            )
        }
        mode = nextMode
        stateVersion += 1
        appendAudit(stage: "mode.set", code: .ok, actorId: "human:macos", reason: "mode switch", key: "audit.mode_switch_confirmed", params: ["tx_id": "human_direct", "mode": nextMode.rawValue])
        return envelope(
            stepId: "mode.set",
            facts: .object(["state_version": .int(Int64(stateVersion)), "committed": .bool(true)]),
            locale: locale,
            messageKey: "audit.mode_switch_confirmed",
            params: ["tx_id": "human_direct", "mode": nextMode.rawValue],
            message: "Confirmed mode \(nextMode.rawValue)."
        )
    }

    private func handleDiagnose(_ req: RpcRequest, locale: String) -> ResponseEnvelope {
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
        return envelope(
            stepId: "diagnose",
            facts: encodeToJSON(report),
            locale: locale,
            messageKey: report.advice.key,
            params: report.advice.params,
            message: report.advice.localized
        )
    }
}
