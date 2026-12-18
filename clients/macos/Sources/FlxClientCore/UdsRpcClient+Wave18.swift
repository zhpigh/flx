// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 18A JSON-RPC 2.0 wrappers for permanent pairing, 3-state sovereign mesh lifecycle,
/// sovereign subscription sharing, and read-only cross-OS firewall diagnosis.
public extension FlxRpcTransport {
    @inline(__always)
    private func callTrusted(
        _ method: String,
        extra: [String: JSONValue] = [:],
        actorKind: String = "human",
        actorId: String = "macos",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await _flxCallActor(self, method, extra, actorKind: actorKind, actorId: actorId, trust: "trusted_user", locale: locale)
    }

    @inline(__always)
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

    @inline(__always)
    func pairRequest(
        code: String, peerPubkeyHex: String, deviceName: String, locale: String? = nil
    ) async -> ResponseEnvelope {
        await callTrusted("pair.request", extra: [
            "code": .string(code), "peer_pubkey_hex": .string(peerPubkeyHex), "device_name": .string(deviceName)
        ], locale: locale)
    }

    @inline(__always)
    func pairPending(locale: String? = nil) async -> ResponseEnvelope {
        await callTrusted("pair.pending", locale: locale)
    }

    @inline(__always)
    func pairApprove(requestId: String, isOwnDevice: Bool = false, locale: String? = nil) async -> ResponseEnvelope {
        await callTrusted("pair.approve", extra: ["request_id": .string(requestId), "is_own_device": .bool(isOwnDevice)], locale: locale)
    }

    @inline(__always)
    func pairReject(requestId: String, locale: String? = nil) async -> ResponseEnvelope {
        await callTrusted("pair.reject", extra: ["request_id": .string(requestId)], locale: locale)
    }

    @inline(__always)
    func meshDisconnect(peerId: String, locale: String? = nil) async -> ResponseEnvelope {
        await callTrusted("mesh.disconnect", extra: ["peer_id": .string(peerId)], locale: locale)
    }

    @inline(__always)
    func meshReconnect(peerId: String, locale: String? = nil) async -> ResponseEnvelope {
        await callTrusted("mesh.reconnect", extra: ["peer_id": .string(peerId)], locale: locale)
    }

    @inline(__always)
    func meshForget(peerId: String, locale: String? = nil) async -> ResponseEnvelope {
        await callTrusted("mesh.forget", extra: ["peer_id": .string(peerId)], locale: locale)
    }

    @inline(__always)
    func meshSubSummaries(peerId: String, locale: String? = nil) async -> ResponseEnvelope {
        await _flxCall(self, "mesh.sub_summaries", .object(["peer_id": .string(peerId)]), locale: locale)
    }

    @inline(__always)
    func meshSubSyncRequest(peerId: String, group: String, autoSync: Bool = false, locale: String? = nil) async -> ResponseEnvelope {
        await callTrusted("mesh.sub_sync_request", extra: [
            "peer_id": .string(peerId), "group": .string(group), "auto_sync": .bool(autoSync)
        ], locale: locale)
    }

    @inline(__always)
    func meshSubSyncRespond(requestId: String, mode: SubShareMode, locale: String? = nil) async -> ResponseEnvelope {
        await callTrusted("mesh.sub_sync_respond", extra: [
            "request_id": .string(requestId), "mode": .string(mode.rawValue)
        ], locale: locale)
    }

    @inline(__always)
    func meshSubSyncRevoke(grantId: String, locale: String? = nil) async -> ResponseEnvelope {
        await callTrusted("mesh.sub_sync_revoke", extra: ["grant_id": .string(grantId)], locale: locale)
    }

    @inline(__always)
    func firewallDiagnose(os: String = "macos", locale: String? = nil) async -> ResponseEnvelope {
        await _flxCall(self, "firewall.diagnose", .object(["os": .string(os)]), locale: locale)
    }

    @inline(__always)
    func firewallRecheck(os: String = "macos", locale: String? = nil) async -> ResponseEnvelope {
        await _flxCall(self, "firewall.recheck", .object(["os": .string(os)]), locale: locale)
    }
}
