// SPDX-License-Identifier: Apache-2.0

import Foundation

// MARK: - Wave 5 Self-Heal Models (`flx-heal`)

/// End-state truth for `heal.run` (never claims `.healthyVerified` before real bidirectional probe receipt).
public enum HealState: String, Decodable, Equatable, Sendable {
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
public enum EscalationTier: String, Decodable, Equatable, Sendable {
    case direct = "direct"
    case udpQuic = "udp_quic"
    case tcpTls = "tcp_tls"
    case relay443 = "relay443"

    public init(from decoder: Decoder) throws {
        let container = try decoder.singleValueContainer()
        let raw = try container.decode(String.self).lowercased()
        switch raw {
        case "direct": self = .direct
        case "udp_quic", "udp": self = .udpQuic
        case "tcp_tls", "tls": self = .tcpTls
        case "relay443", "relay_443", "relay": self = .relay443
        default:
            throw DecodingError.dataCorruptedError(
                in: container,
                debugDescription: "Unknown EscalationTier: \(raw)"
            )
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
public struct ProbeAttemptRecord: Decodable, Equatable, Sendable, Identifiable {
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

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        candidate = try c.req("candidate"); tier = try c.req("tier")
        protocolLabel = try c.req("protocol_label"); ok = try c.req("ok")
        rootCause = try c.req("root_cause"); rttMs = try c.opt("rtt_ms")
        throughputKbps = try c.opt("throughput_kbps"); verifiedBytes = try c.req("verified_bytes")
        detail = try c.req("detail")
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
public struct HealReport: Decodable, Equatable, Sendable {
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

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        target = try c.req("target"); state = try c.req("state")
        detectedCauses = try c.req("detected_causes"); winningCandidate = try c.opt("winning_candidate")
        winningTier = try c.opt("winning_tier"); winningProtocol = try c.opt("winning_protocol")
        verifiedRttMs = try c.opt("verified_rtt_ms"); verifiedThroughputKbps = try c.opt("verified_throughput_kbps")
        verifiedBidirectionalBytes = try c.req("verified_bidirectional_bytes"); effectiveMtu = try c.opt("effective_mtu")
        effectiveMss = try c.opt("effective_mss"); captivePortalUrl = try c.opt("captive_portal_url")
        captivePortalAllowedDomain = try c.opt("captive_portal_allowed_domain"); killSwitchKeptArmed = try c.req("kill_switch_kept_armed")
        attempts = try c.req("attempts")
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
public enum MeshLinkTruth: String, Decodable, Equatable, Sendable {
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
public struct PublicPeerIdentity: Decodable, Equatable, Sendable {
    public let nodeId: String
    public let pubkeyHex: String
    public let pubkeyFingerprint: String
    public let hostname: String
    public let virtualIp: String

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        nodeId = try c.req("node_id"); pubkeyHex = try c.req("pubkey_hex")
        pubkeyFingerprint = try c.req("pubkey_fingerprint"); hostname = try c.req("hostname")
        virtualIp = try c.req("virtual_ip")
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
public struct MeshPeerRecord: Decodable, Equatable, Sendable, Identifiable {
    public let identity: PublicPeerIdentity
    public let endpoints: [String]
    public let linkTruth: MeshLinkTruth
    public let lastRttMs: UInt32?
    public let advertisedSubnets: [String]

    public var id: String { identity.nodeId }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        identity = try c.req("identity"); endpoints = try c.req("endpoints")
        linkTruth = try c.req("link_truth"); lastRttMs = try c.opt("last_rtt_ms")
        advertisedSubnets = try c.req("advertised_subnets")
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
public struct PortExposureRule: Decodable, Equatable, Sendable, Identifiable {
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

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        port = try c.req("port"); allowedPeers = try c.req("allowed_peers")
        requirePeerSignature = try c.req("require_peer_signature"); label = try c.req("label")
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
public struct SubnetRoute: Decodable, Equatable, Sendable, Identifiable {
    public let cidr: String
    public let gatewayPeerId: String
    public let metric: UInt16
    public let verified: Bool

    public var id: String { "\(cidr)->\(gatewayPeerId)" }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        cidr = try c.req("cidr"); gatewayPeerId = try c.req("gateway_peer_id")
        metric = try c.req("metric"); verified = try c.req("verified")
    }

    public init(cidr: String, gatewayPeerId: String, metric: UInt16 = 10, verified: Bool = false) {
        self.cidr = cidr
        self.gatewayPeerId = gatewayPeerId
        self.metric = metric
        self.verified = verified
    }
}

/// Encrypted Exit Node configuration (`flx_mesh::ExitNodeConfig`).
public struct ExitNodeConfig: Decodable, Equatable, Sendable {
    public let peerId: String
    public let allowLanAccess: Bool
    public let state: MeshLinkTruth

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        peerId = try c.req("peer_id"); allowLanAccess = try c.req("allow_lan_access")
        state = try c.req("state")
    }

    public init(peerId: String, allowLanAccess: Bool = true, state: MeshLinkTruth = .pendingVerify) {
        self.peerId = peerId
        self.allowLanAccess = allowLanAccess
        self.state = state
    }
}

/// Read-only status snapshot emitted by `mesh.status` (`facts.mesh`).
public struct MeshStatusSnapshot: Decodable, Equatable, Sendable {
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

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        networkName = try c.req("network_name"); magicDnsSuffix = try c.req("magic_dns_suffix")
        localNodeId = try c.req("local_node_id"); localPubkeyFingerprint = try c.req("local_pubkey_fingerprint")
        localVirtualIp = try c.req("local_virtual_ip"); overallTruth = try c.req("overall_truth")
        activeInterface = try c.req("active_interface"); suppressedLinkFlickers = try c.req("suppressed_link_flickers")
        peerCount = try c.req("peer_count"); exposedPorts = try c.req("exposed_ports")
        subnetRoutes = try c.req("subnet_routes"); exitNode = try c.opt("exit_node")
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
