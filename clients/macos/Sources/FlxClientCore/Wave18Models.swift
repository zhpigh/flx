// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 18A 3-state sovereign mesh peer lifecycle (`PendingApproval` / `Connected` / `Disconnected`).
public enum PeerLifecycleState: String, Decodable, Equatable, Sendable {
    case pendingApproval = "pending_approval"
    case connected = "connected"
    case disconnected = "disconnected"
}

/// Wave 18A first-time pairing request awaiting explicit human approval (`pair.pending`).
public struct PendingPairRequest: Decodable, Equatable, Sendable, Identifiable {
    public let requestId, peerId, pubkeyHex, pubkeyFingerprint, deviceName, presentedCodeKind: String
    public let pairEpoch, requestedAtUnix: UInt64
    public let state: PeerLifecycleState
    public var id: String { requestId }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        requestId = try c.req("request_id"); peerId = try c.req("peer_id")
        pubkeyHex = try c.req("pubkey_hex"); pubkeyFingerprint = try c.req("pubkey_fingerprint")
        deviceName = try c.req("device_name"); presentedCodeKind = try c.req("presented_code_kind")
        pairEpoch = try c.req("pair_epoch"); state = try c.req("state")
        requestedAtUnix = try c.req("requested_at_unix")
    }
}

/// Wave 18A permanently trusted mesh device (`mesh.peers` `trusted_peers`, `pair.approve`, `mesh.disconnect`/`reconnect`).
public struct TrustedPeerView: Decodable, Equatable, Sendable, Identifiable {
    public let peerId, pubkeyHex, pubkeyFingerprint, deviceName, virtualIp: String
    public let isOwnDevice, egressAllowed: Bool
    public let lifecycleState: PeerLifecycleState
    public let trustedAtUnix: UInt64
    public let lastConnectedUnix, lastDisconnectedUnix: UInt64?
    public var id: String { peerId }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        peerId = try c.req("peer_id"); pubkeyHex = try c.req("pubkey_hex")
        pubkeyFingerprint = try c.req("pubkey_fingerprint"); deviceName = try c.req("device_name")
        virtualIp = try c.req("virtual_ip"); isOwnDevice = try c.req("is_own_device")
        lifecycleState = try c.req("lifecycle_state"); egressAllowed = try c.req("egress_allowed")
        trustedAtUnix = try c.req("trusted_at_unix"); lastConnectedUnix = try c.opt("last_connected_unix")
        lastDisconnectedUnix = try c.opt("last_disconnected_unix")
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
public struct UnifiedMeshDevice: Equatable, Sendable, Identifiable {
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
public enum SubShareMode: String, Decodable, Equatable, Sendable {
    case nodesOnly = "nodes_only"
    case full = "full"
    case reject = "reject"
}

/// Wave 18A lifecycle state of a subscription sync request.
public enum SubShareRequestState: String, Decodable, Equatable, Sendable {
    case pending = "pending"
    case approvedNodesOnly = "approved_nodes_only"
    case approvedFull = "approved_full"
    case rejected = "rejected"
    case revoked = "revoked"
}

/// Redacted subscription summary returned by `mesh.sub_summaries` (strictly ZERO URL/Token/password).
public struct SubSummaryView: Decodable, Equatable, Sendable, Identifiable {
    public let group: String
    public let nodeCount: Int
    public let autoSyncEligible: Bool
    public let sharedMode: SubShareMode?
    public var id: String { group }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        group = try c.req("group"); nodeCount = try c.req("node_count")
        autoSyncEligible = try c.req("auto_sync_eligible"); sharedMode = try c.opt("shared_mode")
    }
}

/// Peer-attributed redacted subscription summary for display in `SubscriptionManagerSheetView`.
public struct PeerSubSummaryItem: Equatable, Sendable, Identifiable {
    public let peerId, peerName: String
    public let summary: SubSummaryView
    public var id: String { "\(peerId)::\(summary.group)" }

