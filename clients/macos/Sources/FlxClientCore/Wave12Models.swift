// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Reason passed to Wave 12A `network.recover` JSON-RPC for audit attribution.
public enum NetworkRecoverReason: String, Equatable, Sendable {
    case wake = "wake"
    case networkChange = "network_change"
    case manual = "manual"
}

/// Decoded `facts` payload from Wave 12A `network.recover` matching
/// `crates/flx-daemon/src/handlers_wave12.rs` and `contracts/rpc-contract-vectors.json`.
public struct NetworkRecoverResult: FlxJsonDecodable, FlxTestEquatable {
    public let stateVersion: UInt64
    public let reason: String
    public let clearedSessions: Int
    public let clearedDnsEntries: Int
    public let resetCircuits: Int
    public let clearedFailedNodes: Int
    public let trackedNodes: Int
    public let nodeHealth: [JSONValue]?

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        stateVersion = d.reqU64("state_version"); reason = d.reqStr("reason")
        clearedSessions = d.reqInt("cleared_sessions"); clearedDnsEntries = d.reqInt("cleared_dns_entries")
        resetCircuits = d.reqInt("reset_circuits"); clearedFailedNodes = d.reqInt("cleared_failed_nodes")
        trackedNodes = d.reqInt("tracked_nodes")
        if case .array(let a) = d.o["node_health"] { nodeHealth = a } else { nodeHealth = nil }
        guard d.ok else { return nil }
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
