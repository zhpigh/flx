// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Pending 2PC high-impact transaction protected by Dead-Man's Switch.
public struct PendingTransaction: FlxDecodeOnlyModel, Equatable, Sendable, Identifiable {
    public let txId: String
    public let snapshotId: String
    public let actorId: String
    public let reason: String
    public let deadlineMs: UInt64
    public let proposedMode: RoutingMode
    public let proposedOutbound: String

    public var id: String { txId }

    #if !FLX_LEAN_RELEASE
    enum CodingKeys: String, CodingKey {
        case txId = "tx_id", snapshotId = "snapshot_id", actorId = "actor_id", reason
        case deadlineMs = "deadline_ms", proposedMode = "proposed_mode", proposedOutbound = "proposed_outbound"
    }
    #endif

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        txId = try c.req("tx_id"); snapshotId = try c.req("snapshot_id"); actorId = try c.req("actor_id")
        reason = try c.req("reason"); deadlineMs = try c.req("deadline_ms")
        proposedMode = try c.req("proposed_mode"); proposedOutbound = try c.req("proposed_outbound")
    }

    public init(
        txId: String, snapshotId: String, actorId: String, reason: String,
        deadlineMs: UInt64, proposedMode: RoutingMode, proposedOutbound: String
    ) {
        self.txId = txId; self.snapshotId = snapshotId; self.actorId = actorId
        self.reason = reason; self.deadlineMs = deadlineMs
        self.proposedMode = proposedMode; self.proposedOutbound = proposedOutbound
    }
}

/// Read-only Smart DNS self-healing status snapshot (Wave 21).
public struct DnsHealthView: FlxDecodeOnlyModel, Equatable, Sendable {
    public let state: String
    public let usingBootstrapFallback: Bool

    #if !FLX_LEAN_RELEASE
    enum CodingKeys: String, CodingKey {
        case state, usingBootstrapFallback = "using_bootstrap_fallback"
    }
    #endif

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        state = try c.str("state")
        usingBootstrapFallback = try c.flag("using_bootstrap_fallback")
    }

    public init(state: String = "healthy", usingBootstrapFallback: Bool = false) {
        self.state = state
        self.usingBootstrapFallback = usingBootstrapFallback
    }
}

/// Status snapshot returned by `status` and `preferences.set`.
public struct StatusSnapshot: FlxDecodeOnlyModel, Equatable, Sendable {
    public let stateVersion: UInt64
    public let mode: RoutingMode
    public let selectedOutbound: String
    public let theme: ThemePreference
    public let effectiveTheme: SolidTheme
    public let locale: String
    public let activeLocale: String
    public let fakeIp: Bool
    public let sniffing: Bool
    public let killSwitch: Bool
    public let nodeCount: Int
    public let activeLeases: Int
    public let activeIsolatedProxies: Int
    public let pendingTx: PendingTransaction?
    public let availableThemes: [String]?
    public let supportedLocalesCount: Int?
    public let mixedListen: String?
    public let tunCapability: TunCapabilityReport?
    public let sysproxyEnabled: Bool?
    public let lastRttMs: UInt64?
    public let dnsHealth: DnsHealthView?
    public let quarantinedCount: Int?
    public let healthyCount: Int?

    #if !FLX_LEAN_RELEASE
    enum CodingKeys: String, CodingKey {
        case stateVersion = "state_version", mode, selectedOutbound = "selected_outbound", theme
        case effectiveTheme = "effective_theme", locale, activeLocale = "active_locale"
        case fakeIp = "fake_ip", sniffing, killSwitch = "kill_switch", nodeCount = "node_count"
        case activeLeases = "active_leases", activeIsolatedProxies = "active_isolated_proxies"
        case pendingTx = "pending_tx", availableThemes = "available_themes"
        case supportedLocalesCount = "supported_locales_count", mixedListen = "mixed_listen"
        case tunCapability = "tun_capability", sysproxyEnabled = "sysproxy_enabled", lastRttMs = "last_rtt_ms"
        case dnsHealth = "dns_health", quarantinedCount = "quarantined_count", healthyCount = "healthy_count"
    }
    #endif

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        stateVersion = try c.req("state_version"); mode = try c.req("mode")
        selectedOutbound = try c.req("selected_outbound"); theme = try c.req("theme")
        effectiveTheme = try c.req("effective_theme"); locale = try c.req("locale")
        activeLocale = try c.req("active_locale"); fakeIp = try c.req("fake_ip")
        sniffing = try c.req("sniffing"); killSwitch = try c.req("kill_switch")
        nodeCount = try c.req("node_count"); activeLeases = try c.req("active_leases")
        activeIsolatedProxies = try c.req("active_isolated_proxies"); pendingTx = try c.opt("pending_tx")
        availableThemes = try c.opt("available_themes"); supportedLocalesCount = try c.opt("supported_locales_count")
        mixedListen = try c.opt("mixed_listen"); tunCapability = try c.opt("tun_capability")
        sysproxyEnabled = try c.opt("sysproxy_enabled"); lastRttMs = try c.opt("last_rtt_ms")
        dnsHealth = try c.opt("dns_health"); quarantinedCount = try c.opt("quarantined_count")
        healthyCount = try c.opt("healthy_count")
    }

    public init(
        stateVersion: UInt64, mode: RoutingMode, selectedOutbound: String,
        theme: ThemePreference, effectiveTheme: SolidTheme, locale: String, activeLocale: String,
        fakeIp: Bool, sniffing: Bool, killSwitch: Bool, nodeCount: Int,
        activeLeases: Int, activeIsolatedProxies: Int, pendingTx: PendingTransaction? = nil,
        availableThemes: [String]? = nil, supportedLocalesCount: Int? = nil,
        mixedListen: String? = nil, tunCapability: TunCapabilityReport? = nil,
        sysproxyEnabled: Bool? = nil, lastRttMs: UInt64? = nil,
        dnsHealth: DnsHealthView? = nil, quarantinedCount: Int? = nil, healthyCount: Int? = nil
    ) {
        self.stateVersion = stateVersion; self.mode = mode; self.selectedOutbound = selectedOutbound
        self.theme = theme; self.effectiveTheme = effectiveTheme; self.locale = locale
        self.activeLocale = activeLocale; self.fakeIp = fakeIp; self.sniffing = sniffing
        self.killSwitch = killSwitch; self.nodeCount = nodeCount; self.activeLeases = activeLeases
        self.activeIsolatedProxies = activeIsolatedProxies; self.pendingTx = pendingTx
        self.availableThemes = availableThemes; self.supportedLocalesCount = supportedLocalesCount
        self.mixedListen = mixedListen; self.tunCapability = tunCapability
        self.sysproxyEnabled = sysproxyEnabled; self.lastRttMs = lastRttMs
        self.dnsHealth = dnsHealth; self.quarantinedCount = quarantinedCount; self.healthyCount = healthyCount
    }
}

