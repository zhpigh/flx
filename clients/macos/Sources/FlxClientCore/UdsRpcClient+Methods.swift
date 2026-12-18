// SPDX-License-Identifier: Apache-2.0

import Foundation

@inline(never)
internal func _flxActorParams(
    _ extra: [String: JSONValue] = [:],
    actorKind: String = "human",
    actorId: String = "macos",
    trust: String? = nil,
    reason: String? = nil
) -> JSONValue {
    var payload = extra
    payload["actor_kind"] = .string(actorKind)
    payload["actor_id"] = .string(actorId)
    if let trust { payload["trust"] = .string(trust) }
    if let reason { payload["reason"] = .string(reason) }
    return .object(payload)
}

@inline(never)
internal func _flxCallActor(
    _ transport: any FlxRpcTransport,
    _ method: String,
    _ extra: [String: JSONValue] = [:],
    actorKind: String = "human",
    actorId: String = "macos",
    trust: String? = nil,
    reason: String? = nil,
    locale: String? = nil
) async -> ResponseEnvelope {
    await transport.call(
        method: method,
        params: _flxActorParams(extra, actorKind: actorKind, actorId: actorId, trust: trust, reason: reason),
        locale: locale
    )
}

@inline(never)
internal func _flxCall(
    _ transport: any FlxRpcTransport,
    _ method: String,
    _ params: JSONValue,
    locale: String? = nil
) async -> ResponseEnvelope {
    await transport.call(method: method, params: params, locale: locale)
}

@inline(never)
internal func _flxCallEmpty(
    _ transport: any FlxRpcTransport,
    _ method: String,
    locale: String? = nil
) async -> ResponseEnvelope {
    await transport.call(method: method, params: .object([:]), locale: locale)
}

@inline(never)
internal func _flxCallTrusted(
    _ transport: any FlxRpcTransport,
    _ method: String,
    _ extra: [String: JSONValue] = [:],
    actorKind: String = "human",
    actorId: String = "macos",
    reason: String? = nil,
    locale: String? = nil
) async -> ResponseEnvelope {
    await _flxCallActor(transport, method, extra, actorKind: actorKind, actorId: actorId, trust: "trusted_user", reason: reason, locale: locale)
}

/// Typed JSON-RPC 2.0 control-plane method wrappers matching `crates/flx-daemon/src/handlers*.rs`.
public extension FlxRpcTransport {
    @inline(__always)
    func status(locale: String? = nil) async -> ResponseEnvelope {
        await _flxCallEmpty(self, "status", locale: locale)
    }

    @inline(__always)
    func listNodes(locale: String? = nil) async -> ResponseEnvelope {
        await _flxCallEmpty(self, "nodes.list", locale: locale)
    }

    @inline(__always)
    func selectNode(
        outbound: String,
        actorKind: String = "human",
        actorId: String = "macos",
        reason: String = "macos node select",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await _flxCallActor(self, "node.select", ["outbound": .string(outbound)], actorKind: actorKind, actorId: actorId, reason: reason, locale: locale)
    }

    @inline(__always)
    func setMode(
        _ mode: RoutingMode,
        actorKind: String = "human",
        actorId: String = "macos",
        reason: String = "macos mode switch",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await _flxCallActor(self, "mode.set", ["mode": .string(mode.rawValue)], actorKind: actorKind, actorId: actorId, reason: reason, locale: locale)
    }

    @inline(__always)
    func confirmTransaction(
        txId: String,
        actorKind: String = "human",
        actorId: String = "macos",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await _flxCallActor(self, "tx.confirm", ["tx_id": .string(txId)], actorKind: actorKind, actorId: actorId, locale: locale)
    }

    @inline(__always)
    func rollback(
        snapshotId: String? = nil,
        actorKind: String = "human",
        actorId: String = "macos",
        reason: String = "macos rollback",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        var extra: [String: JSONValue] = [:]
        if let snapshotId { extra["snapshot_id"] = .string(snapshotId) }
        return await _flxCallActor(self, "rollback", extra, actorKind: actorKind, actorId: actorId, reason: reason, locale: locale)
    }

    @inline(__always)
    func diagnose(
        url: String,
        timeoutMs: UInt64 = 2000,
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await _flxCall(self, "diagnose", .object(["url": .string(url), "timeout_ms": .int(Int64(timeoutMs))]), locale: locale)
    }

    @inline(__always)
    func listLeases(locale: String? = nil) async -> ResponseEnvelope {
        await _flxCallEmpty(self, "lease.list", locale: locale)
    }

