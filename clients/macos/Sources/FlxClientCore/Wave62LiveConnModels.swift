// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Filter selector for `conn.list` (`active` | `closed` | `all`), matching `ConnStateFilter`.
public enum LiveConnStateFilter: String, CaseIterable, Equatable, Sendable, Identifiable {
    case active, closed, all
    public var id: String { rawValue }
}

/// Lifecycle state of a tracked connection (`active` | `closed`), matching `ConnState`.
public enum LiveConnState: String, FlxDecodeOnlyModel, Equatable, Sendable {
    case active, closed
}

/// Whitelisted roaming trigger reasons (`interface_change` | `wake` | `manual`), matching `RoamReason`.
public enum NetworkRoamReason: String, FlxDecodeOnlyModel, Equatable, Sendable {
    case interfaceChange = "interface_change"
    case wake
    case manual
}

/// Single active or closed connection record returned by `conn.list`.
public struct LiveConnRecord: FlxDecodeOnlyModel, Identifiable, FlxTestEquatable {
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

    public init(from decoder: Decoder) throws {
        var d = try FlxDecodeBox(decoder)
        id = d.reqStr("id"); network = d.reqStr("network")
        host = d.reqStr("host"); port = d.reqU16("port")
        ruleType = d.reqStr("rule_type"); rulePayload = d.str("rule_payload")
        group = d.optStr("group"); outbound = d.reqStr("outbound")
        circleId = d.optStr("circle_id"); state = d.req("state", .active)
        uploadBytes = d.reqU64("upload_bytes"); downloadBytes = d.reqU64("download_bytes")
        startedAtMs = d.reqU64("started_at_ms"); closedAtMs = d.optU64("closed_at_ms")
        durationMs = d.reqU64("duration_ms")
        try d.finish()
    }

    public init(
        id: String, network: String, host: String, port: UInt16,
        ruleType: String, rulePayload: String, group: String? = nil,
        outbound: String, circleId: String? = nil, state: LiveConnState = .active,
        uploadBytes: UInt64 = 0, downloadBytes: UInt64 = 0,
        startedAtMs: UInt64 = 0, closedAtMs: UInt64? = nil, durationMs: UInt64 = 0
    ) {
        self.id = id; self.network = network; self.host = host; self.port = port
        self.ruleType = ruleType; self.rulePayload = rulePayload; self.group = group
        self.outbound = outbound; self.circleId = circleId; self.state = state
        self.uploadBytes = uploadBytes; self.downloadBytes = downloadBytes
        self.startedAtMs = startedAtMs; self.closedAtMs = closedAtMs; self.durationMs = durationMs
    }

    public var sanitizedHostPort: String {
        let cleanHost = LiveConnFormatter.sanitizeHost(host)
        return port > 0 ? "\(cleanHost):\(port)" : cleanHost
    }

    public var protocolBadge: String {
        network.trimmingCharacters(in: .whitespacesAndNewlines).uppercased()
    }

    public var ruleDisplay: String {
        let rt = ruleType.trimmingCharacters(in: .whitespacesAndNewlines)
        let rp = rulePayload.trimmingCharacters(in: .whitespacesAndNewlines)
        return rp.isEmpty ? rt : "\(rt) · \(rp)"
    }
}

/// Paginated response facts from `conn.list`.
public struct LiveConnListPage: FlxDecodeOnlyModel, FlxTestEquatable {
    public let stateVersion: UInt64
    public let state: String
    public let count: Int
    public let totalMatched: Int
    public let activeCount: Int
    public let closedHistoryCount: Int
    public let connections: [LiveConnRecord]

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        stateVersion = try c.u64("state_version"); state = try c.req("state")
        count = try c.req("count"); totalMatched = try c.req("total_matched")
        activeCount = try c.req("active_count"); closedHistoryCount = try c.req("closed_history_count")
        connections = try c.req("connections")
    }
}

/// Response facts from `conn.close`.
public struct LiveConnCloseResult: FlxDecodeOnlyModel, FlxTestEquatable {
    public let stateVersion: UInt64
    public let id: String
    public let closed: Bool
    public let cancelled: Bool

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        stateVersion = try c.u64("state_version"); id = try c.req("id")
        closed = try c.req("closed"); cancelled = try c.req("cancelled")
    }
}

/// Response facts from `conn.close_all`.
public struct LiveConnCloseAllResult: FlxDecodeOnlyModel, FlxTestEquatable {
    public let stateVersion: UInt64
    public let closedCount: Int
    public let closedIds: [String]
    public let remainingActive: Int
    public let outbound: String?
    public let circleId: String?
    public let ruleType: String?

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        stateVersion = try c.u64("state_version"); closedCount = try c.req("closed_count")
        closedIds = try c.req("closed_ids"); remainingActive = try c.req("remaining_active")
        outbound = try c.opt("outbound"); circleId = try c.opt("circle_id"); ruleType = try c.opt("rule_type")
    }
}

