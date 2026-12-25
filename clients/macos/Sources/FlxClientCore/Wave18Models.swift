// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 18A 3-state sovereign mesh peer lifecycle (`PendingApproval` / `Connected` / `Disconnected`).
public enum PeerLifecycleState: String, Equatable, Sendable {
    case pendingApproval = "pending_approval"
    case connected = "connected"
    case disconnected = "disconnected"
}

/// Wave 18A first-time pairing request awaiting explicit human approval (`pair.pending`).
public struct PendingPairRequest: FlxJsonDecodable, FlxTestEquatable, Identifiable {
    public let requestId, peerId, pubkeyHex, pubkeyFingerprint, deviceName, presentedCodeKind: String
    public let pairEpoch, requestedAtUnix: UInt64
    public let state: PeerLifecycleState
    public let sasCode: String?
    public let confirmationState: String?
    public var id: String { requestId }

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        requestId = d.reqStr("request_id"); peerId = d.reqStr("peer_id")
        pubkeyHex = d.reqStr("pubkey_hex"); pubkeyFingerprint = d.reqStr("pubkey_fingerprint")
        deviceName = d.reqStr("device_name"); presentedCodeKind = d.reqStr("presented_code_kind")
        pairEpoch = d.reqU64("pair_epoch"); state = d.reqEnum("state", PeerLifecycleState.self, .pendingApproval)
        requestedAtUnix = d.reqU64("requested_at_unix")
        sasCode = d.optStr("sas_code")
        confirmationState = d.optStr("confirmation_state")
        guard d.ok else { return nil }
    }
}

/// Wave 18A permanently trusted mesh device (`mesh.peers` `trusted_peers`, `pair.approve`, `mesh.disconnect`/`reconnect`).
public struct TrustedPeerView: FlxJsonDecodable, FlxTestEquatable, Identifiable {
    public let peerId, pubkeyHex, pubkeyFingerprint, deviceName, virtualIp: String
    public let isOwnDevice, egressAllowed: Bool
    public let lifecycleState: PeerLifecycleState
    public let trustedAtUnix: UInt64
    public let lastConnectedUnix, lastDisconnectedUnix: UInt64?
    public var id: String { peerId }

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        peerId = d.reqStr("peer_id"); pubkeyHex = d.reqStr("pubkey_hex")
        pubkeyFingerprint = d.reqStr("pubkey_fingerprint"); deviceName = d.reqStr("device_name")
        virtualIp = d.reqStr("virtual_ip"); isOwnDevice = d.reqBool("is_own_device")
        lifecycleState = d.reqEnum("lifecycle_state", PeerLifecycleState.self, .disconnected); egressAllowed = d.reqBool("egress_allowed")
        trustedAtUnix = d.reqU64("trusted_at_unix"); lastConnectedUnix = d.optU64("last_connected_unix")
        lastDisconnectedUnix = d.optU64("last_disconnected_unix")
        guard d.ok else { return nil }
    }

    public init(
        peerId: String, pubkeyHex: String, pubkeyFingerprint: String, deviceName: String,
        virtualIp: String, isOwnDevice: Bool = false, lifecycleState: PeerLifecycleState = .connected
    ) {
        self.peerId = peerId; self.pubkeyHex = pubkeyHex; self.pubkeyFingerprint = pubkeyFingerprint
        self.deviceName = deviceName; self.virtualIp = virtualIp; self.isOwnDevice = isOwnDevice
        self.lifecycleState = lifecycleState; self.egressAllowed = true
        self.trustedAtUnix = 0; self.lastConnectedUnix = nil; self.lastDisconnectedUnix = nil
    }
}

