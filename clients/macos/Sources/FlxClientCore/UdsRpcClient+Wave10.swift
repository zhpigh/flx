// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 10A real-usability JSON-RPC 2.0 wrappers matching
/// `crates/flx-daemon/src/handlers_wave10.rs` and `contracts/rpc-contract-vectors.json`.
public extension FlxRpcTransport {
    @inline(__always)
    func subFetch(
        url: String,
        group: String? = nil,
        timeoutSecs: UInt64 = 15,
        actorKind: String = "human",
        actorId: String = "macos",
        trust: String = "trusted_user",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        var extra: [String: JSONValue] = ["url": .string(url), "timeout_secs": .int(Int64(timeoutSecs))]
        if let group, !group.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { extra["group"] = .string(group) }
        return await _flxCallActor(self, "sub.fetch", extra, actorKind: actorKind, actorId: actorId, trust: trust, locale: locale)
    }

    @inline(__always)
    func testNodesLatency(
        names: [String]? = nil,
        timeoutMs: UInt64 = 2500,
        locale: String? = nil
    ) async -> ResponseEnvelope {
        var payload: [String: JSONValue] = ["timeout_ms": .int(Int64(timeoutMs))]
        if let names { payload["names"] = .array(names.map { .string($0) }) }
        return await _flxCall(self, "nodes.test_latency", .object(payload), locale: locale)
    }

    @inline(__always)
    func removeNode(
        name: String,
        actorKind: String = "human",
        actorId: String = "macos",
        trust: String = "trusted_user",
        reason: String = "macos node remove",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await _flxCallActor(self, "nodes.remove", ["name": .string(name)], actorKind: actorKind, actorId: actorId, trust: trust, reason: reason, locale: locale)
    }

    @inline(__always)
    func applySysProxy(
        enable: Bool,
        serviceName: String? = nil,
        actorKind: String = "human",
        actorId: String = "macos",
        trust: String = "trusted_user",
        reason: String = "macos master switch",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        var extra: [String: JSONValue] = ["enable": .bool(enable)]
        if let serviceName, !serviceName.isEmpty { extra["service_name"] = .string(serviceName) }
        return await _flxCallActor(self, "sysproxy.apply", extra, actorKind: actorKind, actorId: actorId, trust: trust, reason: reason, locale: locale)
    }

    @inline(__always)
    func restoreSysProxy(
        actorKind: String = "human",
        actorId: String = "macos",
        trust: String = "trusted_user",
        reason: String = "macos quit restore",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await _flxCallActor(self, "sysproxy.restore", actorKind: actorKind, actorId: actorId, trust: trust, reason: reason, locale: locale)
    }

    @inline(__always)
    func trafficStats(locale: String? = nil) async -> ResponseEnvelope {
        await _flxCallEmpty(self, "traffic.stats", locale: locale)
    }

    @inline(__always)
    func listConnections(locale: String? = nil) async -> ResponseEnvelope {
        await _flxCallEmpty(self, "connections.list", locale: locale)
    }
}
