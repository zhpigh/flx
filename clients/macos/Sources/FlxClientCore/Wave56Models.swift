// SPDX-License-Identifier: Apache-2.0

import Foundation

// MARK: - Wave 5 Self-Heal Models (`flx-heal`)

/// End-state truth for `heal.run` (never claims `.healthyVerified` before real bidirectional probe receipt).
public enum HealState: String, Equatable, Sendable {
    case pendingVerify = "pending_verify"
    case connecting = "connecting"
    case healthyVerified = "healthy_verified"
    case captivePortalAuth = "captive_portal_auth"
    case degraded = "degraded"
    case failed = "failed"

    public var isVerifiedHealthy: Bool {
        self == .healthyVerified
    }
}

/// Ordered automatic protocol escalation tier matching `flx_heal::EscalationTier`.
public enum EscalationTier: String, Equatable, Sendable {
    case direct = "direct"
    case udpQuic = "udp_quic"
    case tcpTls = "tcp_tls"
    case relay443 = "relay443"

    public static func parse(_ raw: String) -> EscalationTier? {
        switch _flxLow(raw) {
        case "direct": return .direct
        case "udp_quic", "udp": return .udpQuic
        case "tcp_tls", "tls": return .tcpTls
        case "relay443", "relay_443", "relay": return .relay443
        default: return nil
        }
    }

    public var displayLabel: String {
        switch self {
        case .direct: return "Direct"
        case .udpQuic: return "UDP/QUIC"
        case .tcpTls: return "TCP+TLS"
        case .relay443: return "443 Relay"
        }
    }
}

/// Audit record of each real probe attempt along the escalation ladder.
public struct ProbeAttemptRecord: FlxJsonDecodable, FlxTestEquatable, Identifiable {
    public let candidate: String
    public let tier: EscalationTier
    public let protocolLabel: String
    public let ok: Bool
    public let rootCause: String
    public let rttMs: UInt32?
    public let throughputKbps: UInt32?
    public let verifiedBytes: Int
    public let detail: String

    public var id: String { "\(tier.rawValue):\(candidate):\(protocolLabel)" }

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json), let t = d.optStr("tier").flatMap(EscalationTier.parse) else { return nil }
        candidate = d.reqStr("candidate"); tier = t
        protocolLabel = d.reqStr("protocol_label"); ok = d.reqBool("ok")
        rootCause = d.reqStr("root_cause"); rttMs = d.optU32("rtt_ms")
        throughputKbps = d.optU32("throughput_kbps"); verifiedBytes = d.reqInt("verified_bytes")
        detail = d.reqStr("detail")
        guard d.ok else { return nil }
    }

    public init(
        candidate: String,
        tier: EscalationTier,
        protocolLabel: String,
        ok: Bool,
        rootCause: String,
        rttMs: UInt32? = nil,
        throughputKbps: UInt32? = nil,
        verifiedBytes: Int = 0,
        detail: String
    ) {
        self.candidate = candidate
        self.tier = tier
        self.protocolLabel = protocolLabel
        self.ok = ok
        self.rootCause = rootCause
        self.rttMs = rttMs
        self.throughputKbps = throughputKbps
        self.verifiedBytes = verifiedBytes
        self.detail = detail
    }
}

/// Complete machine-readable healing report returned in `heal.run` facts (`facts.report`).
public struct HealReport: FlxJsonDecodable, FlxTestEquatable {
    public let target: String
    public let state: HealState
    public let detectedCauses: [String]
    public let winningCandidate: String?
    public let winningTier: EscalationTier?
    public let winningProtocol: String?
    public let verifiedRttMs: UInt32?
    public let verifiedThroughputKbps: UInt32?
    public let verifiedBidirectionalBytes: Int
    public let effectiveMtu: UInt16?
    public let effectiveMss: UInt16?
    public let captivePortalUrl: String?
    public let captivePortalAllowedDomain: String?
    public let killSwitchKeptArmed: Bool
    public let attempts: [ProbeAttemptRecord]

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        target = d.reqStr("target"); state = d.reqEnum("state", HealState.self, .failed)
        detectedCauses = d.reqArr("detected_causes"); winningCandidate = d.optStr("winning_candidate")
        winningTier = d.optStr("winning_tier").flatMap(EscalationTier.parse); winningProtocol = d.optStr("winning_protocol")
        verifiedRttMs = d.optU32("verified_rtt_ms"); verifiedThroughputKbps = d.optU32("verified_throughput_kbps")
        verifiedBidirectionalBytes = d.reqInt("verified_bidirectional_bytes"); effectiveMtu = d.optU16("effective_mtu")
        effectiveMss = d.optU16("effective_mss"); captivePortalUrl = d.optStr("captive_portal_url")
        captivePortalAllowedDomain = d.optStr("captive_portal_allowed_domain"); killSwitchKeptArmed = d.reqBool("kill_switch_kept_armed")
        attempts = d.reqList("attempts", ProbeAttemptRecord.self)
        guard d.ok else { return nil }
    }

    public init(
        target: String,
        state: HealState,
        detectedCauses: [String] = [],
        winningCandidate: String? = nil,
        winningTier: EscalationTier? = nil,
        winningProtocol: String? = nil,
        verifiedRttMs: UInt32? = nil,
        verifiedThroughputKbps: UInt32? = nil,
        verifiedBidirectionalBytes: Int = 0,
        effectiveMtu: UInt16? = nil,
        effectiveMss: UInt16? = nil,
        captivePortalUrl: String? = nil,
        captivePortalAllowedDomain: String? = nil,
        killSwitchKeptArmed: Bool = true,
        attempts: [ProbeAttemptRecord] = []
    ) {
        self.target = target
        self.state = state
        self.detectedCauses = detectedCauses
        self.winningCandidate = winningCandidate
        self.winningTier = winningTier
        self.winningProtocol = winningProtocol
        self.verifiedRttMs = verifiedRttMs
        self.verifiedThroughputKbps = verifiedThroughputKbps
        self.verifiedBidirectionalBytes = verifiedBidirectionalBytes
        self.effectiveMtu = effectiveMtu
        self.effectiveMss = effectiveMss
        self.captivePortalUrl = captivePortalUrl
        self.captivePortalAllowedDomain = captivePortalAllowedDomain
        self.killSwitchKeptArmed = killSwitchKeptArmed
        self.attempts = attempts
    }
}

