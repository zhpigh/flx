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

    enum CodingKeys: String, CodingKey {
        case requestId = "request_id", peerId = "peer_id", pubkeyHex = "pubkey_hex"
        case pubkeyFingerprint = "pubkey_fingerprint", deviceName = "device_name"
        case presentedCodeKind = "presented_code_kind", pairEpoch = "pair_epoch"
        case state, requestedAtUnix = "requested_at_unix"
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

    enum CodingKeys: String, CodingKey {
        case peerId = "peer_id", pubkeyHex = "pubkey_hex", pubkeyFingerprint = "pubkey_fingerprint"
        case deviceName = "device_name", virtualIp = "virtual_ip", isOwnDevice = "is_own_device"
        case lifecycleState = "lifecycle_state", egressAllowed = "egress_allowed"
        case trustedAtUnix = "trusted_at_unix", lastConnectedUnix = "last_connected_unix"
        case lastDisconnectedUnix = "last_disconnected_unix"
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

    enum CodingKeys: String, CodingKey {
        case group, nodeCount = "node_count", autoSyncEligible = "auto_sync_eligible", sharedMode = "shared_mode"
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

    enum CodingKeys: String, CodingKey {
        case requestId = "request_id", requesterPeerId = "requester_peer_id", group
        case isOwnDevice = "is_own_device", autoSyncEligible = "auto_sync_eligible"
        case state, mode, createdAtUnix = "created_at_unix", updatedAtUnix = "updated_at_unix"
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

    enum CodingKeys: String, CodingKey {
        case grantId = "grant_id", peerId = "peer_id", group, mode
        case isOwnDevice = "is_own_device", deliveredNodeNames = "delivered_node_names"
        case deliveredNodeCount = "delivered_node_count", urlStripped = "url_stripped"
        case subscriptionUrlIncluded = "subscription_url_included", grantedAtUnix = "granted_at_unix"
    }
}

/// Outcome returned inside `facts.delivery` by `mesh.sub_sync_respond` / auto-sync.
public struct SubShareDeliveryView: Decodable, Equatable, Sendable {
    public let request: SubShareRequestView
    public let grant: SubShareGrantView?
    public let urlStripped, subscriptionUrlIncluded: Bool

    enum CodingKeys: String, CodingKey {
        case request, grant, urlStripped = "url_stripped", subscriptionUrlIncluded = "subscription_url_included"
    }
}

/// Outcome returned inside `facts.revocation` by `mesh.sub_sync_revoke`.
public struct SubShareRevokeOutcome: Decodable, Equatable, Sendable {
    public let revokedGrantIds: [String]
    public let clearedDeliveredNodesCount, remainingGrantsCount: Int

    enum CodingKeys: String, CodingKey {
        case revokedGrantIds = "revoked_grant_ids"
        case clearedDeliveredNodesCount = "cleared_delivered_nodes_count"
        case remainingGrantsCount = "remaining_grants_count"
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

    enum CodingKeys: String, CodingKey { case step, messageKey = "message_key", text }
}

/// Structured read-only firewall diagnosis report returned inside `facts.firewall`.
public struct FirewallDiagnosis: Decodable, Equatable, Sendable {
    public let os, probeSource, summaryKey, summary: String
    public let status: FirewallStatus
    public let supportsOneClickFix, readOnlyProbe: Bool
    public let settingsDeepLink: String?
    public let recheckCount: UInt32
    public let guidanceSteps: [FirewallGuidanceStep]

    enum CodingKeys: String, CodingKey {
        case os, status, supportsOneClickFix = "supports_one_click_fix"
        case settingsDeepLink = "settings_deep_link", readOnlyProbe = "read_only_probe"
        case recheckCount = "recheck_count", probeSource = "probe_source"
        case summaryKey = "summary_key", summary, guidanceSteps = "guidance_steps"
    }
}
