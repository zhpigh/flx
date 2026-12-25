// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Pending 2PC high-impact transaction protected by Dead-Man's Switch.
public struct PendingTransaction: FlxDecodeOnlyModel, FlxJsonDecodable, FlxTestEquatable, Identifiable {
    public let txId: String; public let snapshotId: String; public let actorId: String
    public let reason: String; public let deadlineMs: UInt64
    public let proposedMode: RoutingMode; public let proposedOutbound: String
    public var id: String { txId }

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        txId = d.reqStr("tx_id"); snapshotId = d.reqStr("snapshot_id"); actorId = d.reqStr("actor_id")
        reason = d.reqStr("reason"); deadlineMs = d.reqU64("deadline_ms")
        proposedMode = d.reqEnum("proposed_mode", RoutingMode.self, .rule); proposedOutbound = d.reqStr("proposed_outbound")
        guard d.ok else { return nil }
    }

    #if !FLX_LEAN_RELEASE
    enum CodingKeys: String, CodingKey {
        case txId = "tx_id", snapshotId = "snapshot_id", actorId = "actor_id", reason
        case deadlineMs = "deadline_ms", proposedMode = "proposed_mode", proposedOutbound = "proposed_outbound"
    }

    public init(from decoder: Decoder) throws {
        var d = try FlxDecodeBox(decoder)
        txId = d.reqStr("tx_id"); snapshotId = d.reqStr("snapshot_id"); actorId = d.reqStr("actor_id")
        reason = d.reqStr("reason"); deadlineMs = d.reqU64("deadline_ms")
        proposedMode = d.req("proposed_mode", .rule); proposedOutbound = d.reqStr("proposed_outbound")
        try d.finish()
    }
    #endif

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
public struct DnsHealthView: FlxDecodeOnlyModel, FlxJsonDecodable, FlxTestEquatable {
    public let state: String
    public let usingBootstrapFallback: Bool

    public init?(json: JSONValue) {
        guard let d = FlxJsonBox(json) else { return nil }
        state = d.str("state"); usingBootstrapFallback = d.flag("using_bootstrap_fallback")
    }

    #if !FLX_LEAN_RELEASE
    enum CodingKeys: String, CodingKey { case state, usingBootstrapFallback = "using_bootstrap_fallback" }
    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        state = try c.str("state"); usingBootstrapFallback = try c.flag("using_bootstrap_fallback")
    }
    #endif

    public init(state: String = "healthy", usingBootstrapFallback: Bool = false) {
        self.state = state
        self.usingBootstrapFallback = usingBootstrapFallback
    }
}

