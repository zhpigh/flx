// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 12A sleep-wake & network-change hot recovery JSON-RPC 2.0 wrapper matching
/// `crates/flx-daemon/src/handlers_wave12.rs` and `contracts/rpc-contract-vectors.json`.
public extension FlxRpcTransport {
    @inline(__always)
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
        return await _flxCallActor(self, "network.recover", actorKind: actorKind, actorId: actorId, trust: trust, reason: effectiveReason, locale: locale)
    }
}
