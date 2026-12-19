// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Grouping dimension for `conn.timeline` (`none` | `app` | `process` | `domain`).
public enum LiveConnTimelineGroupBy: String, CaseIterable, Equatable, Sendable, Identifiable {
    case none, app, process, domain
    public var id: String { rawValue }
}

/// Status/route filter capsule for `conn.timeline` (`all` | `slow` | `blocked` | `proxy` | `direct`).
public enum LiveConnTimelineFilter: String, CaseIterable, Equatable, Sendable, Identifiable {
    case all, slow, blocked, proxy, direct
    public var id: String { rawValue }
}

/// Machine-stable verdict returned by `conn.diagnose`.
public enum LiveConnDiagnosisVerdict: String, CaseIterable, Equatable, Sendable {
    case ok = "ok"
    case slowExit = "slow_exit"
    case blocked = "blocked"
    case dnsSplitMismatch = "dns_split_mismatch"
    case timeoutOrRst = "timeout_or_rst"
}

/// Target match kind for `conn.quick_rule` (`domain` | `process` | `app`).
public enum LiveConnQuickRuleMatchKind: String, CaseIterable, Equatable, Sendable {
    case domain, process, app
}

/// Action for `conn.quick_rule` (`direct` | `proxy` | `block` | `exit`).
public enum LiveConnQuickRuleAction: String, CaseIterable, Equatable, Sendable {
    case direct, proxy, block, exit
}

/// Strict zero-fake-`0 ms` latency sanitizer & formatter shared by Wave 90C models and views.
public enum LiveConnLatencyText {
    @inline(__always)
    public static func sanitize(_ raw: UInt64?) -> UInt64? {
        guard let ms = raw, ms > 0 else { return nil }
        return ms
    }

    @inline(__always)
    public static func format(_ raw: UInt64?) -> String {
        guard let ms = sanitize(raw) else { return "—" }
        return "\(ms) ms"
    }
}

/// Suggested 1-click hot-applied rule returned inside `conn.diagnose` and sent to `conn.quick_rule`.
public struct LiveConnQuickRuleSuggestion: FlxJsonDecodable, FlxTestEquatable {
    public let matchKind: LiveConnQuickRuleMatchKind
    public let pattern: String
    public let action: LiveConnQuickRuleAction
    public let outbound: String?
    public let includeChildProcesses: Bool?

    public init(
        matchKind: LiveConnQuickRuleMatchKind,
        pattern: String,
        action: LiveConnQuickRuleAction,
        outbound: String? = nil,
        includeChildProcesses: Bool? = nil
    ) {
        self.matchKind = matchKind
        self.pattern = _flxTrim(pattern)
        self.action = action
        let cleanOut = _flxTrim(outbound)
        self.outbound = cleanOut.isEmpty ? nil : cleanOut
        self.includeChildProcesses = includeChildProcesses
    }

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        let kind = d.reqEnum("match_kind", LiveConnQuickRuleMatchKind.self, .domain)
        let pat = _flxTrim(d.reqStr("pattern"))
        let act = d.reqEnum("action", LiveConnQuickRuleAction.self, .proxy)
        guard d.ok, !pat.isEmpty else { return nil }
        let rawOut = _flxTrim(d.optStr("outbound"))
        self.matchKind = kind
        self.pattern = pat
        self.action = act
        self.outbound = rawOut.isEmpty ? nil : rawOut
        self.includeChildProcesses = d.optBool("include_child_processes")
    }
}

/// Filter counters returned by `conn.timeline`.
public struct LiveConnTimelineCounts: FlxJsonDecodable, FlxTestEquatable {
    public let all: Int
    public let slow: Int
    public let blocked: Int
    public let proxy: Int
    public let direct: Int

    public init(all: Int = 0, slow: Int = 0, blocked: Int = 0, proxy: Int = 0, direct: Int = 0) {
        self.all = max(0, all); self.slow = max(0, slow); self.blocked = max(0, blocked)
        self.proxy = max(0, proxy); self.direct = max(0, direct)
    }

    public init?(json: JSONValue) {
        guard let d = FlxJsonBox(json) else { return nil }
        guard d.optInt("all") != nil || d.optInt("proxy") != nil || d.optInt("direct") != nil else { return nil }
        all = max(0, d.int("all")); slow = max(0, d.int("slow")); blocked = max(0, d.int("blocked"))
        proxy = max(0, d.int("proxy")); direct = max(0, d.int("direct"))
    }

    public func count(for filter: LiveConnTimelineFilter) -> Int {
        switch filter {
        case .all: return all
        case .slow: return slow
        case .blocked: return blocked
        case .proxy: return proxy
        case .direct: return direct
        }
    }
}

/// Single connection item inside a `conn.timeline` group.
public struct LiveConnTimelineItem: FlxJsonDecodable, Identifiable, FlxTestEquatable {
    public let id: String
    public let host: String
    public let processName: String?
    public let appName: String?
    public let outbound: String
    public let status: String
    public let dnsMs: UInt64?
    public let connectMs: UInt64?
    public let tlsMs: UInt64?
    public let ttfbMs: UInt64?
    public let rttMs: UInt64?
    public let upBytes: UInt64
    public let downBytes: UInt64