/// Per-outbound aggregated counters returned inside `conn.stats`.
public struct OutboundConnStats: FlxDecodeOnlyModel, FlxTestEquatable {
    public let activeCount: Int
    public let closedCount: Int
    public let totalCount: Int
    public let uploadBytes: UInt64
    public let downloadBytes: UInt64

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        activeCount = try c.req("active_count"); closedCount = try c.req("closed_count")
        totalCount = try c.req("total_count"); uploadBytes = try c.req("upload_bytes")
        downloadBytes = try c.req("download_bytes")
    }
}

/// Aggregate telemetry snapshot returned by `conn.stats`.
public struct LiveConnStatsSnapshot: FlxDecodeOnlyModel, FlxTestEquatable {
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

    public init(from decoder: Decoder) throws {
        var d = try FlxDecodeBox(decoder)
        stateVersion = d.u64("state_version"); activeCount = d.reqInt("active_count")
        closedHistoryCount = d.reqInt("closed_history_count"); maxActiveConns = d.reqInt("max_active_conns")
        maxHistoryConns = d.reqInt("max_history_conns"); totalOpened = d.reqU64("total_opened")
        totalClosed = d.reqU64("total_closed"); totalUploadBytes = d.reqU64("total_upload_bytes")
        totalDownloadBytes = d.reqU64("total_download_bytes"); byOutbound = d.opt("by_outbound") ?? [:]
        try d.finish()
    }
}

/// Response facts from `network.roam`.
public struct NetworkRoamReport: FlxDecodeOnlyModel, FlxTestEquatable {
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

    public init(from decoder: Decoder) throws {
        var d = try FlxDecodeBox(decoder)
        stateVersion = d.u64("state_version"); debounced = d.reqBool("debounced")
        roamEpoch = d.reqU64("roam_epoch"); roamCount = d.reqU64("roam_count")
        reason = d.req("reason", .manual); circleId = d.optStr("circle_id")
        closeStaleConns = d.reqBool("close_stale_conns"); probeTimeoutMs = d.reqU64("probe_timeout_ms")
        closedConns = d.reqInt("closed_conns"); closedTunnels = d.reqInt("closed_tunnels")
        refreshedCircles = d.reqArr("refreshed_circles"); refreshedPeers = d.reqInt("refreshed_peers")
        skippedRevokedPeers = d.reqInt("skipped_revoked_peers"); ladderReset = d.reqBool("ladder_reset")
        ladderScopesRefreshed = d.reqInt("ladder_scopes_refreshed"); clearedSessions = d.reqInt("cleared_sessions")
        clearedDnsEntries = d.reqInt("cleared_dns_entries"); lastRoamAtMs = d.reqU64("last_roam_at_ms")
        try d.finish()
    }
}

/// Read-only status snapshot returned by `network.roam_status`.
public struct NetworkRoamStatusSnapshot: FlxDecodeOnlyModel, FlxTestEquatable {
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

    public init(from decoder: Decoder) throws {
        var d = try FlxDecodeBox(decoder)
        stateVersion = d.u64("state_version"); roamEpoch = d.reqU64("roam_epoch")
        roamCount = d.reqU64("roam_count"); suppressedDebounces = d.reqU64("suppressed_debounces")
        inFlight = d.reqBool("in_flight"); lastRoamAtMs = d.optU64("last_roam_at_ms")
        lastReason = d.opt("last_reason"); lastCircleId = d.optStr("last_circle_id")
        closedConns = d.reqInt("closed_conns"); closedTunnels = d.reqInt("closed_tunnels")
        refreshedCircles = d.reqArr("refreshed_circles"); refreshedPeers = d.reqInt("refreshed_peers")
        skippedRevokedPeers = d.reqInt("skipped_revoked_peers"); ladderReset = d.reqBool("ladder_reset")
        ladderScopesRefreshed = d.reqInt("ladder_scopes_refreshed")
        circleProbeTimestampsMs = d.opt("circle_probe_timestamps_ms") ?? [:]
        try d.finish()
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

    public var isSheetPresented: Bool = false
    public var isWindowActive: Bool = true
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
    public var isWaterfallSupported: Bool = true
    public var isLoadingWaterfall: Bool = false
    public var replayingEntryIds: Set<String> = []
    public var isExportingHar: Bool = false
    public var lastExportedHar: CaptureHarExportResult? = nil

    public var isLoading: Bool = false
    public var isRoaming: Bool = false
    public var isClosingAll: Bool = false
    public var closingConnIds: Set<String> = []
    public var isConfirmingCloseAll: Bool = false

    public var statusBanner: String? = nil
    public var isStatusBannerError: Bool = false

    internal var pollTask: Task<Void, Never>?
    internal var bannerClearTask: Task<Void, Never>?
    internal var refreshTask: Task<Void, Never>?
    internal var waterfallTask: Task<Void, Never>?
    internal var liveConnRefreshGeneration: UInt64 = 0
    internal var waterfallRefreshGeneration: UInt64 = 0

    public var isPollingActive: Bool { pollTask != nil }
    public init() {}
    deinit { pollTask?.cancel(); bannerClearTask?.cancel(); refreshTask?.cancel(); waterfallTask?.cancel() }
}