    @inline(__always)
    func humanPreempt(
        actorId: String = "macos-owner",
        reason: String = "human preempt from macOS app",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await _flxCall(self, "human.preempt", .object(["actor_id": .string(actorId), "reason": .string(reason)]), locale: locale)
    }

    @inline(__always)
    func listIsolatedProxies(locale: String? = nil) async -> ResponseEnvelope {
        await _flxCallEmpty(self, "isolated_proxy.list", locale: locale)
    }

    @inline(__always)
    func setPreferences(
        theme: ThemePreference? = nil,
        localePref: String? = nil,
        actorKind: String = "human",
        actorId: String = "macos",
        reason: String = "macos preferences update",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        var extra: [String: JSONValue] = [:]
        if let theme { extra["theme"] = .string(theme.rawValue) }
        if let localePref { extra["locale"] = .string(localePref) }
        return await _flxCallActor(self, "preferences.set", extra, actorKind: actorKind, actorId: actorId, reason: reason, locale: locale)
    }

    @inline(__always)
    func listAudit(locale: String? = nil) async -> ResponseEnvelope {
        await _flxCallEmpty(self, "audit.list", locale: locale)
    }

    // MARK: - Wave 5 & Wave 6 Control-Plane Methods

    @inline(__always)
    func importNodes(
        payload: String,
        actorKind: String = "human",
        actorId: String = "macos",
        reason: String = "macos paste import",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await _flxCallActor(self, "nodes.import", ["payload": .string(payload)], actorKind: actorKind, actorId: actorId, reason: reason, locale: locale)
    }

    @inline(__always)
    func createIsolatedProxy(
        outbound: String = "direct",
        ttlSecs: UInt64 = 120,
        actorKind: String = "ai",
        actorId: String = "macos-e2e",
        reason: String = "isolated proxy request",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await _flxCallActor(self, "isolated_proxy.create", ["outbound": .string(outbound), "ttl_secs": .int(Int64(ttlSecs))], actorKind: actorKind, actorId: actorId, reason: reason, locale: locale)
    }

    @inline(__always)
    func revokeIsolatedProxy(
        proxyId: String,
        actorKind: String = "human",
        actorId: String = "macos",
        reason: String = "revoke isolated proxy",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await _flxCallActor(self, "isolated_proxy.revoke", ["proxy_id": .string(proxyId)], actorKind: actorKind, actorId: actorId, reason: reason, locale: locale)
    }

    @inline(__always)
    func runHeal(
        target: String,
        timeoutMs: UInt64 = 1500,
        minThroughputKbps: UInt32 = 100,
        candidates: [JSONValue]? = nil,
        trust: String? = nil,
        actorKind: String = "human",
        actorId: String = "macos",
        reason: String = "macos one-click self-heal",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        var extra: [String: JSONValue] = [
            "target": .string(target),
            "timeout_ms": .int(Int64(timeoutMs)),
            "min_throughput_kbps": .int(Int64(minThroughputKbps))
        ]
        if let candidates { extra["candidates"] = .array(candidates) }
        return await _flxCallActor(self, "heal.run", extra, actorKind: actorKind, actorId: actorId, trust: trust, reason: reason, locale: locale)
    }

    @inline(__always)
    func meshStatus(locale: String? = nil) async -> ResponseEnvelope {
        await _flxCallEmpty(self, "mesh.status", locale: locale)
    }

    @inline(__always)
    func meshPeers(locale: String? = nil) async -> ResponseEnvelope {
        await _flxCallEmpty(self, "mesh.peers", locale: locale)
    }

    @inline(__always)
    func meshExpose(
        port: UInt16,
        allowedPeers: [String] = [],
        label: String = "mesh-service",
        allowHighRisk: Bool = false,
        trust: String? = nil,
        actorKind: String = "human",
        actorId: String = "macos",
        reason: String = "macos mesh port expose",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        let extra: [String: JSONValue] = [
            "port": .int(Int64(port)),
            "allowed_peers": .array(allowedPeers.map { .string($0) }),
            "label": .string(label),
            "allow_high_risk": .bool(allowHighRisk)
        ]
        return await _flxCallActor(self, "mesh.expose", extra, actorKind: actorKind, actorId: actorId, trust: trust, reason: reason, locale: locale)
    }

    @inline(__always)
    func sysproxyStatus(locale: String? = nil) async -> ResponseEnvelope {
        await _flxCallEmpty(self, "sysproxy.status", locale: locale)
    }
}
