// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 18B TV models shared by Apple TV (tvOS) and aligned 1:1 with Android TV &
/// `contracts/rpc-contract-vectors.json`:
/// - Pure 2-mode foreground switch (`rule` | `global`)
/// - Pinned `Auto Select (Fastest)` (`auto:fastest`) skipping info banner placeholder nodes
/// - Decoupled sort/filter & remote D-pad action menu (zero bare trash icons)
/// - 4-layer rules + `rules.test` attribution + per-node `allow_only` / `direct_bypass`
/// - Permanent pairing QR + short code (`ttl_secs: 0`, `pair.regenerate`, first-time approval,
///   relay URL hidden by default) + 3-state device lifecycle + borrow egress + subscription sovereignty.
public enum FlxTvRoutingMode: String, Codable, CaseIterable, Equatable, Sendable, Identifiable {
    case rule
    case global
    case direct

    public var id: String { rawValue }
    public static let uiModes: [FlxTvRoutingMode] = [.rule, .global]

    public static func normalizeForeground(_ raw: String) -> FlxTvRoutingMode {
        raw.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() == "global" ? .global : .rule
    }
}

public enum FlxTvMatchedLayer: String, Codable, CaseIterable, Equatable, Sendable {
    case antiSelfLockout = "anti_self_lockout"
    case nodePolicy = "node_policy"
    case userRule = "user_rule"
    case globalDefault = "global_default"
}

public enum FlxTvDeviceState: String, Codable, Equatable, Sendable {
    case pendingApproval = "pending_approval"
    case connected
    case disconnected
}

public enum FlxTvSubShareDecision: String, Codable, CaseIterable, Equatable, Sendable {
    case nodesOnly = "nodes_only"
    case full
    case reject
}

public struct FlxTvNode: Codable, Equatable, Sendable, Identifiable {
    public let name: String
    public let server: String
    public let port: UInt16
    public let proto: String
    public let regionIso: String
    public let lastRttMs: Int?
    public let isInfoNode: Bool
    public let modeOverride: String

    public var id: String { name }

    public var isInfoPlaceholder: Bool {
        let lower = name.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        if lower == "direct" || lower == "reject" { return false }
        if isInfoNode || port == 0 { return true }
        let s = server.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        if s.isEmpty || s == "localhost" || s.hasPrefix("127.") || s.hasPrefix("0.") || s.hasPrefix("198.18.") || s.hasPrefix("198.19.") {
            return true
        }
        let kws = ["traffic reset", "expire", "remaining", "剩余流量", "套餐到期", "官网", "公告", "续费", "gb|", "gb/"]
        let compact = String(lower.filter { !$0.isWhitespace })
        return kws.contains { lower.contains($0) || compact.contains($0) }
    }

    public init(
        name: String,
        server: String,
        port: UInt16,
        proto: String,
        regionIso: String,
        lastRttMs: Int?,
        isInfoNode: Bool = false,
        modeOverride: String = "follow_global"
    ) {
        self.name = name
        self.server = server
        self.port = port
        self.proto = proto
        self.regionIso = regionIso
        self.lastRttMs = lastRttMs
        self.isInfoNode = isInfoNode
        self.modeOverride = modeOverride
    }
}

public struct FlxTvPeer: Codable, Equatable, Sendable, Identifiable {
    public let id: String
    public let displayName: String
    public let medium: String
    public var rttMs: Int?
    public var state: FlxTvDeviceState
    public let isMyDevice: Bool
    public var borrowedAsEgress: Bool

    public init(
        id: String,
        displayName: String,
        medium: String,
        rttMs: Int?,
        state: FlxTvDeviceState,
        isMyDevice: Bool,
        borrowedAsEgress: Bool = false
    ) {
        self.id = id
        self.displayName = displayName
        self.medium = medium
        self.rttMs = rttMs
        self.state = state
        self.isMyDevice = isMyDevice
        self.borrowedAsEgress = borrowedAsEgress
    }
}

public struct FlxTvPermanentPair: Codable, Equatable, Sendable {
    public let uri: String
    public let routingTag: String
    public let ttlSecs: Int
    public let permanent: Bool
    public var showAdvancedRelay: Bool

    public var shortCode: String {
        let clean = String(routingTag.uppercased().filter { $0.isLetter || $0.isNumber }.prefix(8))
        guard clean.count > 4 else { return clean }
        let idx = clean.index(clean.startIndex, offsetBy: 4)
        return "\(clean[..<idx])-\(clean[idx...])"
    }

    public init(uri: String, routingTag: String, ttlSecs: Int = 0, permanent: Bool = true, showAdvancedRelay: Bool = false) {
        self.uri = uri
        self.routingTag = routingTag
        self.ttlSecs = ttlSecs
        self.permanent = permanent
        self.showAdvancedRelay = showAdvancedRelay
    }
}