// MARK: - Wave 5 Universal Mesh Models (`flx-mesh`)

/// End-state truth for every Mesh link (never claims Verified before real probe receipt).
public enum MeshLinkTruth: String, Equatable, Sendable {
    case pendingVerify = "pending_verify"
    case connecting = "connecting"
    case directVerified = "direct_verified"
    case relayedVerified = "relayed_verified"
    case degraded = "degraded"
    case offline = "offline"

    public var isVerified: Bool {
        self == .directVerified || self == .relayedVerified
    }
}

/// Public summary of a sovereign Ed25519 peer identity.
public struct PublicPeerIdentity: FlxJsonDecodable, FlxTestEquatable {
    public let nodeId: String
    public let pubkeyHex: String
    public let pubkeyFingerprint: String
    public let hostname: String
    public let virtualIp: String

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        nodeId = d.reqStr("node_id"); pubkeyHex = d.reqStr("pubkey_hex")
        pubkeyFingerprint = d.reqStr("pubkey_fingerprint"); hostname = d.reqStr("hostname")
        virtualIp = d.reqStr("virtual_ip")
        guard d.ok else { return nil }
    }

    public init(
        nodeId: String,
        pubkeyHex: String,
        pubkeyFingerprint: String,
        hostname: String,
        virtualIp: String
    ) {
        self.nodeId = nodeId
        self.pubkeyHex = pubkeyHex
        self.pubkeyFingerprint = pubkeyFingerprint
        self.hostname = hostname
        self.virtualIp = virtualIp
    }
}

/// Live record of a discovered or configured Mesh peer (`mesh.peers`).
public struct MeshPeerRecord: FlxJsonDecodable, FlxTestEquatable, Identifiable {
    public let identity: PublicPeerIdentity
    public let endpoints: [String]
    public let linkTruth: MeshLinkTruth
    public let lastRttMs: UInt32?
    public let advertisedSubnets: [String]

    public var id: String { identity.nodeId }

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json), let idObj = d.reqObj("identity", PublicPeerIdentity.self) else { return nil }
        identity = idObj
        endpoints = d.reqArr("endpoints"); linkTruth = d.reqEnum("link_truth", MeshLinkTruth.self, .offline)
        lastRttMs = d.optU32("last_rtt_ms"); advertisedSubnets = d.reqArr("advertised_subnets")
        guard d.ok else { return nil }
    }

    public init(
        identity: PublicPeerIdentity,
        endpoints: [String] = [],
        linkTruth: MeshLinkTruth = .pendingVerify,
        lastRttMs: UInt32? = nil,
        advertisedSubnets: [String] = []
    ) {
        self.identity = identity
        self.endpoints = endpoints
        self.linkTruth = linkTruth
        self.lastRttMs = lastRttMs
        self.advertisedSubnets = advertisedSubnets
    }
}

/// Allowed port rule inside `PortExposureAcl`.
public struct PortExposureRule: FlxJsonDecodable, FlxTestEquatable, Identifiable {
    public let port: UInt16
    public let allowedPeers: [String]
    public let requirePeerSignature: Bool
    public let label: String

    public var id: UInt16 { port }

    /// High-risk local control ports denied by default by `flx_mesh::HIGH_RISK_DEFAULT_DENIED_PORTS`.
    public static let highRiskDefaultDeniedPorts: Set<UInt16> = [22, 2375, 6443, 17320]