    public init(peerId: String, peerName: String, summary: SubSummaryView) {
        self.peerId = peerId; self.peerName = peerName; self.summary = summary
    }
}

/// Wire view of a subscription share request (`mesh.sub_sync_request` / `mesh.sub_sync_respond`).
public struct SubShareRequestView: Decodable, Equatable, Sendable, Identifiable {
    public let requestId, requesterPeerId, group: String
    public let isOwnDevice, autoSyncEligible: Bool
    public let state: SubShareRequestState
    public let mode: SubShareMode?
    public let createdAtUnix, updatedAtUnix: UInt64
    public var id: String { requestId }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        requestId = try c.req("request_id"); requesterPeerId = try c.req("requester_peer_id")
        group = try c.req("group"); isOwnDevice = try c.req("is_own_device")
        autoSyncEligible = try c.req("auto_sync_eligible"); state = try c.req("state")
        mode = try c.opt("mode"); createdAtUnix = try c.req("created_at_unix")
        updatedAtUnix = try c.req("updated_at_unix")
    }
}

/// Wire view of an active subscription share grant (`mesh.sub_sync_respond` -> `delivery.grant`).
public struct SubShareGrantView: Decodable, Equatable, Sendable, Identifiable {
    public let grantId, peerId, group: String
    public let mode: SubShareMode
    public let isOwnDevice, urlStripped, subscriptionUrlIncluded: Bool
    public let deliveredNodeNames: [String]
    public let deliveredNodeCount: Int
    public let grantedAtUnix: UInt64
    public var id: String { grantId }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        grantId = try c.req("grant_id"); peerId = try c.req("peer_id")
        group = try c.req("group"); mode = try c.req("mode")
        isOwnDevice = try c.req("is_own_device"); deliveredNodeNames = try c.req("delivered_node_names")
        deliveredNodeCount = try c.req("delivered_node_count"); urlStripped = try c.req("url_stripped")
        subscriptionUrlIncluded = try c.req("subscription_url_included"); grantedAtUnix = try c.req("granted_at_unix")
    }
}

/// Outcome returned inside `facts.delivery` by `mesh.sub_sync_respond` / auto-sync.
public struct SubShareDeliveryView: Decodable, Equatable, Sendable {
    public let request: SubShareRequestView
    public let grant: SubShareGrantView?
    public let urlStripped, subscriptionUrlIncluded: Bool

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        request = try c.req("request"); grant = try c.opt("grant")
        urlStripped = try c.req("url_stripped"); subscriptionUrlIncluded = try c.req("subscription_url_included")
    }
}

/// Outcome returned inside `facts.revocation` by `mesh.sub_sync_revoke`.
public struct SubShareRevokeOutcome: Decodable, Equatable, Sendable {
    public let revokedGrantIds: [String]
    public let clearedDeliveredNodesCount, remainingGrantsCount: Int

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        revokedGrantIds = try c.req("revoked_grant_ids"); clearedDeliveredNodesCount = try c.req("cleared_delivered_nodes_count")
        remainingGrantsCount = try c.req("remaining_grants_count")
    }
}

/// Wave 18A read-only firewall probe status (`open` | `blocked` | `unknown`).
public enum FirewallStatus: String, Decodable, Equatable, Sendable {
    case open, blocked, unknown
}

/// Single localized guidance step emitted by `firewall.diagnose` / `firewall.recheck`.
public struct FirewallGuidanceStep: Decodable, Equatable, Sendable, Identifiable {
    public let step: Int
    public let messageKey, text: String
    public var id: Int { step }
}

extension FirewallGuidanceStep {
    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        step = try c.req("step"); messageKey = try c.req("message_key"); text = try c.req("text")
    }
}

/// Structured read-only firewall diagnosis report returned inside `facts.firewall`.
public struct FirewallDiagnosis: Decodable, Equatable, Sendable {
    public let os, probeSource, summaryKey, summary: String
    public let status: FirewallStatus
    public let supportsOneClickFix, readOnlyProbe: Bool
    public let settingsDeepLink: String?
    public let recheckCount: UInt32
    public let guidanceSteps: [FirewallGuidanceStep]

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        os = try c.req("os"); status = try c.req("status")
        supportsOneClickFix = try c.req("supports_one_click_fix"); settingsDeepLink = try c.opt("settings_deep_link")
        readOnlyProbe = try c.req("read_only_probe"); recheckCount = try c.req("recheck_count")
        probeSource = try c.req("probe_source"); summaryKey = try c.req("summary_key")
        summary = try c.req("summary"); guidanceSteps = try c.req("guidance_steps")
    }
}
