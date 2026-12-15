// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Active sub-view inside the Mesh inspector tab.
public enum MeshSubTab: String, CaseIterable, Identifiable, Sendable {
    case liquid
    case peersHeal

    public var id: String { rawValue }
}

/// Sovereignty policy governing whether this device shares verified internet egress (`ShareEgressPolicy`).
public enum ShareEgressPolicy: String, Decodable, CaseIterable, Identifiable, Equatable, Sendable {
    case auto
    case always
    case off

    public var id: String { rawValue }

    public var copyKey: String {
        "liquid.share.\(rawValue)"
    }
}

/// Strict End-State Truth for Liquid Mesh egress paths (`EgressTruth`).
/// Green indicator is permitted ONLY when `self == .verified`.
public enum EgressTruth: String, Decodable, Equatable, Sendable {
    case verified
    case degraded
    case unreachable

    public var isVerified: Bool {
        self == .verified
    }

    public var copyKey: String {
        "liquid.truth.\(rawValue)"
    }
}

/// Selected route family emitted by `LiquidMeshEngine` (`LiquidRouteKind`).
public enum LiquidRouteKind: String, Decodable, Equatable, Sendable {
    case localDirect = "local_direct"
    case peerSingleHopEgress = "peer_single_hop_egress"
    case peerMultiHopCascade = "peer_multi_hop_cascade"
    case upstreamProxy = "upstream_proxy"
    case pinnedBypass = "pinned_bypass"
    case unreachable = "unreachable"

    public init(from decoder: Decoder) throws {
        let container = try decoder.singleValueContainer()
        let raw = try container.decode(String.self)
        switch raw {
        case "local_direct", "direct_local":
            self = .localDirect
        case "peer_single_hop_egress", "peer_single_hop":
            self = .peerSingleHopEgress
        case "peer_multi_hop_cascade":
            self = .peerMultiHopCascade
        case "upstream_proxy":
            self = .upstreamProxy
        case "pinned_bypass":
            self = .pinnedBypass
        default:
            self = .unreachable
        }
    }

    public var copyKey: String {
        "liquid.kind.\(rawValue)"
    }
}

/// Physical/overlay bearer medium on a Liquid Mesh hop (`LiquidMedium`).
public enum LiquidMedium: String, Decodable, Equatable, Sendable {
    case lanDirect = "lan_direct"
    case ipv6Direct = "ipv6_direct"
    case p2pUdp = "p2p_udp"
    case peerRelay = "peer_relay"
    case relay443 = "relay443"

    public init(from decoder: Decoder) throws {
        let container = try decoder.singleValueContainer()
        let raw = try container.decode(String.self)
        if raw == "relay_443" {
            self = .relay443
        } else if let value = LiquidMedium(rawValue: raw) {
            self = value
        } else {
            self = .p2pUdp
        }
    }
}

/// Canonical QoS traffic classes matching `contracts/rpc-contract-vectors.json`.
public enum QosClass: String, Decodable, CaseIterable, Identifiable, Equatable, Sendable {
    case controlTunnel = "control_tunnel"
    case objectStream = "object_stream"
    case realtimeAv = "realtime_av"
    case signaling = "signaling"
    case spatialSensor = "spatial_sensor"
    case databaseLongLived = "database_long_lived"
    case bulk = "bulk"

    public var id: String { rawValue }

    /// Primary UI quick-pick QoS classes kept compact for desktop & mobile panels.
    public static let quickPicks: [QosClass] = [
        .controlTunnel,
        .objectStream,
        .realtimeAv,
        .bulk
    ]

    public var wireRequestParam: String {
        switch self {
        case .signaling: return "Signaling"
        case .realtimeAv: return "RealtimeAv"
        case .spatialSensor: return "SpatialSensor"
        case .controlTunnel: return "ControlTunnel"
        case .databaseLongLived: return "DatabaseLongLived"
        case .objectStream: return "ObjectStream"
        case .bulk: return "Bulk"
        }
    }