    public var isHighRiskPort: Bool {
        Self.highRiskDefaultDeniedPorts.contains(port)
    }

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        port = d.reqU16("port"); allowedPeers = d.reqArr("allowed_peers")
        requirePeerSignature = d.reqBool("require_peer_signature"); label = d.reqStr("label")
        guard d.ok else { return nil }
    }

    public init(
        port: UInt16,
        allowedPeers: [String] = [],
        requirePeerSignature: Bool = true,
        label: String
    ) {
        self.port = port
        self.allowedPeers = allowedPeers
        self.requirePeerSignature = requirePeerSignature
        self.label = label
    }
}

/// Advertised LAN subnet routed through a Mesh gateway peer (`Subnet Router`).
public struct SubnetRoute: FlxJsonDecodable, FlxTestEquatable, Identifiable {
    public let cidr: String
    public let gatewayPeerId: String
    public let metric: UInt16
    public let verified: Bool

    public var id: String { "\(cidr)->\(gatewayPeerId)" }

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        cidr = d.reqStr("cidr"); gatewayPeerId = d.reqStr("gateway_peer_id")
        metric = d.reqU16("metric"); verified = d.reqBool("verified")
        guard d.ok else { return nil }
    }

    public init(cidr: String, gatewayPeerId: String, metric: UInt16 = 10, verified: Bool = false) {
        self.cidr = cidr
        self.gatewayPeerId = gatewayPeerId
        self.metric = metric
        self.verified = verified
    }
}

/// Encrypted Exit Node configuration (`flx_mesh::ExitNodeConfig`).
public struct ExitNodeConfig: FlxJsonDecodable, FlxTestEquatable {
    public let peerId: String
    public let allowLanAccess: Bool
    public let state: MeshLinkTruth

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        peerId = d.reqStr("peer_id"); allowLanAccess = d.reqBool("allow_lan_access")
        state = d.reqEnum("state", MeshLinkTruth.self, .offline)
        guard d.ok else { return nil }
    }

    public init(peerId: String, allowLanAccess: Bool = true, state: MeshLinkTruth = .pendingVerify) {
        self.peerId = peerId
        self.allowLanAccess = allowLanAccess
        self.state = state
    }
}

/// Read-only status snapshot emitted by `mesh.status` (`facts.mesh`).
public struct MeshStatusSnapshot: FlxJsonDecodable, FlxTestEquatable {
    public let networkName: String
    public let magicDnsSuffix: String
    public let localNodeId: String
    public let localPubkeyFingerprint: String
    public let localVirtualIp: String
    public let overallTruth: MeshLinkTruth
    public let activeInterface: String
    public let suppressedLinkFlickers: UInt64
    public let peerCount: Int
    public let exposedPorts: [PortExposureRule]
    public let subnetRoutes: [SubnetRoute]
    public let exitNode: ExitNodeConfig?

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        networkName = d.reqStr("network_name"); magicDnsSuffix = d.reqStr("magic_dns_suffix")
        localNodeId = d.reqStr("local_node_id"); localPubkeyFingerprint = d.reqStr("local_pubkey_fingerprint")
        localVirtualIp = d.reqStr("local_virtual_ip"); overallTruth = d.reqEnum("overall_truth", MeshLinkTruth.self, .offline)
        activeInterface = d.reqStr("active_interface"); suppressedLinkFlickers = d.reqU64("suppressed_link_flickers")
        peerCount = d.reqInt("peer_count"); exposedPorts = d.reqList("exposed_ports", PortExposureRule.self)
        subnetRoutes = d.reqList("subnet_routes", SubnetRoute.self); exitNode = d.optObj("exit_node", ExitNodeConfig.self)
        guard d.ok else { return nil }
    }

    public init(
        networkName: String,
        magicDnsSuffix: String,
        localNodeId: String,
        localPubkeyFingerprint: String,
        localVirtualIp: String,
        overallTruth: MeshLinkTruth,
        activeInterface: String = "en0",
        suppressedLinkFlickers: UInt64 = 0,
        peerCount: Int = 0,
        exposedPorts: [PortExposureRule] = [],
        subnetRoutes: [SubnetRoute] = [],
        exitNode: ExitNodeConfig? = nil
    ) {
        self.networkName = networkName
        self.magicDnsSuffix = magicDnsSuffix
        self.localNodeId = localNodeId
        self.localPubkeyFingerprint = localPubkeyFingerprint
        self.localVirtualIp = localVirtualIp
        self.overallTruth = overallTruth
        self.activeInterface = activeInterface
        self.suppressedLinkFlickers = suppressedLinkFlickers
        self.peerCount = peerCount
        self.exposedPorts = exposedPorts
        self.subnetRoutes = subnetRoutes
        self.exitNode = exitNode
    }
}