    public init(
        id: String, host: String, processName: String? = nil, appName: String? = nil,
        outbound: String, status: String = "active",
        dnsMs: UInt64? = nil, connectMs: UInt64? = nil, tlsMs: UInt64? = nil,
        ttfbMs: UInt64? = nil, rttMs: UInt64? = nil,
        upBytes: UInt64 = 0, downBytes: UInt64 = 0
    ) {
        self.id = _flxTrim(id)
        self.host = LiveConnFormatter.sanitizeHost(host)
        let cleanProc = _flxTrim(processName)
        let cleanApp = _flxTrim(appName)
        self.processName = cleanProc.isEmpty ? nil : cleanProc
        self.appName = cleanApp.isEmpty ? nil : cleanApp
        self.outbound = _flxTrim(outbound)
        self.status = _flxTrim(status).isEmpty ? "active" : _flxTrim(status)
        self.dnsMs = LiveConnLatencyText.sanitize(dnsMs)
        self.connectMs = LiveConnLatencyText.sanitize(connectMs)
        self.tlsMs = LiveConnLatencyText.sanitize(tlsMs)
        self.ttfbMs = LiveConnLatencyText.sanitize(ttfbMs)
        self.rttMs = LiveConnLatencyText.sanitize(rttMs)
        self.upBytes = upBytes
        self.downBytes = downBytes
    }

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        let rawId = _flxTrim(d.reqStr("id"))
        let rawHost = d.reqStr("host")
        let rawOut = d.reqStr("outbound")
        guard d.ok, !rawId.isEmpty else { return nil }
        self.init(
            id: rawId, host: rawHost,
            processName: d.optStr("process_name"), appName: d.optStr("app_name"),
            outbound: rawOut, status: d.str("status", "active"),
            dnsMs: d.optU64("dns_ms"), connectMs: d.optU64("connect_ms"),
            tlsMs: d.optU64("tls_ms"), ttfbMs: d.optU64("ttfb_ms"), rttMs: d.optU64("rtt_ms"),
            upBytes: d.u64("up_bytes"), downBytes: d.u64("down_bytes")
        )
    }

    public var primaryLatencyMs: UInt64? { rttMs ?? ttfbMs }
    public var formattedLatencyText: String { LiveConnLatencyText.format(primaryLatencyMs) }

    public var isBlocked: Bool {
        let o = _flxLow(outbound); let s = _flxLow(status)
        return o == "reject" || o == "block" || s == "blocked" || s == "rejected"
    }

    public var isDirect: Bool { _flxLow(outbound) == "direct" }
    public var isProxy: Bool { !isDirect && !isBlocked }
    public var isSlow: Bool {
        let s = _flxLow(status)
        return s == "slow" || (rttMs ?? 0) >= 250 || (ttfbMs ?? 0) >= 500
    }
}

/// Single group returned by `conn.timeline`.
public struct LiveConnTimelineGroup: FlxJsonDecodable, Identifiable, FlxTestEquatable {
    public let key: String
    public let count: Int
    public let slowCount: Int
    public let blockedCount: Int
    public let connections: [LiveConnTimelineItem]

    public var id: String { key }

    public init(key: String, count: Int, slowCount: Int = 0, blockedCount: Int = 0, connections: [LiveConnTimelineItem]) {
        self.key = key
        self.count = max(count, connections.count)
        self.slowCount = max(0, slowCount)
        self.blockedCount = max(0, blockedCount)
        self.connections = connections
    }

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        let k = _flxTrim(d.reqStr("key"))
        guard d.ok else { return nil }
        let items = d.list("connections", LiveConnTimelineItem.self)
        self.key = k.isEmpty ? "—" : k
        self.count = max(d.int("count", items.count), items.count)
        self.slowCount = max(0, d.int("slow_count"))
        self.blockedCount = max(0, d.int("blocked_count"))
        self.connections = items
    }
}

/// Full grouped timeline snapshot returned by `conn.timeline`.
public struct LiveConnTimelineSnapshot: FlxJsonDecodable, FlxTestEquatable {
    public let groupBy: LiveConnTimelineGroupBy
    public let filter: LiveConnTimelineFilter
    public let total: Int
    public let counts: LiveConnTimelineCounts
    public let groups: [LiveConnTimelineGroup]

    public init(
        groupBy: LiveConnTimelineGroupBy,
        filter: LiveConnTimelineFilter,
        total: Int,
        counts: LiveConnTimelineCounts,
        groups: [LiveConnTimelineGroup]
    ) {
        self.groupBy = groupBy; self.filter = filter
        self.total = max(0, total); self.counts = counts; self.groups = groups
    }