/// Unified display item merging runtime `MeshPeerRecord` metrics with Wave 18A `TrustedPeerView` 3-state lifecycle.
public struct UnifiedMeshDevice: FlxTestEquatable, Identifiable {
    public let id, name, virtualIp, pubkeyFingerprint: String
    public let lifecycleState: PeerLifecycleState
    public let linkTruth: MeshLinkTruth
    public let lastRttMs: UInt32?
    public let isOwnDevice, isTrustedRecord: Bool
    public let meshRecord: MeshPeerRecord?
    public var isConnected: Bool { lifecycleState == .connected }

    public init(
        id: String, name: String, virtualIp: String, pubkeyFingerprint: String,
        lifecycleState: PeerLifecycleState, linkTruth: MeshLinkTruth, lastRttMs: UInt32?,
        isOwnDevice: Bool, isTrustedRecord: Bool, meshRecord: MeshPeerRecord?
    ) {
        self.id = id; self.name = name; self.virtualIp = virtualIp
        self.pubkeyFingerprint = pubkeyFingerprint; self.lifecycleState = lifecycleState
        self.linkTruth = linkTruth; self.lastRttMs = lastRttMs
        self.isOwnDevice = isOwnDevice; self.isTrustedRecord = isTrustedRecord
        self.meshRecord = meshRecord
    }
}

/// Wave 18A owner approval decision mode for `mesh.sub_sync_respond`.
public enum SubShareMode: String, Equatable, Sendable {
    case nodesOnly = "nodes_only"
    case full = "full"
    case reject = "reject"
}

/// Wave 18A lifecycle state of a subscription sync request.
public enum SubShareRequestState: String, Equatable, Sendable {
    case pending = "pending"
    case approvedNodesOnly = "approved_nodes_only"
    case approvedFull = "approved_full"
    case rejected = "rejected"
    case revoked = "revoked"
}

/// Redacted subscription summary returned by `mesh.sub_summaries` (strictly ZERO URL/Token/password).
public struct SubSummaryView: FlxJsonDecodable, FlxTestEquatable, Identifiable {
    public let group: String
    public let nodeCount: Int
    public let autoSyncEligible: Bool
    public let sharedMode: SubShareMode?
    public var id: String { group }

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        group = d.reqStr("group"); nodeCount = d.reqInt("node_count")
        autoSyncEligible = d.reqBool("auto_sync_eligible"); sharedMode = d.optEnum("shared_mode", SubShareMode.self)
        guard d.ok else { return nil }
    }
}

/// Peer-attributed redacted subscription summary for display in `SubscriptionManagerSheetView`.
public struct PeerSubSummaryItem: FlxTestEquatable, Identifiable {
    public let peerId, peerName: String
    public let summary: SubSummaryView
    public var id: String { "\(peerId)::\(summary.group)" }

    public init(peerId: String, peerName: String, summary: SubSummaryView) {
        self.peerId = peerId; self.peerName = peerName; self.summary = summary
    }
}

/// Wire view of a subscription share request (`mesh.sub_sync_request` / `mesh.sub_sync_respond`).
public struct SubShareRequestView: FlxJsonDecodable, FlxTestEquatable, Identifiable {
    public let requestId, requesterPeerId, group: String
    public let isOwnDevice, autoSyncEligible: Bool
    public let state: SubShareRequestState
    public let mode: SubShareMode?
    public let createdAtUnix, updatedAtUnix: UInt64
    public var id: String { requestId }

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        requestId = d.reqStr("request_id"); requesterPeerId = d.reqStr("requester_peer_id")
        group = d.reqStr("group"); isOwnDevice = d.reqBool("is_own_device")
        autoSyncEligible = d.reqBool("auto_sync_eligible"); state = d.reqEnum("state", SubShareRequestState.self, .pending)
        mode = d.optEnum("mode", SubShareMode.self); createdAtUnix = d.reqU64("created_at_unix")
        updatedAtUnix = d.reqU64("updated_at_unix")
        guard d.ok else { return nil }
    }
}