/// Declarative outbound node matching `flx_core::OutboundNode`.
public struct OutboundNode: FlxDecodeOnlyModel, Equatable, Sendable, Identifiable {
    public let name: String
    public let protocolName: String
    public let server: String
    public let port: UInt16
    public let credentialRef: String?
    public let transportOptions: [String: String]?
    public let group: String?
    public let lastRttMs: UInt64?
    public let isInfoNode: Bool

    public var id: String { name }

    public var isBuiltin: Bool {
        let lower = name.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        return lower == "direct" || lower == "reject"
    }

    #if !FLX_LEAN_RELEASE
    enum CodingKeys: String, CodingKey {
        case name, server, port, group, protocolName = "protocol", credentialRef = "credential_ref"
        case transportOptions = "transport_options", lastRttMs = "last_rtt_ms", isInfoNode = "is_info_node"
    }
    #endif

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        name = try c.req("name"); protocolName = try c.req("protocol")
        server = try c.str("server"); port = try c.opt("port") ?? 0
        credentialRef = try c.opt("credential_ref"); transportOptions = try c.opt("transport_options")
        group = try c.opt("group"); lastRttMs = try c.opt("last_rtt_ms")
        isInfoNode = try c.flag("is_info_node")
    }

    public init(
        name: String, protocolName: String, server: String, port: UInt16,
        credentialRef: String? = nil, transportOptions: [String: String]? = nil,
        group: String? = nil, lastRttMs: UInt64? = nil, isInfoNode: Bool = false
    ) {
        self.name = name; self.protocolName = protocolName; self.server = server; self.port = port
        self.credentialRef = credentialRef; self.transportOptions = transportOptions
        self.group = group; self.lastRttMs = lastRttMs; self.isInfoNode = isInfoNode
    }
}

/// Ephemeral AI temporary routing rule lease matching `flx_core::TempRuleLease`.
public struct TempRuleLease: FlxDecodeOnlyModel, Equatable, Sendable, Identifiable {
    public struct RuleInfo: FlxDecodeOnlyModel, Equatable, Sendable {
        public let id: String
        public let expr: JSONValue
        public let outbound: String

        public init(id: String, expr: JSONValue, outbound: String) {
            self.id = id; self.expr = expr; self.outbound = outbound
        }

        public init(from decoder: Decoder) throws {
            let c = try decoder.container(keyedBy: FlxKey.self)
            id = try c.req("id"); expr = try c.req("expr"); outbound = try c.req("outbound")
        }
    }

    public let leaseId: String
    public let rule: RuleInfo
    public let actorId: String
    public let reason: String
    public let createdAtMs: UInt64
    public let expiresAtMs: UInt64

    public var id: String { leaseId }

    #if !FLX_LEAN_RELEASE
    enum CodingKeys: String, CodingKey {
        case leaseId = "lease_id", rule, actorId = "actor_id", reason
        case createdAtMs = "created_at_ms", expiresAtMs = "expires_at_ms"
    }
    #endif

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        leaseId = try c.req("lease_id"); rule = try c.req("rule"); actorId = try c.req("actor_id")
        reason = try c.req("reason"); createdAtMs = try c.req("created_at_ms"); expiresAtMs = try c.req("expires_at_ms")
    }

    public init(
        leaseId: String,
        rule: RuleInfo,
        actorId: String,
        reason: String,
        createdAtMs: UInt64,
        expiresAtMs: UInt64
    ) {
        self.leaseId = leaseId
        self.rule = rule
        self.actorId = actorId
        self.reason = reason
        self.createdAtMs = createdAtMs
        self.expiresAtMs = expiresAtMs
    }
}

