// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Unified Smart Watch Companion models shared by watchOS SwiftUI and mirrored 1:1
/// in Wear OS (`wearos/`) and HarmonyOS Watch (`harmony-watch/`).
/// - Pure OLED Midnight palette (`#000000` canvas, `#58A6FF` accent, `#3FB950` connected, `#F87171` alert)
/// - Pure 2-mode foreground switch (`rule` | `global`)
/// - Pinned `Auto Select (Fastest)` (`auto:fastest`) skipping info banner placeholders
/// - First-time Mesh pairing wrist approval (`Approve` / `Reject`)
/// - Subscription sovereignty wrist decision (`nodes_only` / `full` / `reject`, summary-only default)
/// - 3-state paired peer quick status (`connected` / `disconnected` / `pending_approval`).
public enum FlxWatchRoutingMode: String, Codable, CaseIterable, Equatable, Sendable, Identifiable {
    case rule
    case global

    public var id: String { rawValue }
    public static let uiModes: [FlxWatchRoutingMode] = [.rule, .global]

    public static func normalizeForeground(_ raw: String) -> FlxWatchRoutingMode {
        raw.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() == "global" ? .global : .rule
    }
}

public enum FlxWatchMatchedLayer: String, Codable, CaseIterable, Equatable, Sendable {
    case antiSelfLockout = "anti_self_lockout"
    case nodePolicy = "node_policy"
    case userRule = "user_rule"
    case globalDefault = "global_default"
}

public enum FlxWatchPeerState: String, Codable, Equatable, Sendable {
    case pendingApproval = "pending_approval"
    case connected
    case disconnected
}

public enum FlxWatchSubShareDecision: String, Codable, CaseIterable, Equatable, Sendable, Identifiable {
    case nodesOnly = "nodes_only"
    case full
    case reject
    public var id: String { rawValue }
}

public struct FlxWatchExitOption: Codable, Equatable, Sendable, Identifiable {
    public let id: String
    public let label: String
    public let regionIso: String
    public let rttMs: Int?
    public let isAutoSelect: Bool
    public let isInfoPlaceholder: Bool

    public init(
        id: String,
        label: String,
        regionIso: String,
        rttMs: Int?,
        isAutoSelect: Bool = false,
        isInfoPlaceholder: Bool = false
    ) {
        self.id = id
        self.label = label
        self.regionIso = regionIso
        self.rttMs = rttMs
        self.isAutoSelect = isAutoSelect
        self.isInfoPlaceholder = isInfoPlaceholder
    }
}

/// First-time Mesh pairing approval prompt surfaced directly on the wrist.
public struct FlxWatchPairApprovalRequest: Codable, Equatable, Sendable, Identifiable {
    public let id: String
    public let peerId: String
    public let peerDisplayName: String
    public let shortCode: String
    public let pubkeyFingerprint: String
    public let requestedAtUnix: Int64

    public init(
        id: String,
        peerId: String,
        peerDisplayName: String,
        shortCode: String,
        pubkeyFingerprint: String,
        requestedAtUnix: Int64
    ) {
        self.id = id
        self.peerId = peerId
        self.peerDisplayName = peerDisplayName
        self.shortCode = shortCode
        self.pubkeyFingerprint = pubkeyFingerprint
        self.requestedAtUnix = requestedAtUnix
    }
}

public struct FlxWatchSubSharePrompt: Codable, Equatable, Sendable, Identifiable {
    public let id: String
    public let peerDisplayName: String
    public let group: String
    public let nodeCount: Int

    public init(id: String, peerDisplayName: String, group: String, nodeCount: Int) {
        self.id = id
        self.peerDisplayName = peerDisplayName
        self.group = group
        self.nodeCount = nodeCount
    }
}

public struct FlxWatchDialSnapshot: Codable, Equatable, Sendable {
    public let connected: Bool
    public let mode: FlxWatchRoutingMode
    public let exitIso: String
    public let rttMs: Int?
    public let pendingApprovals: Int

    public init(connected: Bool, mode: FlxWatchRoutingMode, exitIso: String, rttMs: Int?, pendingApprovals: Int) {
        self.connected = connected
        self.mode = mode
        self.exitIso = exitIso
        self.rttMs = rttMs
        self.pendingApprovals = pendingApprovals
    }
}

public enum FlxWatchCompanionRpc {
    public static let autoFastestOutbound = "auto:fastest"
    public static let supportedRuleConditionTypes: [String] = [
        "service_pack", "app_process", "domain_suffix", "ip_cidr", "api_endpoint", "process_and_target"
    ]