/// Status snapshot returned by `status` and `preferences.set`.
public struct StatusSnapshot: FlxDecodeOnlyModel, FlxJsonDecodable, FlxTestEquatable {
    public let stateVersion: UInt64; public let mode: RoutingMode; public let selectedOutbound: String
    public let theme: ThemePreference; public let effectiveTheme: SolidTheme
    public let locale: String; public let activeLocale: String
    public let fakeIp: Bool; public let sniffing: Bool; public let killSwitch: Bool
    public let nodeCount: Int; public let activeLeases: Int; public let activeIsolatedProxies: Int
    public let pendingTx: PendingTransaction?; public let availableThemes: [String]?
    public let supportedLocalesCount: Int?; public let mixedListen: String?
    public let tunCapability: TunCapabilityReport?; public let sysproxyEnabled: Bool?
    public let lastRttMs: UInt64?; public let dnsHealth: DnsHealthView?
    public let quarantinedCount: Int?; public let healthyCount: Int?

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        stateVersion = d.reqU64("state_version"); mode = d.reqEnum("mode", RoutingMode.self, .rule)
        selectedOutbound = d.reqStr("selected_outbound")
        theme = ThemePreference.fromLegacyRawValue(d.reqStr("theme")) ?? .system
        effectiveTheme = SolidTheme.fromLegacyRawValue(d.reqStr("effective_theme")) ?? .light
        locale = d.reqStr("locale"); activeLocale = d.reqStr("active_locale")
        fakeIp = d.reqBool("fake_ip"); sniffing = d.reqBool("sniffing"); killSwitch = d.reqBool("kill_switch")
        nodeCount = d.reqInt("node_count"); activeLeases = d.reqInt("active_leases")
        activeIsolatedProxies = d.reqInt("active_isolated_proxies")
        pendingTx = d.optObj("pending_tx", PendingTransaction.self); availableThemes = d.optArr("available_themes")
        supportedLocalesCount = d.optInt("supported_locales_count"); mixedListen = d.optStr("mixed_listen")
        tunCapability = d.optObj("tun_capability", TunCapabilityReport.self); sysproxyEnabled = d.optBool("sysproxy_enabled")
        lastRttMs = d.optU64("last_rtt_ms"); dnsHealth = d.optObj("dns_health", DnsHealthView.self)
        quarantinedCount = d.optInt("quarantined_count"); healthyCount = d.optInt("healthy_count")
        guard d.ok else { return nil }
    }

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

    public init(from decoder: Decoder) throws {
        var d = try FlxDecodeBox(decoder)
        stateVersion = d.reqU64("state_version"); mode = d.req("mode", .rule)
        selectedOutbound = d.reqStr("selected_outbound"); theme = d.req("theme", .system)
        effectiveTheme = d.req("effective_theme", .dark); locale = d.reqStr("locale")
        activeLocale = d.reqStr("active_locale"); fakeIp = d.reqBool("fake_ip")
        sniffing = d.reqBool("sniffing"); killSwitch = d.reqBool("kill_switch")
        nodeCount = d.reqInt("node_count"); activeLeases = d.reqInt("active_leases")
        activeIsolatedProxies = d.reqInt("active_isolated_proxies"); pendingTx = d.opt("pending_tx")
        availableThemes = d.opt("available_themes"); supportedLocalesCount = d.optInt("supported_locales_count")
        mixedListen = d.optStr("mixed_listen"); tunCapability = d.opt("tun_capability")
        sysproxyEnabled = d.optBool("sysproxy_enabled"); lastRttMs = d.optU64("last_rtt_ms")
        dnsHealth = d.opt("dns_health"); quarantinedCount = d.optInt("quarantined_count")
        healthyCount = d.optInt("healthy_count")
        try d.finish()
    }
    #endif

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
public struct OutboundNode: FlxJsonDecodable, FlxTestEquatable, Identifiable {
    public let name: String
    public let protocolName: String
    public let server: String
    public let port: UInt16
    public let credentialRef: String?
    public let transportOptions: [String: String]?
    public let group: String?; public let lastRttMs: UInt64?
    public let isInfoNode: Bool; public let probeLatencyStatus: String?

    public var id: String { name }
    public var isBuiltin: Bool { let l = _flxTrimLow(name); return l == "direct" || l == "reject" }

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        name = d.reqStr("name"); protocolName = d.reqStr("protocol")
        server = d.str("server"); port = d.optU16("port") ?? 0
        credentialRef = d.optStr("credential_ref"); transportOptions = d.strMap("transport_options")
        group = d.optStr("group"); lastRttMs = d.optU64("last_rtt_ms")
        isInfoNode = d.flag("is_info_node"); probeLatencyStatus = json["probe_latency"]?["status"]?.stringValue
        guard d.ok else { return nil }
    }

    #if !FLX_LEAN_RELEASE
    enum CodingKeys: String, CodingKey {
        case name, server, port, group, protocolName = "protocol", credentialRef = "credential_ref"
        case transportOptions = "transport_options", lastRttMs = "last_rtt_ms", isInfoNode = "is_info_node"
    }
    #endif

    public init(
        name: String, protocolName: String, server: String, port: UInt16,
        credentialRef: String? = nil, transportOptions: [String: String]? = nil,
        group: String? = nil, lastRttMs: UInt64? = nil, isInfoNode: Bool = false, probeLatencyStatus: String? = nil
    ) {
        self.name = name; self.protocolName = protocolName; self.server = server; self.port = port
        self.credentialRef = credentialRef; self.transportOptions = transportOptions
        self.group = group; self.lastRttMs = lastRttMs; self.isInfoNode = isInfoNode; self.probeLatencyStatus = probeLatencyStatus
    }
}

/// Ephemeral AI temporary routing rule lease matching `flx_core::TempRuleLease`.
public struct TempRuleLease: FlxJsonDecodable, FlxTestEquatable, Identifiable {
    public struct RuleInfo: FlxJsonDecodable, FlxTestEquatable {
        public let id: String
        public let expr: JSONValue
        public let outbound: String