/// Isolated local proxy descriptor matching `flx_core::IsolatedProxyInfo`.
public struct IsolatedProxyInfo: FlxDecodeOnlyModel, Equatable, Sendable, Identifiable {
    public let proxyId: String
    public let listenAddr: String
    public let outbound: String
    public let actorId: String
    public let reason: String
    public let expiresAtMs: UInt64

    public var id: String { proxyId }

    #if !FLX_LEAN_RELEASE
    enum CodingKeys: String, CodingKey {
        case proxyId = "proxy_id", listenAddr = "listen_addr", outbound
        case actorId = "actor_id", reason, expiresAtMs = "expires_at_ms"
    }
    #endif

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        proxyId = try c.req("proxy_id"); listenAddr = try c.req("listen_addr"); outbound = try c.req("outbound")
        actorId = try c.req("actor_id"); reason = try c.req("reason"); expiresAtMs = try c.req("expires_at_ms")
    }

    public init(
        proxyId: String,
        listenAddr: String,
        outbound: String,
        actorId: String,
        reason: String,
        expiresAtMs: UInt64
    ) {
        self.proxyId = proxyId
        self.listenAddr = listenAddr
        self.outbound = outbound
        self.actorId = actorId
        self.reason = reason
        self.expiresAtMs = expiresAtMs
    }
}

/// Single step in single-URL diagnostic waterfall.
public struct DiagnoseStep: FlxDecodeOnlyModel, Equatable, Sendable, Identifiable {
    public let stepId: String
    public let ok: Bool
    public let detail: LocalizedTriplet

    public var id: String { stepId }

    #if !FLX_LEAN_RELEASE
    enum CodingKeys: String, CodingKey { case stepId = "step_id", ok, detail }
    #endif
}

extension DiagnoseStep {
    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        stepId = try c.req("step_id"); ok = try c.req("ok"); detail = try c.req("detail")
    }
}

/// End-to-end single-URL diagnostic report matching `flx_core::DiagnoseReport`.
public struct DiagnoseReport: FlxDecodeOnlyModel, Equatable, Sendable {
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

    #if !FLX_LEAN_RELEASE
    enum CodingKeys: String, CodingKey {
        case url, host, port, fakeIp = "fake_ip", matchedRule = "matched_rule"
        case selectedOutbound = "selected_outbound", outboundProtocol = "outbound_protocol", outcome
        case probeOk = "probe_ok", latencyMs = "latency_ms", steps, advice, diagnostic
    }
    #endif

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        url = try c.req("url"); host = try c.req("host"); port = try c.req("port")
        fakeIp = try c.opt("fake_ip"); matchedRule = try c.req("matched_rule")
        selectedOutbound = try c.req("selected_outbound"); outboundProtocol = try c.req("outbound_protocol")
        outcome = try c.req("outcome"); probeOk = try c.req("probe_ok"); latencyMs = try c.opt("latency_ms")
        steps = try c.req("steps"); advice = try c.req("advice"); diagnostic = try c.opt("diagnostic")
    }

    public init(
        url: String, host: String, port: UInt16, fakeIp: String? = nil,
        matchedRule: String, selectedOutbound: String, outboundProtocol: String,
        outcome: String, probeOk: Bool, latencyMs: UInt64? = nil,
        steps: [DiagnoseStep] = [], advice: LocalizedTriplet, diagnostic: String? = nil
    ) {
        self.url = url; self.host = host; self.port = port; self.fakeIp = fakeIp
        self.matchedRule = matchedRule; self.selectedOutbound = selectedOutbound
        self.outboundProtocol = outboundProtocol; self.outcome = outcome; self.probeOk = probeOk
        self.latencyMs = latencyMs; self.steps = steps; self.advice = advice; self.diagnostic = diagnostic
    }
}

/// Immutable audit ledger record matching `flx_core::AuditEntry`.
public struct AuditEntry: FlxDecodeOnlyModel, Equatable, Sendable, Identifiable {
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

    #if !FLX_LEAN_RELEASE
    enum CodingKeys: String, CodingKey {
        case seq, stateVersion = "state_version", timestampMs = "timestamp_ms", stage, code
        case elapsedMs = "elapsed_ms", actorId = "actor_id", reason, snapshotId = "snapshot_id"
        case before, after, messageKey = "message_key", params
    }
    #endif
}

extension AuditEntry {
    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        seq = try c.req("seq"); stateVersion = try c.req("state_version")
        timestampMs = try c.req("timestamp_ms"); stage = try c.req("stage"); code = try c.req("code")
        elapsedMs = try c.req("elapsed_ms"); actorId = try c.req("actor_id"); reason = try c.req("reason")
        snapshotId = try c.opt("snapshot_id"); before = try c.opt("before"); after = try c.opt("after")
        messageKey = try c.req("message_key"); params = try c.req("params")
    }
}