    public var shortLabel: String {
        switch self {
        case .controlTunnel: return "Control"
        case .objectStream: return "Stream"
        case .realtimeAv: return "Realtime"
        case .signaling: return "Signal"
        case .spatialSensor: return "Sensor"
        case .databaseLongLived: return "DB"
        case .bulk: return "Bulk"
        }
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.singleValueContainer()
        let raw = try container.decode(String.self)
        switch raw {
        case "signaling", "Signaling": self = .signaling
        case "realtime_av", "RealtimeAv": self = .realtimeAv
        case "spatial_sensor", "SpatialSensor": self = .spatialSensor
        case "control_tunnel", "ControlTunnel": self = .controlTunnel
        case "database_long_lived", "DatabaseLongLived": self = .databaseLongLived
        case "object_stream", "ObjectStream": self = .objectStream
        case "bulk", "Bulk": self = .bulk
        default: self = .controlTunnel
        }
    }
}

/// Snapshot returned in `facts.liquid` by `liquid.status` and `liquid.policy`.
public struct LiquidStatusSnapshot: Decodable, Equatable, Sendable {
    public let localNodeId: String
    public let shareEgress: ShareEgressPolicy
    public let pairedNodesCount: Int
    public let verifiedEgressCount: Int
    public let activeEdgesCount: Int
    public let activeRouteCacheCount: Int
    public let activePinsCount: Int
    public let hysteresisHolds: UInt64
    public let routeSwitches: UInt64
    public let endStateTruth: EgressTruth

    enum CodingKeys: String, CodingKey {
        case localNodeId = "local_node_id"
        case shareEgress = "share_egress"
        case pairedNodesCount = "paired_nodes_count"
        case verifiedEgressCount = "verified_egress_count"
        case activeEdgesCount = "active_edges_count"
        case activeRouteCacheCount = "active_route_cache_count"
        case activePinsCount = "active_pins_count"
        case hysteresisHolds = "hysteresis_holds"
        case routeSwitches = "route_switches"
        case endStateTruth = "end_state_truth"
    }

    public init(
        localNodeId: String,
        shareEgress: ShareEgressPolicy,
        pairedNodesCount: Int,
        verifiedEgressCount: Int,
        activeEdgesCount: Int,
        activeRouteCacheCount: Int,
        activePinsCount: Int,
        hysteresisHolds: UInt64,
        routeSwitches: UInt64,
        endStateTruth: EgressTruth
    ) {
        self.localNodeId = localNodeId
        self.shareEgress = shareEgress
        self.pairedNodesCount = pairedNodesCount
        self.verifiedEgressCount = verifiedEgressCount
        self.activeEdgesCount = activeEdgesCount
        self.activeRouteCacheCount = activeRouteCacheCount
        self.activePinsCount = activePinsCount
        self.hysteresisHolds = hysteresisHolds
        self.routeSwitches = routeSwitches
        self.endStateTruth = endStateTruth
    }
}

/// Evaluated candidate path included for explainability in `LiquidRouteDecision`.
public struct LiquidAlternative: Decodable, Equatable, Sendable {
    public let kind: LiquidRouteKind
    public let hops: [String]
    public let score: UInt64
    public let estimatedRttMs: UInt32
    public let estimatedJitterMs: UInt32
    public let estimatedThroughputKbps: UInt32
    public let rejectedReason: String?

    enum CodingKeys: String, CodingKey {
        case kind
        case hops
        case score
        case estimatedRttMs = "estimated_rtt_ms"
        case estimatedJitterMs = "estimated_jitter_ms"
        case estimatedThroughputKbps = "estimated_throughput_kbps"
        case rejectedReason = "rejected_reason"
    }

    public init(
        kind: LiquidRouteKind,
        hops: [String],
        score: UInt64,
        estimatedRttMs: UInt32,
        estimatedJitterMs: UInt32,
        estimatedThroughputKbps: UInt32,
        rejectedReason: String? = nil
    ) {
        self.kind = kind
        self.hops = hops
        self.score = score
        self.estimatedRttMs = estimatedRttMs
        self.estimatedJitterMs = estimatedJitterMs
        self.estimatedThroughputKbps = estimatedThroughputKbps
        self.rejectedReason = rejectedReason
    }
}

/// Explainable per-destination decision returned in `facts.decision` by `liquid.route`.
public struct LiquidRouteDecision: Decodable, Equatable, Sendable {
    public let target: String
    public let qosClass: QosClass
    public let selectedKind: LiquidRouteKind
    public let hops: [String]
    public let estimatedRttMs: UInt32
    public let estimatedJitterMs: UInt32
    public let estimatedThroughputKbps: UInt32
    public let endStateTruth: EgressTruth
    public let reasonCode: String
    public let alternativesConsidered: [LiquidAlternative]

