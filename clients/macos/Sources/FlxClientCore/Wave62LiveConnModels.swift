// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Filter selector for `conn.list` (`active` | `closed` | `all`), matching `ConnStateFilter`.
public enum LiveConnStateFilter: String, CaseIterable, Equatable, Sendable, Identifiable {
    case active, closed, all
    public var id: String { rawValue }
}

/// Lifecycle state of a tracked connection (`active` | `closed`), matching `ConnState`.
public enum LiveConnState: String, Equatable, Sendable {
    case active, closed
}

/// Whitelisted roaming trigger reasons (`interface_change` | `wake` | `manual`), matching `RoamReason`.
public enum NetworkRoamReason: String, Equatable, Sendable {
    case interfaceChange = "interface_change"
    case wake
    case manual
}

/// Single active or closed connection record returned by `conn.list`.
public struct LiveConnRecord: FlxJsonDecodable, Identifiable, FlxTestEquatable {
    public let id: String
    public let network: String
    public let host: String
    public let port: UInt16
    public let ruleType: String
    public let rulePayload: String
    public let group: String?
    public let outbound: String
    public let circleId: String?
    public let state: LiveConnState
    public let uploadBytes: UInt64
    public let downloadBytes: UInt64
    public let startedAtMs: UInt64
    public let closedAtMs: UInt64?
    public let durationMs: UInt64
    public let processName: String?
    public let appName: String?

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        id = d.reqStr("id"); network = d.reqStr("network")
        host = d.reqStr("host"); port = d.reqU16("port")
        ruleType = d.reqStr("rule_type"); rulePayload = d.str("rule_payload")
        group = d.optStr("group"); outbound = d.reqStr("outbound")
        circleId = d.optStr("circle_id"); state = d.reqEnum("state", LiveConnState.self, .active)
        uploadBytes = d.reqU64("upload_bytes"); downloadBytes = d.reqU64("download_bytes")
        startedAtMs = d.reqU64("started_at_ms"); closedAtMs = d.optU64("closed_at_ms")
        durationMs = d.reqU64("duration_ms")
        processName = d.optStr("process_name"); appName = d.optStr("app_name")
        guard d.ok else { return nil }
    }

    public init(
        id: String, network: String, host: String, port: UInt16,
        ruleType: String, rulePayload: String, group: String? = nil,
        outbound: String, circleId: String? = nil, state: LiveConnState = .active,
        uploadBytes: UInt64 = 0, downloadBytes: UInt64 = 0,
        startedAtMs: UInt64 = 0, closedAtMs: UInt64? = nil, durationMs: UInt64 = 0,
        processName: String? = nil, appName: String? = nil
    ) {
        self.id = id; self.network = network; self.host = host; self.port = port
        self.ruleType = ruleType; self.rulePayload = rulePayload; self.group = group
        self.outbound = outbound; self.circleId = circleId; self.state = state
        self.uploadBytes = uploadBytes; self.downloadBytes = downloadBytes
        self.startedAtMs = startedAtMs; self.closedAtMs = closedAtMs; self.durationMs = durationMs
        self.processName = processName; self.appName = appName
    }

    public var sanitizedHostPort: String {
        let cleanHost = LiveConnFormatter.sanitizeHost(host)
        return port > 0 ? "\(cleanHost):\(port)" : cleanHost
    }

    public var protocolBadge: String {
        _flxTrim(network).uppercased()
    }

    public var ruleDisplay: String {
        let rt = _flxTrim(ruleType)
        let rp = _flxTrim(rulePayload)
        return rp.isEmpty ? rt : "\(rt) · \(rp)"
    }
}

/// Paginated response facts from `conn.list`.
public struct LiveConnListPage: FlxJsonDecodable, FlxTestEquatable {
    public let stateVersion: UInt64
    public let state: String
    public let count: Int
    public let totalMatched: Int
    public let activeCount: Int
    public let closedHistoryCount: Int
    public let connections: [LiveConnRecord]

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        stateVersion = d.u64("state_version"); state = d.reqStr("state")
        count = d.reqInt("count"); totalMatched = d.reqInt("total_matched")
        activeCount = d.reqInt("active_count"); closedHistoryCount = d.reqInt("closed_history_count")
        connections = d.reqList("connections", LiveConnRecord.self)
        guard d.ok else { return nil }
    }
}

