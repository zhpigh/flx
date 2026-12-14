// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 11A zero-regex fine-grained routing JSON-RPC 2.0 wrappers matching
/// `crates/flx-daemon/src/handlers_wave11.rs` and `contracts/rpc-contract-vectors.json`.
public extension FlxRpcTransport {
    func listRules(locale: String? = nil) async -> ResponseEnvelope {
        await call(method: "rules.list", params: .object([:]), locale: locale)
    }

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
        var payload: [String: JSONValue] = [
            "action": .string("upsert"),
            "condition": condition.toJSONValue(),
            "outbound": .string(outbound),
            "enabled": .bool(enabled),
            "actor_kind": .string(actorKind),
            "actor_id": .string(actorId),
            "trust": .string(trust),
            "reason": .string(reason)
        ]
        if let id, !id.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            payload["id"] = .string(id)
        }
        if let note, !note.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            payload["note"] = .string(note)
        }
        return await call(method: "rules.set", params: .object(payload), locale: locale)
    }

    func deleteRule(
        id: String,
        actorKind: String = "human",
        actorId: String = "macos",
        trust: String = "trusted_user",
        reason: String = "macos rule delete",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await call(
            method: "rules.set",
            params: .object([
                "action": .string("delete"),
                "id": .string(id),
                "actor_kind": .string(actorKind),
                "actor_id": .string(actorId),
                "trust": .string(trust),
                "reason": .string(reason)
            ]),
            locale: locale
        )
    }

    func testRule(
        target: String,
        app: String? = nil,
        appAncestors: [String] = [],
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
        return await call(method: "rules.test", params: .object(payload), locale: locale)
    }
}
