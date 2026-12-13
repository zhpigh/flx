// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Pending 2PC high-impact transaction protected by Dead-Man's Switch.
public struct PendingTransaction: Codable, Equatable, Sendable, Identifiable {
    public let txId: String
    public let snapshotId: String
    public let actorId: String
    public let reason: String
    public let deadlineMs: UInt64
    public let proposedMode: RoutingMode
    public let proposedOutbound: String

    public var id: String { txId }

    enum CodingKeys: String, CodingKey {
        case txId = "tx_id"
        case snapshotId = "snapshot_id"
        case actorId = "actor_id"
        case reason
        case deadlineMs = "deadline_ms"
        case proposedMode = "proposed_mode"
        case proposedOutbound = "proposed_outbound"
    }
}

/// Status snapshot returned by `status` and `preferences.set`.
public struct StatusSnapshot: Codable, Equatable, Sendable {
    public let stateVersion: UInt64
    public let mode: RoutingMode
    public let selectedOutbound: String
    public let theme: ThemePreference
    public let effectiveTheme: EffectiveAppearance
    public let locale: String
    public let activeLocale: String
    public let fakeIp: Bool
    public let sniffing: Bool
    public let killSwitch: Bool
    public let nodeCount: Int
    public let activeLeases: Int
    public let activeIsolatedProxies: Int
    public let pendingTx: PendingTransaction?

    enum CodingKeys: String, CodingKey {
        case stateVersion = "state_version"
        case mode
        case selectedOutbound = "selected_outbound"
        case theme
        case effectiveTheme = "effective_theme"
        case locale
        case activeLocale = "active_locale"
        case fakeIp = "fake_ip"
        case sniffing
        case killSwitch = "kill_switch"
        case nodeCount = "node_count"
        case activeLeases = "active_leases"
        case activeIsolatedProxies = "active_isolated_proxies"
        case pendingTx = "pending_tx"
    }
}

/// Declarative outbound node matching `flx_core::OutboundNode`.
public struct OutboundNode: Codable, Equatable, Sendable, Identifiable {
    public let name: String
    public let protocolName: String
    public let server: String
    public let port: UInt16
    public let credentialRef: String?
    public let transportOptions: [String: String]?

    public var id: String { name }

    enum CodingKeys: String, CodingKey {
        case name
        case protocolName = "protocol"
        case server
        case port
        case credentialRef = "credential_ref"
        case transportOptions = "transport_options"
    }

    public init(
        name: String,
        protocolName: String,
        server: String,
        port: UInt16,
        credentialRef: String? = nil,
        transportOptions: [String: String]? = nil
    ) {
        self.name = name
        self.protocolName = protocolName
        self.server = server
        self.port = port
        self.credentialRef = credentialRef
        self.transportOptions = transportOptions
    }
}

/// Ephemeral AI temporary routing rule lease matching `flx_core::TempRuleLease`.
public struct TempRuleLease: Codable, Equatable, Sendable, Identifiable {
    public struct RuleInfo: Codable, Equatable, Sendable {
        public let id: String
        public let expr: JSONValue
        public let outbound: String
    }

    public let leaseId: String
    public let rule: RuleInfo
    public let actorId: String
    public let reason: String
    public let createdAtMs: UInt64
    public let expiresAtMs: UInt64

    public var id: String { leaseId }

    enum CodingKeys: String, CodingKey {
        case leaseId = "lease_id"
        case rule
        case actorId = "actor_id"
        case reason
        case createdAtMs = "created_at_ms"
        case expiresAtMs = "expires_at_ms"
    }
}

/// Isolated local proxy descriptor matching `flx_core::IsolatedProxyInfo`.
public struct IsolatedProxyInfo: Codable, Equatable, Sendable, Identifiable {
    public let proxyId: String
    public let listenAddr: String
    public let outbound: String
    public let actorId: String
    public let reason: String
    public let expiresAtMs: UInt64

    public var id: String { proxyId }

    enum CodingKeys: String, CodingKey {
        case proxyId = "proxy_id"
        case listenAddr = "listen_addr"
        case outbound
        case actorId = "actor_id"
        case reason
        case expiresAtMs = "expires_at_ms"
    }
}

/// Single step in single-URL diagnostic waterfall.
public struct DiagnoseStep: Codable, Equatable, Sendable, Identifiable {
    public let stepId: String
    public let ok: Bool
    public let detail: LocalizedTriplet

    public var id: String { stepId }

    enum CodingKeys: String, CodingKey {
        case stepId = "step_id"
        case ok
        case detail
    }
}

/// End-to-end single-URL diagnostic report matching `flx_core::DiagnoseReport`.
public struct DiagnoseReport: Codable, Equatable, Sendable {
    public let url: String
    public let host: String
    public let port: UInt16
    public let fakeIp: String?
    public let matchedRule: String
    public let selectedOutbound: String
    public let outboundProtocol: String
    public let outcome: String
    public let probeOk: Bool
    public let latencyMs: UInt64?
    public let steps: [DiagnoseStep]
    public let advice: LocalizedTriplet
    public let diagnostic: String?

    enum CodingKeys: String, CodingKey {
        case url
        case host
        case port
        case fakeIp = "fake_ip"
        case matchedRule = "matched_rule"
        case selectedOutbound = "selected_outbound"
        case outboundProtocol = "outbound_protocol"
        case outcome
        case probeOk = "probe_ok"
        case latencyMs = "latency_ms"
        case steps
        case advice
        case diagnostic
    }
}

/// Immutable audit ledger record matching `flx_core::AuditEntry`.
public struct AuditEntry: Codable, Equatable, Sendable, Identifiable {
    public let seq: UInt64
    public let stateVersion: UInt64
    public let timestampMs: UInt64
    public let stage: String
    public let code: ResponseCode
    public let elapsedMs: UInt64
    public let actorId: String
    public let reason: String
    public let snapshotId: String?
    public let before: String?
    public let after: String?
    public let messageKey: String
    public let params: [String: String]

    public var id: UInt64 { seq }

    enum CodingKeys: String, CodingKey {
        case seq
        case stateVersion = "state_version"
        case timestampMs = "timestamp_ms"
        case stage
        case code
        case elapsedMs = "elapsed_ms"
        case actorId = "actor_id"
        case reason
        case snapshotId = "snapshot_id"
        case before
        case after
        case messageKey = "message_key"
        case params
    }
}
