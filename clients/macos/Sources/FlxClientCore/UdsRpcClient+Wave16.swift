// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 16A four-layer rules & per-node policy JSON-RPC 2.0 wrappers matching
/// `crates/flx-daemon/src/handlers_wave16.rs` and `contracts/rpc-contract-vectors.json`.
public extension FlxRpcTransport {
    @inline(__always)
    func toggleRule(
        id: String,
        enabled: Bool,
        actorKind: String = "human",
        actorId: String = "macos",
        trust: String = "trusted_user",
        reason: String = "macos rule toggle",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await _flxCallActor(self, "rules.set", ["action": .string("toggle"), "id": .string(id), "enabled": .bool(enabled)], actorKind: actorKind, actorId: actorId, trust: trust, reason: reason, locale: locale)
    }

    @inline(__always)
    func reorderRules(
        order: [String],
        actorKind: String = "human",
        actorId: String = "macos",
        trust: String = "trusted_user",
        reason: String = "macos rule reorder",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await _flxCallActor(self, "rules.set", ["action": .string("reorder"), "order": .array(order.map { .string($0) })], actorKind: actorKind, actorId: actorId, trust: trust, reason: reason, locale: locale)
    }

    @inline(__always)
    func setNodePolicy(
        nodeName: String,
        policy: NodePolicyInput,
        actorKind: String = "human",
        actorId: String = "macos",
        trust: String = "trusted_user",
        reason: String = "macos node policy update",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await _flxCallActor(self, "rules.set", ["action": .string("set_node_policy"), "node_name": .string(nodeName), "node_policy": policy.toJSONValue()], actorKind: actorKind, actorId: actorId, trust: trust, reason: reason, locale: locale)
    }

    @inline(__always)
    func deleteNodePolicy(
        nodeName: String,
        actorKind: String = "human",
        actorId: String = "macos",
        trust: String = "trusted_user",
        reason: String = "macos node policy delete",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await _flxCallActor(self, "rules.set", ["action": .string("delete_node_policy"), "node_name": .string(nodeName)], actorKind: actorKind, actorId: actorId, trust: trust, reason: reason, locale: locale)
    }
}