    public static func buildRequest(method: String, extra: [String: Any] = [:]) -> String {
        var params: [String: Any] = [
            "actor_kind": "human",
            "actor_id": "watch-companion",
            "trust": "trusted_user"
        ]
        for (k, v) in extra { params[k] = v }
        let payload: [String: Any] = [
            "jsonrpc": "2.0",
            "id": 1,
            "method": method,
            "params": params
        ]
        guard let data = try? JSONSerialization.data(withJSONObject: payload, options: [.sortedKeys]),
              let json = String(data: data, encoding: .utf8) else {
            return "{}"
        }
        return json
    }

    public static func setMode(_ mode: FlxWatchRoutingMode) -> String {
        buildRequest(method: "mode.set", extra: ["mode": mode.rawValue])
    }

    public static func selectExit(_ outbound: String) -> String {
        buildRequest(method: "node.select", extra: ["outbound": outbound])
    }

    public static func approvePair(peerId: String, approve: Bool) -> String {
        buildRequest(method: "pair.approve", extra: ["peer_id": peerId, "approve": approve])
    }

    public static func regeneratePermanentPair() -> String {
        buildRequest(method: "pair.regenerate", extra: ["ttl_secs": 0, "permanent": true])
    }

    public static func decideSubscriptionShare(requestId: String, decision: FlxWatchSubShareDecision) -> String {
        buildRequest(method: "sub.share.decide", extra: [
            "request_id": requestId,
            "decision": decision.rawValue,
            "summary_only_default": true
        ])
    }
}

public final class FlxWatchViewModel: ObservableObject {
    @Published public var connected: Bool = true
    @Published public var mode: FlxWatchRoutingMode = .rule
    @Published public var selectedOutbound: String = FlxWatchCompanionRpc.autoFastestOutbound
    @Published public var exitOptions: [FlxWatchExitOption]
    @Published public var pendingPairApproval: FlxWatchPairApprovalRequest?
    @Published public var pendingSharePrompt: FlxWatchSubSharePrompt?
    @Published public var lastRpcDispatched: String = ""
    @Published public var lastPeerState: FlxWatchPeerState = .connected

    public init() {
        self.exitOptions = [
            FlxWatchExitOption(id: FlxWatchCompanionRpc.autoFastestOutbound, label: "Auto Select (Fastest)", regionIso: "AUTO", rttMs: 26, isAutoSelect: true),
            FlxWatchExitOption(id: "SG-Marina-01", label: "SG-Marina-01", regionIso: "SG", rttMs: 26),
            FlxWatchExitOption(id: "JP-Tokyo-01", label: "JP-Tokyo-01", regionIso: "JP", rttMs: 36)
        ]
    }

    public var routableExitOptions: [FlxWatchExitOption] {
        exitOptions.filter { !$0.isInfoPlaceholder }
    }

    public var dialSnapshot: FlxWatchDialSnapshot {
        let active = routableExitOptions.first(where: { $0.id == selectedOutbound }) ?? routableExitOptions.first
        let pendingCount = (pendingPairApproval == nil ? 0 : 1) + (pendingSharePrompt == nil ? 0 : 1)
        return FlxWatchDialSnapshot(
            connected: connected,
            mode: mode,
            exitIso: active?.regionIso ?? "AUTO",
            rttMs: connected ? active?.rttMs : nil,
            pendingApprovals: pendingCount
        )
    }

    public func toggleTunnel() {
        connected.toggle()
        lastRpcDispatched = FlxWatchCompanionRpc.buildRequest(
            method: connected ? "tunnel.start" : "tunnel.stop"
        )
    }

    public func switchMode(_ next: FlxWatchRoutingMode) {
        mode = next
        lastRpcDispatched = FlxWatchCompanionRpc.setMode(next)
    }

    public func selectExit(_ outbound: String) {
        selectedOutbound = outbound
        lastRpcDispatched = FlxWatchCompanionRpc.selectExit(outbound)
    }

    public func respondToPairApproval(approve: Bool) {
        guard let req = pendingPairApproval else { return }
        lastRpcDispatched = FlxWatchCompanionRpc.approvePair(peerId: req.peerId, approve: approve)
        lastPeerState = approve ? .connected : .disconnected
        pendingPairApproval = nil
    }

    public func respondToSubShare(decision: FlxWatchSubShareDecision) {
        guard let req = pendingSharePrompt else { return }
        lastRpcDispatched = FlxWatchCompanionRpc.decideSubscriptionShare(requestId: req.id, decision: decision)
        pendingSharePrompt = nil
    }
}
