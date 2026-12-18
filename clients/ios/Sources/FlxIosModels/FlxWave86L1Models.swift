// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 83-85 capability summary decoded from `flx_ffi_l1_summary_json()`.
public struct FlxProtocolLadderSummary: Codable, Equatable, Sendable {
    public let tiers: [String]
    public let defaultTier: String
    public let strictHoldSupported: Bool

    enum CodingKeys: String, CodingKey {
        case tiers
        case defaultTier = "default_tier"
        case strictHoldSupported = "strict_hold_supported"
    }

    public init(tiers: [String], defaultTier: String, strictHoldSupported: Bool) {
        self.tiers = tiers
        self.defaultTier = defaultTier
        self.strictHoldSupported = strictHoldSupported
    }
}

public struct FlxPqHybridSummary: Codable, Equatable, Sendable {
    public let enabled: Bool
    public let suite: String
    public let label: String
    public let standard: String
    public let wireKeyShareBytes: Int
    public let antiDowngrade: Bool

    enum CodingKeys: String, CodingKey {
        case enabled, suite, label, standard
        case wireKeyShareBytes = "wire_key_share_bytes"
        case antiDowngrade = "anti_downgrade"
    }
}

public struct FlxL1ObservabilitySummary: Codable, Equatable, Sendable {
    public let activeTunnels: Bool
    public let splitDns: Bool
    public let zeroFake0msProbe: Bool

    enum CodingKeys: String, CodingKey {
        case activeTunnels = "active_tunnels"
        case splitDns = "split_dns"
        case zeroFake0msProbe = "zero_fake_0ms_probe"
    }

    public init(activeTunnels: Bool, splitDns: Bool, zeroFake0msProbe: Bool) {
        self.activeTunnels = activeTunnels
        self.splitDns = splitDns
        self.zeroFake0msProbe = zeroFake0msProbe
    }
}

public struct FlxMultipathDtnSummary: Codable, Equatable, Sendable {
    public let enabled: Bool
    public let roamTargetMs: Int
    public let boundedOutageQueue: Bool

    enum CodingKeys: String, CodingKey {
        case enabled
        case roamTargetMs = "roam_target_ms"
        case boundedOutageQueue = "bounded_outage_queue"
    }

    public init(enabled: Bool, roamTargetMs: Int, boundedOutageQueue: Bool) {
        self.enabled = enabled
        self.roamTargetMs = roamTargetMs
        self.boundedOutageQueue = boundedOutageQueue
    }
}

public struct FlxCaptureHarSummary: Codable, Equatable, Sendable {
    public let failClosedPrivacyBypass: Bool
    public let harVersion: String

    enum CodingKeys: String, CodingKey {
        case failClosedPrivacyBypass = "fail_closed_privacy_bypass"
        case harVersion = "har_version"
    }

    public init(failClosedPrivacyBypass: Bool, harVersion: String) {
        self.failClosedPrivacyBypass = failClosedPrivacyBypass
        self.harVersion = harVersion
    }
}

public struct FlxL1PipeSummary: Codable, Equatable, Sendable {
    public let version: String
    public let capabilities: [String]
}

public struct FlxL1Summary: Codable, Equatable, Sendable {
    public static let expectedSchema = "flx.ffi.l1_summary.v1"
    public static let expectedMultipathRoamTargetMs = 300
    public static let expectedHarVersion = "1.2"
    /// Strict iOS PacketTunnel memory redline (`< 15 MB`) mirrored from `FlxTunnelMemoryBudget`.
    public static let packetTunnelMemoryHardLimitBytes: UInt64 = FlxTunnelMemoryBudget.hardLimitBytes

    public let schema: String
    public let abiVersion: UInt32
    public let protocolLadder: FlxProtocolLadderSummary
    public let pqHybrid: FlxPqHybridSummary
    public let l1Pipes: [String: FlxL1PipeSummary]
    public let l1Observability: FlxL1ObservabilitySummary
    public let multipathDtn: FlxMultipathDtnSummary
    public let captureHar: FlxCaptureHarSummary
    public let routingModes: [String]

    enum CodingKeys: String, CodingKey {
        case schema
        case abiVersion = "abi_version"
        case protocolLadder = "protocol_ladder"
        case pqHybrid = "pq_hybrid"
        case l1Pipes = "l1_pipes"
        case l1Observability = "l1_observability"
        case multipathDtn = "multipath_dtn"
        case captureHar = "capture_har"
        case routingModes = "routing_modes"
    }

    public static func parse(json: String) -> FlxL1Summary? {
        guard let data = json.data(using: .utf8) else { return nil }
        return try? JSONDecoder().decode(FlxL1Summary.self, from: data)
    }

    public var isWave86Compliant: Bool {
        schema == Self.expectedSchema
            && protocolLadder.strictHoldSupported
            && protocolLadder.tiers.count >= 4
            && l1Observability.activeTunnels
            && l1Observability.splitDns
            && l1Observability.zeroFake0msProbe
            && multipathDtn.enabled
            && multipathDtn.roamTargetMs == Self.expectedMultipathRoamTargetMs
            && multipathDtn.boundedOutageQueue
            && captureHar.failClosedPrivacyBypass
            && captureHar.harVersion == Self.expectedHarVersion
    }
}

/// Zero fake `0 ms` latency presentation contract: unmeasured (`nil`) or non-positive (`<= 0`)
/// probe values MUST render as `"—"` instead of `"0 ms"`.
public enum FlxLatencyFormatter {
    public static let unmeasuredPlaceholder = "—"

    public static func formatMs(_ rttMs: Int?) -> String {
        guard let value = rttMs, value > 0 else {
            return unmeasuredPlaceholder
        }
        return "\(value) ms"
    }
}
