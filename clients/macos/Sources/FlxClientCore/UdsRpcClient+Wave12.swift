// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 12A sleep-wake & network-change hot recovery JSON-RPC 2.0 wrapper matching
/// `crates/flx-daemon/src/handlers_wave12.rs` and `contracts/rpc-contract-vectors.json`.
public extension FlxRpcTransport {
    func recoverNetwork(
        reason: String = NetworkRecoverReason.manual.rawValue,
        actorKind: String = "human",
        actorId: String = "macos",
        trust: String = "trusted_user",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        let normalizedReason = reason.trimmingCharacters(in: .whitespacesAndNewlines)
        let effectiveReason = normalizedReason.isEmpty
            ? NetworkRecoverReason.manual.rawValue
            : normalizedReason
        return await call(
            method: "network.recover",
            params: .object([
                "reason": .string(effectiveReason),
                "actor_kind": .string(actorKind),
                "actor_id": .string(actorId),
                "trust": .string(trust)
            ]),
            locale: locale
        )
    }
}
