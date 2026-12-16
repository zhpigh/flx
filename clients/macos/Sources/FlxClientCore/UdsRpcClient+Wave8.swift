// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 8 Liquid Mesh & One-Click Pairing (`flx://pair`) JSON-RPC 2.0 wrappers
/// matching `contracts/rpc-contract-vectors.json` and `crates/flx-daemon/src/handlers_{wave8,pair}.rs`.
public extension FlxRpcTransport {
    func liquidStatus(locale: String? = nil) async -> ResponseEnvelope {
        await _flxCallEmpty(self, "liquid.status", locale: locale)
    }

    func liquidRoute(
        target: String,
        qosClass: String = "ControlTunnel",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await call(method: "liquid.route", params: .object(["target": .string(target), "qos_class": .string(qosClass)]), locale: locale)
    }

    func liquidPolicy(
        shareEgress: ShareEgressPolicy? = nil,
        pinTarget: String? = nil,
        pinPeerId: String? = nil,
        clearPinTarget: String? = nil,
        ttlSecs: UInt64? = nil,
        actorKind: String = "human",
        actorId: String = "macos",
        clientPlane: String = "user",
        trust: String = "trusted_user",
        reason: String = "macos liquid policy update",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        var extra: [String: JSONValue] = ["client_plane": .string(clientPlane)]
        if let shareEgress { extra["share_egress"] = .string(shareEgress.rawValue) }
        if let pinTarget { extra["pin_target"] = .string(pinTarget) }
        if let pinPeerId { extra["pin_peer_id"] = .string(pinPeerId) }
        if let clearPinTarget { extra["clear_pin_target"] = .string(clearPinTarget) }
        if let ttlSecs { extra["ttl_secs"] = .int(Int64(ttlSecs)) }
        return await _flxCallActor(self, "liquid.policy", extra, actorKind: actorKind, actorId: actorId, trust: trust, reason: reason, locale: locale)
    }

    func pairCreate(
        relayUrl: String? = nil,
        ttlSecs: UInt64? = nil,
        actorKind: String = "human",
        actorId: String = "macos",
        trust: String = "trusted_user",
        reason: String = "macos one-click pair",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        var extra: [String: JSONValue] = [:]
        if let relayUrl, !relayUrl.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            extra["relay_url"] = .string(relayUrl)
        }
        if let ttlSecs, ttlSecs > 0 { extra["ttl_secs"] = .int(Int64(ttlSecs)) }
        return await _flxCallActor(self, "pair.create", extra, actorKind: actorKind, actorId: actorId, trust: trust, reason: reason, locale: locale)
    }

    func pairInspect(uri: String, locale: String? = nil) async -> ResponseEnvelope {
        await call(method: "pair.inspect", params: .object(["uri": .string(uri)]), locale: locale)
    }
}