/// Wire view of an active subscription share grant (`mesh.sub_sync_respond` -> `delivery.grant`).
public struct SubShareGrantView: FlxJsonDecodable, FlxTestEquatable, Identifiable {
    public let grantId, peerId, group: String
    public let mode: SubShareMode
    public let isOwnDevice, urlStripped, subscriptionUrlIncluded: Bool
    public let deliveredNodeNames: [String]
    public let deliveredNodeCount: Int
    public let grantedAtUnix: UInt64
    public var id: String { grantId }

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        grantId = d.reqStr("grant_id"); peerId = d.reqStr("peer_id")
        group = d.reqStr("group"); mode = d.reqEnum("mode", SubShareMode.self, .nodesOnly)
        isOwnDevice = d.reqBool("is_own_device"); deliveredNodeNames = d.reqArr("delivered_node_names")
        deliveredNodeCount = d.reqInt("delivered_node_count"); urlStripped = d.reqBool("url_stripped")
        subscriptionUrlIncluded = d.reqBool("subscription_url_included"); grantedAtUnix = d.reqU64("granted_at_unix")
        guard d.ok else { return nil }
    }
}

/// Outcome returned inside `facts.delivery` by `mesh.sub_sync_respond` / auto-sync.
public struct SubShareDeliveryView: FlxJsonDecodable, FlxTestEquatable {
    public let request: SubShareRequestView
    public let grant: SubShareGrantView?
    public let urlStripped, subscriptionUrlIncluded: Bool

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json), let req = d.reqObj("request", SubShareRequestView.self) else { return nil }
        request = req; grant = d.optObj("grant", SubShareGrantView.self)
        urlStripped = d.reqBool("url_stripped"); subscriptionUrlIncluded = d.reqBool("subscription_url_included")
        guard d.ok else { return nil }
    }
}

/// Outcome returned inside `facts.revocation` by `mesh.sub_sync_revoke`.
public struct SubShareRevokeOutcome: FlxJsonDecodable, FlxTestEquatable {
    public let revokedGrantIds: [String]
    public let clearedDeliveredNodesCount, remainingGrantsCount: Int

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        revokedGrantIds = d.reqArr("revoked_grant_ids"); clearedDeliveredNodesCount = d.reqInt("cleared_delivered_nodes_count")
        remainingGrantsCount = d.reqInt("remaining_grants_count")
        guard d.ok else { return nil }
    }
}

/// Wave 18A read-only firewall probe status (`open` | `blocked` | `unknown`).
public enum FirewallStatus: String, Equatable, Sendable {
    case open, blocked, unknown
}

/// Single localized guidance step emitted by `firewall.diagnose` / `firewall.recheck`.
public struct FirewallGuidanceStep: FlxJsonDecodable, FlxTestEquatable, Identifiable {
    public let step: Int
    public let messageKey, text: String
    public var id: Int { step }

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        step = d.reqInt("step"); messageKey = d.reqStr("message_key"); text = d.reqStr("text")
        guard d.ok else { return nil }
    }
}

/// Structured read-only firewall diagnosis report returned inside `facts.firewall`.
public struct FirewallDiagnosis: FlxJsonDecodable, FlxTestEquatable {
    public let os, probeSource, summaryKey, summary: String
    public let status: FirewallStatus
    public let supportsOneClickFix, readOnlyProbe: Bool
    public let settingsDeepLink: String?
    public let recheckCount: UInt32
    public let guidanceSteps: [FirewallGuidanceStep]

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        os = d.reqStr("os"); status = d.reqEnum("status", FirewallStatus.self, .unknown)
        supportsOneClickFix = d.reqBool("supports_one_click_fix"); settingsDeepLink = d.optStr("settings_deep_link")
        readOnlyProbe = d.reqBool("read_only_probe"); recheckCount = d.reqU32("recheck_count")
        probeSource = d.reqStr("probe_source"); summaryKey = d.reqStr("summary_key")
        summary = d.reqStr("summary"); guidanceSteps = d.reqList("guidance_steps", FirewallGuidanceStep.self)
        guard d.ok else { return nil }
    }
}
