// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 18A JSON-RPC 2.0 wrappers for permanent pairing, 3-state sovereign mesh lifecycle,
/// sovereign subscription sharing, and read-only cross-OS firewall diagnosis.
public extension FlxRpcTransport {
    private func callTrusted(
        _ method: String,
        extra: [String: JSONValue] = [:],
        actorKind: String = "human",
        actorId: String = "macos",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        var payload: [String: JSONValue] = [
            "actor_kind": .string(actorKind),
            "actor_id": .string(actorId),
            "trust": .string("trusted_user")
        ]
        for (k, v) in extra { payload[k] = v }
        return await call(method: method, params: .object(payload), locale: locale)
    }

    func pairRegenerate(
        relayUrl: String? = nil,
        actorKind: String = "human",
        actorId: String = "macos",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        var extra: [String: JSONValue] = [:]
        if let relayUrl, !relayUrl.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            extra["relay_url"] = .string(relayUrl)
        }
        return await callTrusted("pair.regenerate", extra: extra, actorKind: actorKind, actorId: actorId, locale: locale)
    }

    func pairRequest(
        code: String, peerPubkeyHex: String, deviceName: String, locale: String? = nil
    ) async -> ResponseEnvelope {
        await callTrusted("pair.request", extra: [
            "code": .string(code), "peer_pubkey_hex": .string(peerPubkeyHex), "device_name": .string(deviceName)
        ], locale: locale)
    }

    func pairPending(locale: String? = nil) async -> ResponseEnvelope {
        await callTrusted("pair.pending", locale: locale)
    }

    func pairApprove(requestId: String, isOwnDevice: Bool = false, locale: String? = nil) async -> ResponseEnvelope {
        await callTrusted("pair.approve", extra: ["request_id": .string(requestId), "is_own_device": .bool(isOwnDevice)], locale: locale)
    }

    func pairReject(requestId: String, locale: String? = nil) async -> ResponseEnvelope {
        await callTrusted("pair.reject", extra: ["request_id": .string(requestId)], locale: locale)
    }

    func meshDisconnect(peerId: String, locale: String? = nil) async -> ResponseEnvelope {
        await callTrusted("mesh.disconnect", extra: ["peer_id": .string(peerId)], locale: locale)
    }

    func meshReconnect(peerId: String, locale: String? = nil) async -> ResponseEnvelope {
        await callTrusted("mesh.reconnect", extra: ["peer_id": .string(peerId)], locale: locale)
    }

    func meshForget(peerId: String, locale: String? = nil) async -> ResponseEnvelope {
        await callTrusted("mesh.forget", extra: ["peer_id": .string(peerId)], locale: locale)
    }

    func meshSubSummaries(peerId: String, locale: String? = nil) async -> ResponseEnvelope {
        await call(method: "mesh.sub_summaries", params: .object(["peer_id": .string(peerId)]), locale: locale)
    }

    func meshSubSyncRequest(peerId: String, group: String, autoSync: Bool = false, locale: String? = nil) async -> ResponseEnvelope {
        await callTrusted("mesh.sub_sync_request", extra: [
            "peer_id": .string(peerId), "group": .string(group), "auto_sync": .bool(autoSync)
        ], locale: locale)
    }

    func meshSubSyncRespond(requestId: String, mode: SubShareMode, locale: String? = nil) async -> ResponseEnvelope {
        await callTrusted("mesh.sub_sync_respond", extra: [
            "request_id": .string(requestId), "mode": .string(mode.rawValue)
        ], locale: locale)
    }

    func meshSubSyncRevoke(grantId: String, locale: String? = nil) async -> ResponseEnvelope {
        await callTrusted("mesh.sub_sync_revoke", extra: ["grant_id": .string(grantId)], locale: locale)
    }

    func firewallDiagnose(os: String = "macos", locale: String? = nil) async -> ResponseEnvelope {
        await call(method: "firewall.diagnose", params: .object(["os": .string(os)]), locale: locale)
    }

    func firewallRecheck(os: String = "macos", locale: String? = nil) async -> ResponseEnvelope {
        await call(method: "firewall.recheck", params: .object(["os": .string(os)]), locale: locale)
    }
}
