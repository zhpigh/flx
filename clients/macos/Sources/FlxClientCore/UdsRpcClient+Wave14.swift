// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 14A/14C subscription management JSON-RPC 2.0 wrappers matching
/// `crates/flx-daemon/src/handlers_sub.rs`.
public extension FlxRpcTransport {
    @inline(__always)
    func listSubscriptions(locale: String? = nil) async -> ResponseEnvelope {
        await _flxCallEmpty(self, "sub.list", locale: locale)
    }

    @inline(__always)
    func refreshSubscription(
        group: String,
        timeoutSecs: UInt64 = 20,
        actorKind: String = "human",
        actorId: String = "macos",
        trust: String = "trusted_user",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await _flxCallActor(self, "sub.refresh", ["group": .string(group), "timeout_secs": .int(Int64(timeoutSecs))], actorKind: actorKind, actorId: actorId, trust: trust, locale: locale)
    }

    @inline(__always)
    func removeSubscription(
        group: String,
        removeNodes: Bool = true,
        reason: String = "sub.remove",
        actorKind: String = "human",
        actorId: String = "macos",
        trust: String = "trusted_user",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await _flxCallActor(self, "sub.remove", ["group": .string(group), "remove_nodes": .bool(removeNodes)], actorKind: actorKind, actorId: actorId, trust: trust, reason: reason, locale: locale)
    }
}