    public init?(json: JSONValue) {
        guard let d = FlxJsonBox(json) else { return nil }
        guard d.o["groups"] != nil || d.o["counts"] != nil else { return nil }
        let gb = d.enumVal("group_by", LiveConnTimelineGroupBy.none)
        let flt = d.enumVal("filter", LiveConnTimelineFilter.all)
        let grps = d.list("groups", LiveConnTimelineGroup.self)
        let totalItems = grps.reduce(0) { $0 + $1.connections.count }
        let cnt = d.optObj("counts", LiveConnTimelineCounts.self)
            ?? LiveConnTimelineCounts(all: max(d.int("total", totalItems), totalItems))
        self.groupBy = gb; self.filter = flt
        self.total = max(d.int("total", totalItems), 0)
        self.counts = cnt; self.groups = grps
    }
}

/// Detailed diagnosis report returned by `conn.diagnose`.
public struct LiveConnDiagnosisReport: FlxJsonDecodable, FlxTestEquatable {
    public let verdict: LiveConnDiagnosisVerdict
    public let reason: String
    public let host: String
    public let processName: String?
    public let matchedRule: String?
    public let currentOutbound: String
    public let dnsMs: UInt64?
    public let connectMs: UInt64?
    public let tlsMs: UInt64?
    public let ttfbMs: UInt64?
    public let latencyMs: UInt64?
    public let suggestedRule: LiveConnQuickRuleSuggestion?

    public init(
        verdict: LiveConnDiagnosisVerdict, reason: String, host: String,
        processName: String? = nil, matchedRule: String? = nil, currentOutbound: String,
        dnsMs: UInt64? = nil, connectMs: UInt64? = nil, tlsMs: UInt64? = nil,
        ttfbMs: UInt64? = nil, latencyMs: UInt64? = nil,
        suggestedRule: LiveConnQuickRuleSuggestion? = nil
    ) {
        self.verdict = verdict
        self.reason = _flxTrim(reason)
        self.host = LiveConnFormatter.sanitizeHost(host)
        let cp = _flxTrim(processName); self.processName = cp.isEmpty ? nil : cp
        let cm = _flxTrim(matchedRule); self.matchedRule = cm.isEmpty ? nil : cm
        self.currentOutbound = _flxTrim(currentOutbound)
        self.dnsMs = LiveConnLatencyText.sanitize(dnsMs)
        self.connectMs = LiveConnLatencyText.sanitize(connectMs)
        self.tlsMs = LiveConnLatencyText.sanitize(tlsMs)
        self.ttfbMs = LiveConnLatencyText.sanitize(ttfbMs)
        self.latencyMs = LiveConnLatencyText.sanitize(latencyMs)
        self.suggestedRule = suggestedRule
    }

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        let v = d.reqEnum("verdict", LiveConnDiagnosisVerdict.self, .ok)
        let h = d.reqStr("host")
        let out = d.reqStr("current_outbound")
        guard d.ok, !_flxTrim(h).isEmpty else { return nil }
        self.init(
            verdict: v, reason: d.str("reason"), host: h,
            processName: d.optStr("process_name"), matchedRule: d.optStr("matched_rule"),
            currentOutbound: out,
            dnsMs: d.optU64("dns_ms"), connectMs: d.optU64("connect_ms"),
            tlsMs: d.optU64("tls_ms"), ttfbMs: d.optU64("ttfb_ms"),
            latencyMs: d.optU64("latency_ms"),
            suggestedRule: d.optObj("suggested_rule", LiveConnQuickRuleSuggestion.self)
        )
    }

    public var formattedDnsText: String { LiveConnLatencyText.format(dnsMs) }
    public var formattedConnectText: String { LiveConnLatencyText.format(connectMs) }
    public var formattedTlsText: String { LiveConnLatencyText.format(tlsMs) }
    public var formattedTtfbText: String { LiveConnLatencyText.format(ttfbMs) }
    public var formattedLatencyText: String { LiveConnLatencyText.format(latencyMs) }

    /// Primary quick rule action: daemon suggestion verbatim, or safe domain fallback for non-ok verdicts.
    public var effectiveQuickRule: LiveConnQuickRuleSuggestion? {
        if let s = suggestedRule, !s.pattern.isEmpty { return s }
        guard verdict != .ok, host != "—" else { return nil }
        let cleanHost = RuleTargetFormatter.liveConnectionRuleHost(from: host)
        guard !cleanHost.isEmpty else { return nil }
        let fallbackAction: LiveConnQuickRuleAction = verdict == .blocked ? .direct : .proxy
        return LiveConnQuickRuleSuggestion(matchKind: .domain, pattern: cleanHost, action: fallbackAction)
    }
}

/// Hot-applied rule confirmation returned by `conn.quick_rule`.
public struct LiveConnQuickRuleResult: FlxJsonDecodable, FlxTestEquatable {
    public let applied: Bool
    public let ruleId: String
    public let disconnectedCount: UInt32

    public init(applied: Bool, ruleId: String, disconnectedCount: UInt32 = 0) {
        self.applied = applied; self.ruleId = _flxTrim(ruleId); self.disconnectedCount = disconnectedCount
    }

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        let app = d.reqBool("applied")
        let rid = _flxTrim(d.reqStr("rule_id"))
        guard d.ok else { return nil }
        self.applied = app; self.ruleId = rid; self.disconnectedCount = d.u32("disconnected_count")
    }
}