    enum CodingKeys: String, CodingKey {
        case target
        case qosClass = "qos_class"
        case selectedKind = "selected_kind"
        case hops
        case estimatedRttMs = "estimated_rtt_ms"
        case estimatedJitterMs = "estimated_jitter_ms"
        case estimatedThroughputKbps = "estimated_throughput_kbps"
        case endStateTruth = "end_state_truth"
        case reasonCode = "reason_code"
        case alternativesConsidered = "alternatives_considered"
    }

    public init(
        target: String,
        qosClass: QosClass,
        selectedKind: LiquidRouteKind,
        hops: [String],
        estimatedRttMs: UInt32,
        estimatedJitterMs: UInt32,
        estimatedThroughputKbps: UInt32,
        endStateTruth: EgressTruth,
        reasonCode: String,
        alternativesConsidered: [LiquidAlternative] = []
    ) {
        self.target = target
        self.qosClass = qosClass
        self.selectedKind = selectedKind
        self.hops = hops
        self.estimatedRttMs = estimatedRttMs
        self.estimatedJitterMs = estimatedJitterMs
        self.estimatedThroughputKbps = estimatedThroughputKbps
        self.endStateTruth = endStateTruth
        self.reasonCode = reasonCode
        self.alternativesConsidered = alternativesConsidered
    }
}

/// Permanent or timed pairing credential returned by `pair.create` / `pair.regenerate`.
/// L-014 Security Invariant: plaintext URI stays in memory ONLY; `debugDescription` redacts it.
public struct PairCreateResult: Decodable, Equatable, Sendable, CustomDebugStringConvertible {
    public let stateVersion: UInt64; public let uri: String
    public let pairLink, qrPayload, shortCode: String?
    public let relayUrl, pubkeyHex, pubkeyFingerprint, tokenFingerprintSha256, routingTag: String
    public let pairEpoch: UInt64?; public let neverExpires: Bool?
    public let expiresAt, ttlSecs: UInt64
    public let zeroAuditPlaintext, authDomainSeparated: Bool

    enum CodingKeys: String, CodingKey {
        case stateVersion = "state_version", uri, pairLink = "pair_link", qrPayload = "qr_payload"
        case shortCode = "short_code", relayUrl = "relay_url", pubkeyHex = "pubkey_hex"
        case pubkeyFingerprint = "pubkey_fingerprint", tokenFingerprintSha256 = "token_fingerprint_sha256"
        case routingTag = "routing_tag", pairEpoch = "pair_epoch", neverExpires = "never_expires"
        case expiresAt = "expires_at", ttlSecs = "ttl_secs"
        case zeroAuditPlaintext = "zero_audit_plaintext", authDomainSeparated = "auth_domain_separated"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        stateVersion = (try? c.decode(UInt64.self, forKey: .stateVersion)) ?? 0
        uri = try c.decode(String.self, forKey: .uri)
        pairLink = try? c.decode(String.self, forKey: .pairLink)
        qrPayload = try? c.decode(String.self, forKey: .qrPayload)
        shortCode = try? c.decode(String.self, forKey: .shortCode)
        relayUrl = (try? c.decode(String.self, forKey: .relayUrl)) ?? ""
        pubkeyHex = (try? c.decode(String.self, forKey: .pubkeyHex)) ?? ""
        pubkeyFingerprint = (try? c.decode(String.self, forKey: .pubkeyFingerprint)) ?? ""
        tokenFingerprintSha256 = (try? c.decode(String.self, forKey: .tokenFingerprintSha256)) ?? ""
        routingTag = (try? c.decode(String.self, forKey: .routingTag)) ?? ""
        pairEpoch = try? c.decode(UInt64.self, forKey: .pairEpoch)
        neverExpires = try? c.decode(Bool.self, forKey: .neverExpires)
        expiresAt = (try? c.decode(UInt64.self, forKey: .expiresAt)) ?? 0
        ttlSecs = (try? c.decode(UInt64.self, forKey: .ttlSecs)) ?? 0
        zeroAuditPlaintext = (try? c.decode(Bool.self, forKey: .zeroAuditPlaintext)) ?? true
        authDomainSeparated = (try? c.decode(Bool.self, forKey: .authDomainSeparated)) ?? true
    }