/// Response facts from `conn.close`.
public struct LiveConnCloseResult: FlxJsonDecodable, FlxTestEquatable {
    public let stateVersion: UInt64
    public let id: String
    public let closed: Bool
    public let cancelled: Bool

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        stateVersion = d.u64("state_version"); id = d.reqStr("id")
        closed = d.reqBool("closed"); cancelled = d.reqBool("cancelled")
        guard d.ok else { return nil }
    }
}

/// Response facts from `conn.close_all`.
public struct LiveConnCloseAllResult: FlxJsonDecodable, FlxTestEquatable {
    public let stateVersion: UInt64
    public let closedCount: Int
    public let closedIds: [String]
    public let remainingActive: Int
    public let outbound: String?
    public let circleId: String?
    public let ruleType: String?

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        stateVersion = d.u64("state_version"); closedCount = d.reqInt("closed_count")
        closedIds = d.reqArr("closed_ids"); remainingActive = d.reqInt("remaining_active")
        outbound = d.optStr("outbound"); circleId = d.optStr("circle_id"); ruleType = d.optStr("rule_type")
        guard d.ok else { return nil }
    }
}

/// Per-outbound aggregated counters returned inside `conn.stats`.
public struct OutboundConnStats: FlxJsonDecodable, FlxTestEquatable {
    public let activeCount: Int
    public let closedCount: Int
    public let totalCount: Int
    public let uploadBytes: UInt64
    public let downloadBytes: UInt64

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        activeCount = d.reqInt("active_count"); closedCount = d.reqInt("closed_count")
        totalCount = d.reqInt("total_count"); uploadBytes = d.reqU64("upload_bytes")
        downloadBytes = d.reqU64("download_bytes")
        guard d.ok else { return nil }
    }
}

/// Aggregate telemetry snapshot returned by `conn.stats`.
public struct LiveConnStatsSnapshot: FlxJsonDecodable, FlxTestEquatable {
    public let stateVersion: UInt64
    public let activeCount: Int
    public let closedHistoryCount: Int
    public let maxActiveConns: Int
    public let maxHistoryConns: Int
    public let totalOpened: UInt64
    public let totalClosed: UInt64
    public let totalUploadBytes: UInt64
    public let totalDownloadBytes: UInt64
    public let byOutbound: [String: OutboundConnStats]

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        stateVersion = d.u64("state_version"); activeCount = d.reqInt("active_count")
        closedHistoryCount = d.reqInt("closed_history_count"); maxActiveConns = d.reqInt("max_active_conns")
        maxHistoryConns = d.reqInt("max_history_conns"); totalOpened = d.reqU64("total_opened")
        totalClosed = d.reqU64("total_closed"); totalUploadBytes = d.reqU64("total_upload_bytes")
        totalDownloadBytes = d.reqU64("total_download_bytes"); byOutbound = d.objMap("by_outbound", OutboundConnStats.self)
        guard d.ok else { return nil }
    }
}

/// Response facts from `network.roam`.
public struct NetworkRoamReport: FlxJsonDecodable, FlxTestEquatable {
    public let stateVersion: UInt64
    public let debounced: Bool
    public let roamEpoch: UInt64
    public let roamCount: UInt64
    public let reason: NetworkRoamReason
    public let circleId: String?
    public let closeStaleConns: Bool
    public let probeTimeoutMs: UInt64
    public let closedConns: Int
    public let closedTunnels: Int
    public let refreshedCircles: [String]
    public let refreshedPeers: Int
    public let skippedRevokedPeers: Int
    public let ladderReset: Bool
    public let ladderScopesRefreshed: Int
    public let clearedSessions: Int
    public let clearedDnsEntries: Int
    public let lastRoamAtMs: UInt64

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        stateVersion = d.u64("state_version"); debounced = d.reqBool("debounced")
        roamEpoch = d.reqU64("roam_epoch"); roamCount = d.reqU64("roam_count")
        reason = d.reqEnum("reason", NetworkRoamReason.self, .manual); circleId = d.optStr("circle_id")
        closeStaleConns = d.reqBool("close_stale_conns"); probeTimeoutMs = d.reqU64("probe_timeout_ms")
        closedConns = d.reqInt("closed_conns"); closedTunnels = d.reqInt("closed_tunnels")
        refreshedCircles = d.reqArr("refreshed_circles"); refreshedPeers = d.reqInt("refreshed_peers")
        skippedRevokedPeers = d.reqInt("skipped_revoked_peers"); ladderReset = d.reqBool("ladder_reset")
        ladderScopesRefreshed = d.reqInt("ladder_scopes_refreshed"); clearedSessions = d.reqInt("cleared_sessions")
        clearedDnsEntries = d.reqInt("cleared_dns_entries"); lastRoamAtMs = d.reqU64("last_roam_at_ms")
        guard d.ok else { return nil }
    }
}

