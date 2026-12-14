// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Typed JSON-RPC 2.0 control-plane method wrappers matching `crates/flx-daemon/src/handlers*.rs`.
public extension FlxRpcTransport {
    func status(locale: String? = nil) async -> ResponseEnvelope {
        await call(method: "status", params: .object([:]), locale: locale)
    }

    func listNodes(locale: String? = nil) async -> ResponseEnvelope {
        await call(method: "nodes.list", params: .object([:]), locale: locale)
    }

    func selectNode(
        outbound: String,
        actorKind: String = "human",
        actorId: String = "macos",
        reason: String = "macos node select",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await call(
            method: "node.select",
            params: .object([
                "outbound": .string(outbound),
                "actor_kind": .string(actorKind),
                "actor_id": .string(actorId),
                "reason": .string(reason)
            ]),
            locale: locale
        )
    }

    func setMode(
        _ mode: RoutingMode,
        actorKind: String = "human",
        actorId: String = "macos",
        reason: String = "macos mode switch",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await call(
            method: "mode.set",
            params: .object([
                "mode": .string(mode.rawValue),
                "actor_kind": .string(actorKind),
                "actor_id": .string(actorId),
                "reason": .string(reason)
            ]),
            locale: locale
        )
    }

    func confirmTransaction(
        txId: String,
        actorKind: String = "human",
        actorId: String = "macos",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await call(
            method: "tx.confirm",
            params: .object([
                "tx_id": .string(txId),
                "actor_kind": .string(actorKind),
                "actor_id": .string(actorId)
            ]),
            locale: locale
        )
    }

    func rollback(
        snapshotId: String? = nil,
        actorKind: String = "human",
        actorId: String = "macos",
        reason: String = "macos rollback",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        var payload: [String: JSONValue] = [
            "actor_kind": .string(actorKind),
            "actor_id": .string(actorId),
            "reason": .string(reason)
        ]
        if let snapshotId {
            payload["snapshot_id"] = .string(snapshotId)
        }
        return await call(method: "rollback", params: .object(payload), locale: locale)
    }

    func diagnose(
        url: String,
        timeoutMs: UInt64 = 2000,
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await call(
            method: "diagnose",
            params: .object([
                "url": .string(url),
                "timeout_ms": .int(Int64(timeoutMs))
            ]),
            locale: locale
        )
    }

    func listLeases(locale: String? = nil) async -> ResponseEnvelope {
        await call(method: "lease.list", params: .object([:]), locale: locale)
    }

    func humanPreempt(
        actorId: String = "macos-owner",
        reason: String = "human preempt from macOS app",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await call(
            method: "human.preempt",
            params: .object([
                "actor_id": .string(actorId),
                "reason": .string(reason)
            ]),
            locale: locale
        )
    }

    func listIsolatedProxies(locale: String? = nil) async -> ResponseEnvelope {
        await call(method: "isolated_proxy.list", params: .object([:]), locale: locale)
    }

    func setPreferences(
        theme: ThemePreference? = nil,
        localePref: String? = nil,
        actorKind: String = "human",
        actorId: String = "macos",
        reason: String = "macos preferences update",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        var payload: [String: JSONValue] = [
            "actor_kind": .string(actorKind),
            "actor_id": .string(actorId),
            "reason": .string(reason)
        ]
        if let theme {
            payload["theme"] = .string(theme.rawValue)
        }
        if let localePref {
            payload["locale"] = .string(localePref)
        }
        return await call(method: "preferences.set", params: .object(payload), locale: locale)
    }

    func listAudit(locale: String? = nil) async -> ResponseEnvelope {
        await call(method: "audit.list", params: .object([:]), locale: locale)
    }

    // MARK: - Wave 5 & Wave 6 Control-Plane Methods

    func importNodes(
        payload: String,
        actorKind: String = "human",
        actorId: String = "macos",
        reason: String = "macos paste import",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await call(
            method: "nodes.import",
            params: .object([
                "payload": .string(payload),
                "actor_kind": .string(actorKind),
                "actor_id": .string(actorId),
                "reason": .string(reason)
            ]),
            locale: locale
        )
    }

    func createIsolatedProxy(
        outbound: String = "direct",
        ttlSecs: UInt64 = 120,
        actorKind: String = "ai",
        actorId: String = "macos-e2e",
        reason: String = "isolated proxy request",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await call(
            method: "isolated_proxy.create",
            params: .object([
                "outbound": .string(outbound),
                "ttl_secs": .int(Int64(ttlSecs)),
                "actor_kind": .string(actorKind),
                "actor_id": .string(actorId),
                "reason": .string(reason)
            ]),
            locale: locale
        )
    }

    func revokeIsolatedProxy(
        proxyId: String,
        actorKind: String = "human",
        actorId: String = "macos",
        reason: String = "revoke isolated proxy",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await call(
            method: "isolated_proxy.revoke",
            params: .object([
                "proxy_id": .string(proxyId),
                "actor_kind": .string(actorKind),
                "actor_id": .string(actorId),
                "reason": .string(reason)
            ]),
            locale: locale
        )
    }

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
        var payload: [String: JSONValue] = [
            "target": .string(target),
            "timeout_ms": .int(Int64(timeoutMs)),
            "min_throughput_kbps": .int(Int64(minThroughputKbps)),
            "actor_kind": .string(actorKind),
            "actor_id": .string(actorId),
            "reason": .string(reason)
        ]
        if let candidates {
            payload["candidates"] = .array(candidates)
        }
        if let trust {
            payload["trust"] = .string(trust)
        }
        return await call(method: "heal.run", params: .object(payload), locale: locale)
    }

    func meshStatus(locale: String? = nil) async -> ResponseEnvelope {
        await call(method: "mesh.status", params: .object([:]), locale: locale)
    }

    func meshPeers(locale: String? = nil) async -> ResponseEnvelope {
        await call(method: "mesh.peers", params: .object([:]), locale: locale)
    }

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
        var payload: [String: JSONValue] = [
            "port": .int(Int64(port)),
            "allowed_peers": .array(allowedPeers.map { .string($0) }),
            "label": .string(label),
            "allow_high_risk": .bool(allowHighRisk),
            "actor_kind": .string(actorKind),
            "actor_id": .string(actorId),
            "reason": .string(reason)
        ]
        if let trust {
            payload["trust"] = .string(trust)
        }
        return await call(method: "mesh.expose", params: .object(payload), locale: locale)
    }

    func sysproxyStatus(locale: String? = nil) async -> ResponseEnvelope {
        await call(method: "sysproxy.status", params: .object([:]), locale: locale)
    }
}
