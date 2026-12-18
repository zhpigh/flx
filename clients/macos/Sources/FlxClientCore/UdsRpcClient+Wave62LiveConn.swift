// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Strict parameter builders matching `crates/flx-daemon/src/conn_tracker/rpc_parse.rs` (`deny_unknown` + `trim`).
/// Guarantees zero unknown fields and omits empty/blank optional strings so daemon never rejects valid UI calls.
public enum Wave62RpcParams {
    public static let minListLimit = 1
    public static let maxListLimit = 512
    public static let minProbeTimeoutMs: UInt64 = 100
    public static let maxProbeTimeoutMs: UInt64 = 10_000

    private static func cleanOpt(_ raw: String?) -> String? {
        guard let raw else { return nil }
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? nil : trimmed
    }

    public static func connList(
        state: LiveConnStateFilter = .active,
        outbound: String? = nil,
        circleId: String? = nil,
        ruleType: String? = nil,
        query: String? = nil,
        limit: Int? = nil
    ) -> JSONValue {
        var obj: [String: JSONValue] = ["state": .string(state.rawValue)]
        if let v = cleanOpt(outbound) { obj["outbound"] = .string(v) }
        if let v = cleanOpt(circleId) { obj["circle_id"] = .string(v) }
        if let v = cleanOpt(ruleType) { obj["rule_type"] = .string(v) }
        if let v = cleanOpt(query) { obj["query"] = .string(v) }
        if let limit {
            let clamped = min(maxListLimit, max(minListLimit, limit))
            obj["limit"] = .int(Int64(clamped))
        }
        return .object(obj)
    }

    public static func connClose(
        id: String,
        reason: String? = nil,
        actorKind: String = "human",
        actorId: String = "macos",
        trust: String = "trusted_user"
    ) -> JSONValue {
        let cleanId = id.trimmingCharacters(in: .whitespacesAndNewlines)
        return _flxActorParams(
            ["id": .string(cleanId)],
            actorKind: actorKind,
            actorId: actorId,
            trust: trust,
            reason: cleanOpt(reason)
        )
    }

    public static func connCloseAll(
        outbound: String? = nil,
        circleId: String? = nil,
        ruleType: String? = nil,
        reason: String? = nil,
        actorKind: String = "human",
        actorId: String = "macos",
        trust: String = "trusted_user"
    ) -> JSONValue {
        var extra: [String: JSONValue] = [:]
        if let v = cleanOpt(outbound) { extra["outbound"] = .string(v) }
        if let v = cleanOpt(circleId) { extra["circle_id"] = .string(v) }
        if let v = cleanOpt(ruleType) { extra["rule_type"] = .string(v) }
        return _flxActorParams(
            extra,
            actorKind: actorKind,
            actorId: actorId,
            trust: trust,
            reason: cleanOpt(reason)
        )
    }

    public static func connStats() -> JSONValue {
        .object([:])
    }

    public static func networkRoam(
        reason: NetworkRoamReason = .manual,
        circleId: String? = nil,
        closeStaleConns: Bool = true,
        probeTimeoutMs: UInt64? = nil,
        actorKind: String = "human",
        actorId: String = "macos",
        trust: String = "trusted_user"
    ) -> JSONValue {
        var extra: [String: JSONValue] = [
            "close_stale_conns": .bool(closeStaleConns)
        ]
        if let v = cleanOpt(circleId) { extra["circle_id"] = .string(v) }
        if let probeTimeoutMs {
            let clamped = min(maxProbeTimeoutMs, max(minProbeTimeoutMs, probeTimeoutMs))
            extra["probe_timeout_ms"] = .int(Int64(clamped))
        }
        return _flxActorParams(
            extra,
            actorKind: actorKind,
            actorId: actorId,
            trust: trust,
            reason: reason.rawValue
        )
    }

    public static func networkRoamStatus() -> JSONValue {
        .object([:])
    }
}

/// Wave 60/62 `conn.*` & `network.roam*` JSON-RPC 2.0 wrappers on `FlxRpcTransport`.
public extension FlxRpcTransport {
    func connList(
        state: LiveConnStateFilter = .active,
        outbound: String? = nil,
        circleId: String? = nil,
        ruleType: String? = nil,
        query: String? = nil,
        limit: Int? = 200,
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await call(
            method: "conn.list",
            params: Wave62RpcParams.connList(
                state: state,
                outbound: outbound,
                circleId: circleId,
                ruleType: ruleType,
                query: query,
                limit: limit
            ),
            locale: locale
        )
    }

    func connClose(
        id: String,
        reason: String? = nil,
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await call(
            method: "conn.close",
            params: Wave62RpcParams.connClose(id: id, reason: reason),
            locale: locale
        )
    }

    func connCloseAll(
        outbound: String? = nil,
        circleId: String? = nil,
        ruleType: String? = nil,
        reason: String? = nil,
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await call(
            method: "conn.close_all",
            params: Wave62RpcParams.connCloseAll(
                outbound: outbound,
                circleId: circleId,
                ruleType: ruleType,
                reason: reason
            ),
            locale: locale
        )
    }

    func connStats(locale: String? = nil) async -> ResponseEnvelope {
        await call(method: "conn.stats", params: Wave62RpcParams.connStats(), locale: locale)
    }

    func networkRoam(
        reason: NetworkRoamReason = .manual,
        circleId: String? = nil,
        closeStaleConns: Bool = true,
        probeTimeoutMs: UInt64? = nil,
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await call(
            method: "network.roam",
            params: Wave62RpcParams.networkRoam(
                reason: reason,
                circleId: circleId,
                closeStaleConns: closeStaleConns,
                probeTimeoutMs: probeTimeoutMs
            ),
            locale: locale
        )
    }

    func networkRoamStatus(locale: String? = nil) async -> ResponseEnvelope {
        await call(
            method: "network.roam_status",
            params: Wave62RpcParams.networkRoamStatus(),
            locale: locale
        )
    }
}
