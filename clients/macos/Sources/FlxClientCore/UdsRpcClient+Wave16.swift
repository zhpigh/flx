// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 16A four-layer rules & per-node policy JSON-RPC 2.0 wrappers matching
/// `crates/flx-daemon/src/handlers_wave16.rs` and `contracts/rpc-contract-vectors.json`.
public extension FlxRpcTransport {
    func toggleRule(
        id: String,
        enabled: Bool,
        actorKind: String = "human",
        actorId: String = "macos",
        trust: String = "trusted_user",
        reason: String = "macos rule toggle",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await call(
            method: "rules.set",
            params: .object([
                "action": .string("toggle"),
                "id": .string(id),
                "enabled": .bool(enabled),
                "actor_kind": .string(actorKind),
                "actor_id": .string(actorId),
                "trust": .string(trust),
                "reason": .string(reason)
            ]),
            locale: locale
        )
    }

    func reorderRules(
        order: [String],
        actorKind: String = "human",
        actorId: String = "macos",
        trust: String = "trusted_user",
        reason: String = "macos rule reorder",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await call(
            method: "rules.set",
            params: .object([
                "action": .string("reorder"),
                "order": .array(order.map { .string($0) }),
                "actor_kind": .string(actorKind),
                "actor_id": .string(actorId),
                "trust": .string(trust),
                "reason": .string(reason)
            ]),
            locale: locale
        )
    }

    func setNodePolicy(
        nodeName: String,
        policy: NodePolicyInput,
        actorKind: String = "human",
        actorId: String = "macos",
        trust: String = "trusted_user",
        reason: String = "macos node policy update",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await call(
            method: "rules.set",
            params: .object([
                "action": .string("set_node_policy"),
                "node_name": .string(nodeName),
                "node_policy": policy.toJSONValue(),
                "actor_kind": .string(actorKind),
                "actor_id": .string(actorId),
                "trust": .string(trust),
                "reason": .string(reason)
            ]),
            locale: locale
        )
    }

    func deleteNodePolicy(
        nodeName: String,
        actorKind: String = "human",
        actorId: String = "macos",
        trust: String = "trusted_user",
        reason: String = "macos node policy delete",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await call(
            method: "rules.set",
            params: .object([
                "action": .string("delete_node_policy"),
                "node_name": .string(nodeName),
                "actor_kind": .string(actorKind),
                "actor_id": .string(actorId),
                "trust": .string(trust),
                "reason": .string(reason)
            ]),
            locale: locale
        )
    }
}
