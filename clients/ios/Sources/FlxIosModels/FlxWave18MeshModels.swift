// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 18B iOS Mesh, Permanent Pairing, Subscription Sovereignty, Local Network Guide,
/// and decoupled Node Sort/Filter pipeline models.
public enum FlxMeshDeviceState: String, Codable, CaseIterable, Equatable, Sendable {
    case pendingApproval = "pending_approval"
    case connected
    case disconnected
}

public enum FlxDeviceOwnership: String, Codable, Equatable, Sendable {
    case mine
    case other
}

public enum FlxSubscriptionShareDecision: String, Codable, CaseIterable, Equatable, Sendable, Identifiable {
    case nodesOnly = "nodes_only"
    case full
    case reject
    public var id: String { rawValue }
}

public struct FlxPermanentPairSession: Codable, Equatable, Sendable {
    public let uri: String
    public let routingTag: String
    public let pubkeyFingerprint: String
    public let ttlSecs: Int
    public let permanent: Bool
    public let relayAutoSelected: Bool
    public var showAdvancedRelay: Bool

    public var shortCode: String {
        let clean = String(routingTag.uppercased().filter { $0.isLetter || $0.isNumber }.prefix(8))
        guard clean.count > 4 else { return clean }
        let idx = clean.index(clean.startIndex, offsetBy: 4)
        return "\(clean[..<idx])-\(clean[idx...])"
    }

    public init(
        uri: String,
        routingTag: String,
        pubkeyFingerprint: String,
        ttlSecs: Int = 0,
        permanent: Bool = true,
        relayAutoSelected: Bool = true,
        showAdvancedRelay: Bool = false
    ) {
        self.uri = uri
        self.routingTag = routingTag
        self.pubkeyFingerprint = pubkeyFingerprint
        self.ttlSecs = ttlSecs
        self.permanent = permanent
        self.relayAutoSelected = relayAutoSelected
        self.showAdvancedRelay = showAdvancedRelay
    }
}

public struct FlxMeshPeer: Codable, Equatable, Sendable, Identifiable {
    public let id: String
    public let displayName: String
    public let virtualIp: String
    public let medium: String
    public var rttMs: Int?
    public var lifecycleState: FlxMeshDeviceState
    public let ownership: FlxDeviceOwnership
    public var sharesEgress: Bool
    public let circleId: String

    public init(
        id: String,
        displayName: String,
        virtualIp: String,
        medium: String,
        rttMs: Int?,
        lifecycleState: FlxMeshDeviceState,
        ownership: FlxDeviceOwnership,
        sharesEgress: Bool = true,
        circleId: String = "personal"
    ) {
        self.id = id
        self.displayName = displayName
        self.virtualIp = virtualIp
        self.medium = medium
        self.rttMs = rttMs
        self.lifecycleState = lifecycleState
        self.ownership = ownership
        self.sharesEgress = sharesEgress
        self.circleId = circleId
    }
}

public struct FlxSubscriptionSummary: Codable, Equatable, Sendable, Identifiable {
    public var id: String { group }
    public let group: String
    public let nodeCount: Int
    public let regionTags: [String]
    public let urlHidden: Bool
    public let autoSyncOwnDevices: Bool

    public init(
        group: String,
        nodeCount: Int,
        regionTags: [String],
        urlHidden: Bool = true,
        autoSyncOwnDevices: Bool = true
    ) {
        self.group = group
        self.nodeCount = nodeCount
        self.regionTags = regionTags
        self.urlHidden = urlHidden
        self.autoSyncOwnDevices = autoSyncOwnDevices
    }
}

public struct FlxSubShareRequest: Codable, Equatable, Sendable, Identifiable {
    public let id: String
    public let peerId: String
    public let peerDisplayName: String
    public let group: String
    public let ownership: FlxDeviceOwnership

    public init(id: String, peerId: String, peerDisplayName: String, group: String, ownership: FlxDeviceOwnership) {
        self.id = id
        self.peerId = peerId
        self.peerDisplayName = peerDisplayName
        self.group = group
        self.ownership = ownership
    }
}

public struct FlxIosLocalNetworkGuide: Equatable, Sendable {
    public let localNetworkGranted: Bool
    public let vpnProfileInstalled: Bool
    public let steps: [String]

    public static let standard = FlxIosLocalNetworkGuide(
        localNetworkGranted: true,
        vpnProfileInstalled: true,
        steps: [
            "1. Open iOS Settings -> Privacy & Security -> Local Network and enable flx.",
            "2. Confirm VPN & Device Management -> flx Tunnel profile is enabled.",
            "3. Tap 'Retest Connectivity' to verify LAN discovery and Mesh P2P."
        ]
    )
}

public enum FlxNodePipeline {
    public static let autoFastestOutbound = "auto:fastest"

    public static func resolveAutoFastest(
        nodes: [FlxOutboundNode],
        policies: [String: FlxNodePolicy]
    ) -> FlxOutboundNode? {
        let eligible = nodes.filter { node in
            !node.isBuiltin
                && !node.isInfoPlaceholder
                && (policies[node.name]?.modeOverride ?? .followGlobal) != .ruleOnly
        }
        let measured = eligible
            .compactMap { n -> (FlxOutboundNode, Int)? in
                guard let rtt = n.lastRttMs, rtt > 0 else { return nil }
                return (n, rtt)
            }
            .min { $0.1 < $1.1 }
        return measured?.0 ?? eligible.first
    }

    public static func filterAndSort(
        nodes: [FlxOutboundNode],
        filterScope: FlxNodeFilterScope,
        filterValue: String? = nil,
        searchQuery: String = "",
        sortMode: FlxNodeSortMode
    ) -> [FlxOutboundNode] {
        var result = nodes.filter { !$0.isBuiltin && !$0.isInfoPlaceholder }
        switch filterScope {
        case .all: break
        case .reachable:
            result = result.filter { ($0.lastRttMs ?? 0) > 0 }
        case .region:
            if let v = filterValue, !v.isEmpty {
                result = result.filter { $0.regionIso.caseInsensitiveCompare(v) == .orderedSame }
            }
        case .proto:
            if let v = filterValue, !v.isEmpty {
                result = result.filter { $0.proto.caseInsensitiveCompare(v) == .orderedSame }
            }
        }
        let needle = searchQuery.trimmingCharacters(in: .whitespacesAndNewlines)
        if !needle.isEmpty {
            result = result.filter {
                $0.name.localizedCaseInsensitiveContains(needle)
                    || $0.regionIso.localizedCaseInsensitiveContains(needle)
                    || $0.proto.localizedCaseInsensitiveContains(needle)
            }
        }
        switch sortMode {
        case .default: return result
        case .latencyAsc:
            return result.sorted { ($0.lastRttMs ?? Int.max) < ($1.lastRttMs ?? Int.max) }
        case .nameAsc:
            return result.sorted { $0.name.localizedCaseInsensitiveCompare($1.name) == .orderedAscending }
        case .regionAsc:
            return result.sorted {
                if $0.regionIso == $1.regionIso {
                    return ($0.lastRttMs ?? Int.max) < ($1.lastRttMs ?? Int.max)
                }
                return $0.regionIso < $1.regionIso
            }
        }
    }
}
