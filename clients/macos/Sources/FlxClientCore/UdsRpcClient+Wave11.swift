// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 11A zero-regex fine-grained routing JSON-RPC 2.0 wrappers matching
/// `crates/flx-daemon/src/handlers_wave11.rs` and `contracts/rpc-contract-vectors.json`.
public extension FlxRpcTransport {
    @inline(__always)
    func listRules(locale: String? = nil) async -> ResponseEnvelope {
        await _flxCallEmpty(self, "rules.list", locale: locale)
    }

    @inline(__always)
    func upsertRule(
        id: String? = nil,
        condition: UserRuleConditionInput,
        outbound: String,
        enabled: Bool = true,
        note: String? = nil,
        actorKind: String = "human",
        actorId: String = "macos",
        trust: String = "trusted_user",
        reason: String = "macos rule upsert",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        var extra: [String: JSONValue] = [
            "action": .string("upsert"),
            "condition": condition.toJSONValue(),
            "outbound": .string(outbound),
            "enabled": .bool(enabled)
        ]
        if let id, !id.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { extra["id"] = .string(id) }
        if let note, !note.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { extra["note"] = .string(note) }
        return await _flxCallActor(self, "rules.set", extra, actorKind: actorKind, actorId: actorId, trust: trust, reason: reason, locale: locale)
    }

    @inline(__always)
    func deleteRule(
        id: String,
        actorKind: String = "human",
        actorId: String = "macos",
        trust: String = "trusted_user",
        reason: String = "macos rule delete",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await _flxCallActor(self, "rules.set", ["action": .string("delete"), "id": .string(id)], actorKind: actorKind, actorId: actorId, trust: trust, reason: reason, locale: locale)
    }

    @inline(__always)
    func testRule(
        target: String,
        app: String? = nil,
        appAncestors: [String] = [],
        port: UInt16? = nil,
        path: String? = nil,
        nodeName: String? = nil,
        locale: String? = nil
    ) async -> ResponseEnvelope {
        var payload: [String: JSONValue] = [
            "target": .string(target)
        ]
        if let app, !app.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            payload["app"] = .string(app)
        }
        if !appAncestors.isEmpty {
            payload["app_ancestors"] = .array(appAncestors.map { .string($0) })
        }
        if let port, port > 0 {
            payload["port"] = .int(Int64(port))
        }
        if let path, !path.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            payload["path"] = .string(path)
        }
        if let nodeName, !nodeName.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            payload["node_name"] = .string(nodeName)
        }
        return await _flxCall(self, "rules.test", .object(payload), locale: locale)
    }
}