        public init(id: String, expr: JSONValue, outbound: String) {
            self.id = id; self.expr = expr; self.outbound = outbound
        }

        public init?(json: JSONValue) {
            guard var d = FlxJsonBox(json) else { return nil }
            id = d.reqStr("id"); expr = d.reqJson("expr"); outbound = d.reqStr("outbound")
            guard d.ok else { return nil }
        }
    }

    public let leaseId: String
    public let rule: RuleInfo
    public let actorId: String
    public let reason: String
    public let createdAtMs: UInt64
    public let expiresAtMs: UInt64

    public var id: String { leaseId }

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json), let r = d.reqObj("rule", RuleInfo.self) else { return nil }
        leaseId = d.reqStr("lease_id"); rule = r; actorId = d.reqStr("actor_id")
        reason = d.reqStr("reason"); createdAtMs = d.reqU64("created_at_ms"); expiresAtMs = d.reqU64("expires_at_ms")
        guard d.ok else { return nil }
    }

    #if !FLX_LEAN_RELEASE
    enum CodingKeys: String, CodingKey {
        case leaseId = "lease_id", rule, actorId = "actor_id", reason
        case createdAtMs = "created_at_ms", expiresAtMs = "expires_at_ms"
    }
    #endif

    public init(
        leaseId: String, rule: RuleInfo, actorId: String, reason: String,
        createdAtMs: UInt64, expiresAtMs: UInt64
    ) {
        self.leaseId = leaseId; self.rule = rule; self.actorId = actorId
        self.reason = reason; self.createdAtMs = createdAtMs; self.expiresAtMs = expiresAtMs
    }
}

/// Isolated local proxy descriptor matching `flx_core::IsolatedProxyInfo`.
public struct IsolatedProxyInfo: FlxJsonDecodable, FlxTestEquatable, Identifiable {
    public let proxyId: String
    public let listenAddr: String
    public let outbound: String
    public let actorId: String
    public let reason: String
    public let expiresAtMs: UInt64

    public var id: String { proxyId }

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        proxyId = d.reqStr("proxy_id"); listenAddr = d.reqStr("listen_addr"); outbound = d.reqStr("outbound")
        actorId = d.reqStr("actor_id"); reason = d.reqStr("reason"); expiresAtMs = d.reqU64("expires_at_ms")
        guard d.ok else { return nil }
    }

    #if !FLX_LEAN_RELEASE
    enum CodingKeys: String, CodingKey {
        case proxyId = "proxy_id", listenAddr = "listen_addr", outbound
        case actorId = "actor_id", reason, expiresAtMs = "expires_at_ms"
    }
    #endif

    public init(
        proxyId: String, listenAddr: String, outbound: String, actorId: String,
        reason: String, expiresAtMs: UInt64
    ) {
        self.proxyId = proxyId; self.listenAddr = listenAddr; self.outbound = outbound
        self.actorId = actorId; self.reason = reason; self.expiresAtMs = expiresAtMs
    }
}

#if !FLX_LEAN_RELEASE
/// Single step in single-URL diagnostic waterfall.
public struct DiagnoseStep: FlxJsonDecodable, FlxTestEquatable, Identifiable {
    public let stepId: String
    public let ok: Bool
    public let detail: LocalizedTriplet

    public var id: String { stepId }

    public init(stepId: String, ok: Bool, detail: LocalizedTriplet) {
        self.stepId = stepId; self.ok = ok; self.detail = detail
    }

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json), let det = d.reqObj("detail", LocalizedTriplet.self) else { return nil }
        stepId = d.reqStr("step_id"); ok = d.reqBool("ok"); detail = det
        guard d.ok else { return nil }
    }

    #if !FLX_LEAN_RELEASE
    enum CodingKeys: String, CodingKey { case stepId = "step_id", ok, detail }
    #endif
}

