// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 10A real-usability JSON-RPC 2.0 wrappers matching
/// `crates/flx-daemon/src/handlers_wave10.rs` and `contracts/rpc-contract-vectors.json`.
public extension FlxRpcTransport {
    func subFetch(
        url: String,
        group: String? = nil,
        timeoutSecs: UInt64 = 15,
        actorKind: String = "human",
        actorId: String = "macos",
        trust: String = "trusted_user",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        var payload: [String: JSONValue] = [
            "url": .string(url),
            "timeout_secs": .int(Int64(timeoutSecs)),
            "actor_kind": .string(actorKind),
            "actor_id": .string(actorId),
            "trust": .string(trust)
        ]
        if let group, !group.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            payload["group"] = .string(group)
        }
        return await call(method: "sub.fetch", params: .object(payload), locale: locale)
    }

    func testNodesLatency(
        names: [String]? = nil,
        timeoutMs: UInt64 = 2500,
        locale: String? = nil
    ) async -> ResponseEnvelope {
        var payload: [String: JSONValue] = [
            "timeout_ms": .int(Int64(timeoutMs))
        ]
        if let names {
            payload["names"] = .array(names.map { .string($0) })
        }
        return await call(method: "nodes.test_latency", params: .object(payload), locale: locale)
    }

    func removeNode(
        name: String,
        actorKind: String = "human",
        actorId: String = "macos",
        trust: String = "trusted_user",
        reason: String = "macos node remove",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await call(
            method: "nodes.remove",
            params: .object([
                "name": .string(name),
                "actor_kind": .string(actorKind),
                "actor_id": .string(actorId),
                "trust": .string(trust),
                "reason": .string(reason)
            ]),
            locale: locale
        )
    }

    func applySysProxy(
        enable: Bool,
        serviceName: String? = nil,
        actorKind: String = "human",
        actorId: String = "macos",
        trust: String = "trusted_user",
        reason: String = "macos master switch",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        var payload: [String: JSONValue] = [
            "enable": .bool(enable),
            "actor_kind": .string(actorKind),
            "actor_id": .string(actorId),
            "trust": .string(trust),
            "reason": .string(reason)
        ]
        if let serviceName, !serviceName.isEmpty {
            payload["service_name"] = .string(serviceName)
        }
        return await call(method: "sysproxy.apply", params: .object(payload), locale: locale)
    }

    func restoreSysProxy(
        actorKind: String = "human",
        actorId: String = "macos",
        trust: String = "trusted_user",
        reason: String = "macos quit restore",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await call(
            method: "sysproxy.restore",
            params: .object([
                "actor_kind": .string(actorKind),
                "actor_id": .string(actorId),
                "trust": .string(trust),
                "reason": .string(reason)
            ]),
            locale: locale
        )
    }

    func trafficStats(locale: String? = nil) async -> ResponseEnvelope {
        await call(method: "traffic.stats", params: .object([:]), locale: locale)
    }

    func listConnections(locale: String? = nil) async -> ResponseEnvelope {
        await call(method: "connections.list", params: .object([:]), locale: locale)
    }
}