    public var effectivePairLink: String { (pairLink?.isEmpty == false) ? pairLink! : uri }
    public var effectiveQrPayload: String { (qrPayload?.isEmpty == false) ? qrPayload! : uri }
    public var isPermanent: Bool { neverExpires == true || (expiresAt == 0 && ttlSecs == 0) }
    public var shortTokenFingerprint: String { "fp:\(tokenFingerprintSha256.prefix(16))" }
    public var debugDescription: String {
        "PairCreateResult(relayUrl: \(relayUrl), tokenFingerprint: \(shortTokenFingerprint), expiresAt: \(expiresAt), uri: <redacted>)"
    }

    public init(
        stateVersion: UInt64, uri: String, relayUrl: String, pubkeyHex: String, pubkeyFingerprint: String,
        tokenFingerprintSha256: String, routingTag: String, expiresAt: UInt64, ttlSecs: UInt64,
        zeroAuditPlaintext: Bool = true, authDomainSeparated: Bool = true,
        pairLink: String? = nil, qrPayload: String? = nil, shortCode: String? = nil,
        pairEpoch: UInt64? = nil, neverExpires: Bool? = nil
    ) {
        self.stateVersion = stateVersion; self.uri = uri; self.pairLink = pairLink; self.qrPayload = qrPayload
        self.shortCode = shortCode; self.relayUrl = relayUrl; self.pubkeyHex = pubkeyHex
        self.pubkeyFingerprint = pubkeyFingerprint; self.tokenFingerprintSha256 = tokenFingerprintSha256
        self.routingTag = routingTag; self.pairEpoch = pairEpoch; self.neverExpires = neverExpires
        self.expiresAt = expiresAt; self.ttlSecs = ttlSecs
        self.zeroAuditPlaintext = zeroAuditPlaintext; self.authDomainSeparated = authDomainSeparated
    }
}

/// Domain-separated pairing metadata returned by `pair.inspect` (permanent URI + `FLX-XXXX-XXXX` short code).
public struct PairInspectResult: Decodable, Equatable, Sendable {
    public let stateVersion: UInt64; public let valid: Bool
    public let codeKind: String?; public let shortCode: String?; public let neverExpires: Bool?
    public let relayUrl: String; public let pubkeyHex: String; public let pubkeyFingerprint: String
    public let tokenFingerprintSha256: String; public let routingTag: String
    public let expiresAt: UInt64; public let expiresInSecs: UInt64; public let authDomainSeparated: Bool

    enum CodingKeys: String, CodingKey {
        case stateVersion = "state_version", valid, codeKind = "code_kind", shortCode = "short_code"
        case neverExpires = "never_expires", relayUrl = "relay_url", pubkeyHex = "pubkey_hex"
        case pubkeyFingerprint = "pubkey_fingerprint", tokenFingerprintSha256 = "token_fingerprint_sha256"
        case routingTag = "routing_tag", expiresAt = "expires_at", expiresInSecs = "expires_in_secs"
        case authDomainSeparated = "auth_domain_separated"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        stateVersion = (try? c.decode(UInt64.self, forKey: .stateVersion)) ?? 0
        valid = (try? c.decode(Bool.self, forKey: .valid)) ?? false
        codeKind = try? c.decode(String.self, forKey: .codeKind)
        shortCode = try? c.decode(String.self, forKey: .shortCode)
        neverExpires = try? c.decode(Bool.self, forKey: .neverExpires)
        relayUrl = (try? c.decode(String.self, forKey: .relayUrl)) ?? ""
        pubkeyHex = (try? c.decode(String.self, forKey: .pubkeyHex)) ?? ""
        pubkeyFingerprint = (try? c.decode(String.self, forKey: .pubkeyFingerprint)) ?? ""
        tokenFingerprintSha256 = (try? c.decode(String.self, forKey: .tokenFingerprintSha256)) ?? ""
        routingTag = (try? c.decode(String.self, forKey: .routingTag)) ?? ""
        expiresAt = (try? c.decode(UInt64.self, forKey: .expiresAt)) ?? 0
        expiresInSecs = (try? c.decode(UInt64.self, forKey: .expiresInSecs)) ?? 0
        authDomainSeparated = (try? c.decode(Bool.self, forKey: .authDomainSeparated)) ?? true
    }
}
