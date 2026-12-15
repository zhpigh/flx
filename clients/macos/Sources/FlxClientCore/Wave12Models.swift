// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Reason passed to Wave 12A `network.recover` JSON-RPC for audit attribution.
public enum NetworkRecoverReason: String, Decodable, Equatable, Sendable {
    case wake = "wake"
    case networkChange = "network_change"
    case manual = "manual"
}

/// Decoded `facts` payload from Wave 12A `network.recover` matching
/// `crates/flx-daemon/src/handlers_wave12.rs` and `contracts/rpc-contract-vectors.json`.
public struct NetworkRecoverResult: Decodable, Equatable, Sendable {
    public let stateVersion: UInt64
    public let reason: String
    public let clearedSessions: Int
    public let clearedDnsEntries: Int
    public let resetCircuits: Int
    public let clearedFailedNodes: Int
    public let trackedNodes: Int
    public let nodeHealth: [JSONValue]?

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        stateVersion = try c.req("state_version"); reason = try c.req("reason")
        clearedSessions = try c.req("cleared_sessions"); clearedDnsEntries = try c.req("cleared_dns_entries")
        resetCircuits = try c.req("reset_circuits"); clearedFailedNodes = try c.req("cleared_failed_nodes")
        trackedNodes = try c.req("tracked_nodes"); nodeHealth = try c.opt("node_health")
    }

    public init(
        stateVersion: UInt64,
        reason: String,
        clearedSessions: Int,
        clearedDnsEntries: Int,
        resetCircuits: Int,
        clearedFailedNodes: Int,
        trackedNodes: Int,
        nodeHealth: [JSONValue]? = nil
    ) {
        self.stateVersion = stateVersion
        self.reason = reason
        self.clearedSessions = clearedSessions
        self.clearedDnsEntries = clearedDnsEntries
        self.resetCircuits = resetCircuits
        self.clearedFailedNodes = clearedFailedNodes
        self.trackedNodes = trackedNodes
        self.nodeHealth = nodeHealth
    }

    /// Total stale pool / DNS / circuit / failure items evicted during this recovery pass.
    public var totalResetCount: Int {
        clearedSessions + clearedDnsEntries + resetCircuits + clearedFailedNodes
    }
}
