// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 8 Liquid Mesh & One-Click Pairing (`flx://pair`) JSON-RPC 2.0 wrappers
/// matching `contracts/rpc-contract-vectors.json` and `crates/flx-daemon/src/handlers_{wave8,pair}.rs`.
public extension FlxRpcTransport {
    @inline(__always)
    func liquidStatus(locale: String? = nil) async -> ResponseEnvelope {
        await _flxCallEmpty(self, "liquid.status", locale: locale)
    }

    @inline(__always)
    func liquidRoute(
        target: String,
        qosClass: String = "ControlTunnel",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await _flxCall(self, "liquid.route", .object(["target": .string(target), "qos_class": .string(qosClass)]), locale: locale)
    }

    @inline(__always)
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

    @inline(__always)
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
        if let relayUrl, !_flxTrim(relayUrl).isEmpty {
            extra["relay_url"] = .string(relayUrl)
        }
        if let ttlSecs, ttlSecs > 0 { extra["ttl_secs"] = .int(Int64(ttlSecs)) }
        return await _flxCallActor(self, "pair.create", extra, actorKind: actorKind, actorId: actorId, trust: trust, reason: reason, locale: locale)
    }

    @inline(__always)
    func pairInspect(uri: String, locale: String? = nil) async -> ResponseEnvelope {
        await _flxCall(self, "pair.inspect", .object(["uri": .string(uri)]), locale: locale)
    }

    @inline(__always)
    func meshNearbyDiscover(
        scanMs: UInt64 = 280,
        targets: [String] = [],
        locale: String? = nil
    ) async -> ResponseEnvelope {
        var params: [String: JSONValue] = ["scan_ms": .int(Int64(scanMs))]
        if !targets.isEmpty {
            params["targets"] = .array(targets.map(JSONValue.string))
        }
        return await _flxCall(self, "mesh.nearby_discover", .object(params), locale: locale)
    }

    @inline(__always)
    func meshSasCode(
        peerPubkeyHex: String? = nil,
        peerId: String? = nil,
        locale: String? = nil
    ) async -> ResponseEnvelope {
        var params: [String: JSONValue] = [:]
        if let peerPubkeyHex, !_flxTrim(peerPubkeyHex).isEmpty {
            params["peer_pubkey_hex"] = .string(peerPubkeyHex)
        }
        if let peerId, !_flxTrim(peerId).isEmpty {
            params["peer_id"] = .string(peerId)
        }
        return await _flxCall(self, "mesh.sas_code", .object(params), locale: locale)
    }
}
