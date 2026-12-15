// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 14A/14C subscription management JSON-RPC 2.0 wrappers matching
/// `crates/flx-daemon/src/handlers_sub.rs`.
public extension FlxRpcTransport {
    func listSubscriptions(locale: String? = nil) async -> ResponseEnvelope {
        await call(method: "sub.list", params: .object([:]), locale: locale)
    }

    func refreshSubscription(
        group: String,
        timeoutSecs: UInt64 = 20,
        actorKind: String = "human",
        actorId: String = "macos",
        trust: String = "trusted_user",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await call(
            method: "sub.refresh",
            params: .object([
                "group": .string(group),
                "timeout_secs": .int(Int64(timeoutSecs)),
                "actor_kind": .string(actorKind),
                "actor_id": .string(actorId),
                "trust": .string(trust)
            ]),
            locale: locale
        )
    }

    func removeSubscription(
        group: String,
        removeNodes: Bool = true,
        reason: String = "sub.remove",
        actorKind: String = "human",
        actorId: String = "macos",
        trust: String = "trusted_user",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await call(
            method: "sub.remove",
            params: .object([
                "group": .string(group),
                "remove_nodes": .bool(removeNodes),
                "reason": .string(reason),
                "actor_kind": .string(actorKind),
                "actor_id": .string(actorId),
                "trust": .string(trust)
            ]),
            locale: locale
        )
    }
}