/// Read-only status snapshot returned by `network.roam_status`.
public struct NetworkRoamStatusSnapshot: FlxJsonDecodable, FlxTestEquatable {
    public let stateVersion: UInt64
    public let roamEpoch: UInt64
    public let roamCount: UInt64
    public let suppressedDebounces: UInt64
    public let inFlight: Bool
    public let lastRoamAtMs: UInt64?
    public let lastReason: NetworkRoamReason?
    public let lastCircleId: String?
    public let closedConns: Int
    public let closedTunnels: Int
    public let refreshedCircles: [String]
    public let refreshedPeers: Int
    public let skippedRevokedPeers: Int
    public let ladderReset: Bool
    public let ladderScopesRefreshed: Int
    public let circleProbeTimestampsMs: [String: UInt64]

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        stateVersion = d.u64("state_version"); roamEpoch = d.reqU64("roam_epoch")
        roamCount = d.reqU64("roam_count"); suppressedDebounces = d.reqU64("suppressed_debounces")
        inFlight = d.reqBool("in_flight"); lastRoamAtMs = d.optU64("last_roam_at_ms")
        lastReason = d.optEnum("last_reason", NetworkRoamReason.self); lastCircleId = d.optStr("last_circle_id")
        closedConns = d.reqInt("closed_conns"); closedTunnels = d.reqInt("closed_tunnels")
        refreshedCircles = d.reqArr("refreshed_circles"); refreshedPeers = d.reqInt("refreshed_peers")
        skippedRevokedPeers = d.reqInt("skipped_revoked_peers"); ladderReset = d.reqBool("ladder_reset")
        ladderScopesRefreshed = d.reqInt("ladder_scopes_refreshed")
        var tsMap: [String: UInt64] = [:]
        if case .object(let rawMap) = d.o["circle_probe_timestamps_ms"] {
            for (k, v) in rawMap { if let u = v.uint64Value { tsMap[k] = u } }
        }
        circleProbeTimestampsMs = tsMap
        guard d.ok else { return nil }
    }
}

/// Formatting, host desensitization, and client-side search helpers for Live Connections.
public enum LiveConnFormatter {
    public static func formatBytes(_ bytes: UInt64) -> String { TrafficFormatter.formatBytes(bytes) }

    public static func formatDuration(_ durationMs: UInt64) -> String {
        if durationMs < 1_000 { return "<1s" }
        let totalSecs = durationMs / 1_000
        if totalSecs < 60 { return "\(totalSecs)s" }
        let mins = totalSecs / 60
        let secs = totalSecs % 60
        if mins < 60 { return secs == 0 ? "\(mins)m" : "\(mins)m \(secs)s" }
        let hours = mins / 60
        let remMins = mins % 60
        return remMins == 0 ? "\(hours)h" : "\(hours)h \(remMins)m"
    }

    public static func formatClockTime(epochMs: UInt64) -> String { LogSanitizer.formatTimestamp(epochMs) }

    /// Strip control/invisible chars and any accidental userinfo credentials (`user:pass@host`).
    public static func sanitizeHost(_ raw: String) -> String {
        let filteredScalars = raw.unicodeScalars.filter { scalar in
            let v = scalar.value
            if v < 0x20 || v == 0x7F { return false }
            if (0x200B...0x200F).contains(v) || (0x202A...0x202E).contains(v) || v == 0xFEFF { return false }
            return true
        }
        var clean = String(String.UnicodeScalarView(filteredScalars)).trimmingCharacters(in: .whitespacesAndNewlines)
        if let atIdx = clean.lastIndex(of: "@") { clean = String(clean[clean.index(after: atIdx)...]) }
        if let qIdx = clean.firstIndex(of: "?") { clean = String(clean[..<qIdx]) }
        return clean.isEmpty ? "—" : clean
    }