/// End-to-end single-URL diagnostic report matching `flx_core::DiagnoseReport`.
public struct DiagnoseReport: FlxJsonDecodable, FlxTestEquatable {
    public let url: String; public let host: String; public let port: UInt16; public let fakeIp: String?
    public let matchedRule: String; public let selectedOutbound: String; public let outboundProtocol: String
    public let outcome: String; public let probeOk: Bool; public let latencyMs: UInt64?
    public let steps: [DiagnoseStep]; public let advice: LocalizedTriplet; public let diagnostic: String?

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json), let adv = d.reqObj("advice", LocalizedTriplet.self) else { return nil }
        url = d.reqStr("url"); host = d.reqStr("host"); port = d.reqU16("port")
        fakeIp = d.optStr("fake_ip"); matchedRule = d.reqStr("matched_rule")
        selectedOutbound = d.reqStr("selected_outbound"); outboundProtocol = d.reqStr("outbound_protocol")
        outcome = d.reqStr("outcome"); probeOk = d.reqBool("probe_ok"); latencyMs = d.optU64("latency_ms")
        steps = d.reqList("steps", DiagnoseStep.self); advice = adv; diagnostic = d.optStr("diagnostic")
        guard d.ok else { return nil }
    }

    #if !FLX_LEAN_RELEASE
    enum CodingKeys: String, CodingKey {
        case url, host, port, fakeIp = "fake_ip", matchedRule = "matched_rule"
        case selectedOutbound = "selected_outbound", outboundProtocol = "outbound_protocol", outcome
        case probeOk = "probe_ok", latencyMs = "latency_ms", steps, advice, diagnostic
    }
    #endif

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
#endif

/// Immutable audit ledger record matching `flx_core::AuditEntry`.
public struct AuditEntry: FlxDecodeOnlyModel, FlxJsonDecodable, FlxTestEquatable, Identifiable {
    public let seq: UInt64; public let stateVersion: UInt64; public let timestampMs: UInt64
    public let stage: String; public let code: ResponseCode; public let elapsedMs: UInt64
    public let actorId: String; public let reason: String; public let snapshotId: String?
    public let before: String?; public let after: String?; public let messageKey: String; public let params: [String: String]
    public var id: UInt64 { seq }

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json), let p = d.strMap("params") else { return nil }
        seq = d.reqU64("seq"); stateVersion = d.reqU64("state_version")
        timestampMs = d.reqU64("timestamp_ms"); stage = d.reqStr("stage")
        code = d.reqEnum("code", ResponseCode.self, .ok); elapsedMs = d.reqU64("elapsed_ms")
        actorId = d.reqStr("actor_id"); reason = d.reqStr("reason"); snapshotId = d.optStr("snapshot_id")
        before = d.optStr("before"); after = d.optStr("after"); messageKey = d.reqStr("message_key"); params = p
        guard d.ok else { return nil }
    }

    #if !FLX_LEAN_RELEASE
    public init(
        seq: UInt64, stateVersion: UInt64, timestampMs: UInt64, stage: String, code: ResponseCode,
        elapsedMs: UInt64, actorId: String, reason: String, snapshotId: String?, before: String?,
        after: String?, messageKey: String, params: [String: String]
    ) {
        self.seq = seq; self.stateVersion = stateVersion; self.timestampMs = timestampMs; self.stage = stage
        self.code = code; self.elapsedMs = elapsedMs; self.actorId = actorId; self.reason = reason
        self.snapshotId = snapshotId; self.before = before; self.after = after; self.messageKey = messageKey; self.params = params
    }
    enum CodingKeys: String, CodingKey {
        case seq, stateVersion = "state_version", timestampMs = "timestamp_ms", stage, code
        case elapsedMs = "elapsed_ms", actorId = "actor_id", reason, snapshotId = "snapshot_id"
        case before, after, messageKey = "message_key", params
    }
    public init(from decoder: Decoder) throws {
        var d = try FlxDecodeBox(decoder)
        seq = d.reqU64("seq"); stateVersion = d.reqU64("state_version")
        timestampMs = d.reqU64("timestamp_ms"); stage = d.reqStr("stage"); code = d.req("code", .ok)
        elapsedMs = d.reqU64("elapsed_ms"); actorId = d.reqStr("actor_id"); reason = d.reqStr("reason")
        snapshotId = d.optStr("snapshot_id"); before = d.optStr("before"); after = d.optStr("after")
        messageKey = d.reqStr("message_key"); params = d.req("params", [:])
        try d.finish()
    }
    #endif
}
#if !FLX_LEAN_RELEASE
extension OutboundNode: Encodable {}
extension TempRuleLease.RuleInfo: Encodable {}
extension TempRuleLease: Encodable {}
extension IsolatedProxyInfo: Encodable {}
extension DiagnoseStep: Encodable {}
extension DiagnoseReport: Encodable {}
#endif