public final class FlxTvViewModel: ObservableObject {
    public static let autoFastestOutbound = "auto:fastest"

    @Published public var connected: Bool = false
    @Published public var mode: FlxTvRoutingMode = .rule
    @Published public var selectedOutbound: String = FlxTvViewModel.autoFastestOutbound
    @Published public var sortByLatency: Bool = true
    @Published public var filterRegion: String = "ALL"
    @Published public var nodes: [FlxTvNode]
    @Published public var peers: [FlxTvPeer]
    @Published public var pairCode: FlxTvPermanentPair
    @Published public var lastRuleAttributionLayer: FlxTvMatchedLayer = .globalDefault
    @Published public var subscriptionSummaryOnly: Bool = true
    @Published public var lanRetestHealthy: Bool = true

    public init() {
        self.nodes = [
            FlxTvNode(name: "JP-Tokyo-01", server: "203.0.113.10", port: 443, proto: "VLESS", regionIso: "JP", lastRttMs: 36),
            FlxTvNode(name: "SG-Marina-01", server: "203.0.113.11", port: 443, proto: "Hysteria2", regionIso: "SG", lastRttMs: 26),
            FlxTvNode(name: "US-West-01", server: "203.0.113.12", port: 443, proto: "VLESS", regionIso: "US", lastRttMs: 112)
        ]
        self.peers = [
            FlxTvPeer(id: "peer-mac", displayName: "Living Room Mac", medium: "lan_direct", rttMs: 2, state: .connected, isMyDevice: true, borrowedAsEgress: false)
        ]
        self.pairCode = FlxTvPermanentPair(uri: "flx://pair?tag=TV84K2M9&permanent=1", routingTag: "TV84K2M9")
    }

    public var fastestNode: FlxTvNode? {
        let eligible = nodes.filter { !$0.isInfoPlaceholder && $0.modeOverride != "rule_only" }
        return eligible
            .compactMap { n -> (FlxTvNode, Int)? in
                guard let rtt = n.lastRttMs, rtt > 0 else { return nil }
                return (n, rtt)
            }
            .min { $0.1 < $1.1 }?.0 ?? eligible.first
    }

    public var visibleNodes: [FlxTvNode] {
        var list = nodes.filter { !$0.isInfoPlaceholder }
        if filterRegion != "ALL" {
            list = list.filter { $0.regionIso == filterRegion }
        }
        if sortByLatency {
            list.sort { ($0.lastRttMs ?? Int.max) < ($1.lastRttMs ?? Int.max) }
        }
        return list
    }

    public func switchMode(_ next: FlxTvRoutingMode) {
        mode = FlxTvRoutingMode.normalizeForeground(next.rawValue)
    }

    public func selectAutoFastest() {
        selectedOutbound = Self.autoFastestOutbound
    }

    public func borrowPeerEgress(peerId: String) {
        for idx in peers.indices {
            peers[idx].borrowedAsEgress = (peers[idx].id == peerId)
        }
        if let peer = peers.first(where: { $0.id == peerId }) {
            selectedOutbound = "mesh:\(peer.id)"
        }
    }

    public func disconnectPeerKeepRecord(peerId: String) {
        guard let idx = peers.firstIndex(where: { $0.id == peerId }) else { return }
        peers[idx].state = .disconnected
        peers[idx].rttMs = nil
        peers[idx].borrowedAsEgress = false
    }

    public func reconnectPeer(peerId: String) {
        guard let idx = peers.firstIndex(where: { $0.id == peerId }) else { return }
        peers[idx].state = .connected
        peers[idx].rttMs = 3
    }

    public func forgetPeer(peerId: String) {
        peers.removeAll { $0.id == peerId }
    }

    public func regeneratePermanentPair(newTag: String = "TV99P4Q2") {
        pairCode = FlxTvPermanentPair(
            uri: "flx://pair?tag=\(newTag)&permanent=1",
            routingTag: newTag,
            ttlSecs: 0,
            permanent: true,
            showAdvancedRelay: pairCode.showAdvancedRelay
        )
    }

    public func buildRpcPayload(method: String, extra: [String: Any] = [:]) -> String {
        var params: [String: Any] = ["actor_kind": "human", "actor_id": "tvos-app", "trust": "trusted_user"]
        for (k, v) in extra { params[k] = v }
        let body: [String: Any] = ["jsonrpc": "2.0", "id": 1, "method": method, "params": params]
        guard let data = try? JSONSerialization.data(withJSONObject: body, options: [.sortedKeys]),
              let str = String(data: data, encoding: .utf8) else { return "{}" }
        return str
    }
}