    /// Client-side case-insensitive filter across host, port, rule type/payload, outbound, group, circle, and network.
    public static func filterRecords(_ records: [LiveConnRecord], query rawQuery: String) -> [LiveConnRecord] {
        let tokens = rawQuery
            .trimmingCharacters(in: .whitespacesAndNewlines)
            .lowercased()
            .split(whereSeparator: \.isWhitespace)
            .map(String.init)
        guard !tokens.isEmpty else { return records }
        return records.filter { rec in
            let haystack = [
                rec.host, "\(rec.port)", rec.network, rec.ruleType,
                rec.rulePayload, rec.outbound, rec.group ?? "", rec.circleId ?? ""
            ].joined(separator: " ").lowercased()
            return tokens.allSatisfy { haystack.contains($0) }
        }
    }
}

/// Compact mutable state container for Wave 62 Live Connections & Roaming UI (mirrors `Wave54ConfigState`).
public final class Wave62LiveConnState: @unchecked Sendable {
    internal var onChange: (() -> Void)?
    public func notifyChange() { onChange?() }
    private var _b: UInt32 = (1 << 1) | (1 << 2) | (1 << 10) | (1 << 11)
    @inline(__always) private func _g(_ i: UInt32) -> Bool { (_b & (1 << i)) != 0 }
    @inline(__always) private func _s(_ i: UInt32, _ v: Bool) { if v { _b |= (1 << i) } else { _b &= ~(1 << i) } }

    public var isSheetPresented: Bool { get { _g(0) } set { _s(0, newValue) } }
    public var isWindowActive: Bool { get { _g(1) } set { _s(1, newValue) } }
    public var activeTab: LiveConnSheetTab = .connections
    public var stateFilter: LiveConnStateFilter = .active
    public var searchQuery: String = ""

    public var connections: [LiveConnRecord] = []
    public var stats: LiveConnStatsSnapshot? = nil
    public var roamStatus: NetworkRoamStatusSnapshot? = nil
    public var lastRoamReport: NetworkRoamReport? = nil
    public var l1Observability: L1ObservabilitySnapshot? = nil
    public var activeCount: Int = 0
    public var closedHistoryCount: Int = 0

    // Wave 84C: On-demand traffic waterfall, replay, and sanitized HAR export state
    public var waterfallSnapshot: CaptureWaterfallSnapshot? = nil
    public var isWaterfallSupported: Bool { get { _g(2) } set { _s(2, newValue) } }
    public var isLoadingWaterfall: Bool { get { _g(3) } set { _s(3, newValue) } }
    public var replayingEntryIds: Set<String> = []
    public var isExportingHar: Bool { get { _g(4) } set { _s(4, newValue) } }
    public var lastExportedHar: CaptureHarExportResult? = nil

    public var isLoading: Bool { get { _g(5) } set { _s(5, newValue) } }
    public var isRoaming: Bool { get { _g(6) } set { _s(6, newValue) } }
    public var isClosingAll: Bool { get { _g(7) } set { _s(7, newValue) } }
    public var closingConnIds: Set<String> = []
    public var isConfirmingCloseAll: Bool { get { _g(8) } set { _s(8, newValue) } }

    public var statusBanner: String? = nil
    public var isStatusBannerError: Bool { get { _g(9) } set { _s(9, newValue) } }

    // Wave 90C: Live timeline grouping/filter, 1-click diagnosis, and 1-click hot rule apply
    public var isTimelineSupported: Bool { get { _g(10) } set { _s(10, newValue) } }
    public var isDiagnoseSupported: Bool { get { _g(11) } set { _s(11, newValue) } }
    public var isApplyingQuickRule: Bool { get { _g(12) } set { _s(12, newValue) } }
    public var timelineGroupBy: LiveConnTimelineGroupBy = .none
    public var timelineFilter: LiveConnTimelineFilter = .all
    public var timelineSnapshot: LiveConnTimelineSnapshot? = nil
    public var diagnosedConnId: String? = nil
    public var diagnosingConnId: String? = nil
    public var activeDiagnosis: LiveConnDiagnosisReport? = nil

    internal var pollTask: Task<Void, Never>?
    internal var bannerClearTask: Task<Void, Never>?
    internal var refreshTask: Task<Void, Never>?
    internal var waterfallTask: Task<Void, Never>?
    internal var timelineTask: Task<Void, Never>?
    internal var liveConnRefreshGeneration: UInt64 = 0
    internal var waterfallRefreshGeneration: UInt64 = 0
    internal var timelineRefreshGeneration: UInt64 = 0

    public var isPollingActive: Bool { pollTask != nil }
    public init() {}
    deinit { pollTask?.cancel(); bannerClearTask?.cancel(); refreshTask?.cancel(); waterfallTask?.cancel(); timelineTask?.cancel() }
}
