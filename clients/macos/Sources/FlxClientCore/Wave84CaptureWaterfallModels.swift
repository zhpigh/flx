// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Top-level segment selector inside `LiveConnectionsSheetView` (`Connections` | `Waterfall`).
public enum LiveConnSheetTab: String, CaseIterable, Equatable, Sendable, Identifiable {
    case connections
    case waterfall

    public var id: String { rawValue }
}

/// Measured timing breakdown for a captured request (DNS / Connect / TLS / TTFB / Total).
/// Enforces the zero-fake-`0 ms` invariant: missing, zero, or non-applicable phases stay `nil`
/// and are never rendered as fake green `0 ms`.
public struct WaterfallTimingPhases: Equatable, Sendable {
    public enum PhaseKind: String, CaseIterable, Equatable, Sendable {
        case dns
        case connect
        case tls
        case ttfb
    }

    public struct PhaseSegment: Equatable, Sendable {
        public let kind: PhaseKind
        public let durationMs: UInt64
        public let fraction: Double

        public init(kind: PhaseKind, durationMs: UInt64, fraction: Double) {
            self.kind = kind
            self.durationMs = durationMs
            self.fraction = fraction
        }
    }

    public let dnsMs: UInt64?
    public let connectMs: UInt64?
    public let tlsMs: UInt64?
    public let ttfbMs: UInt64?
    public let totalMs: UInt64?

    public init(
        dnsMs: UInt64? = nil,
        connectMs: UInt64? = nil,
        tlsMs: UInt64? = nil,
        ttfbMs: UInt64? = nil,
        totalMs: UInt64? = nil
    ) {
        self.dnsMs = Self.sanitizePositiveMs(dnsMs)
        self.connectMs = Self.sanitizePositiveMs(connectMs)
        self.tlsMs = Self.sanitizePositiveMs(tlsMs)
        self.ttfbMs = Self.sanitizePositiveMs(ttfbMs)
        self.totalMs = Self.sanitizePositiveMs(totalMs)
    }

    /// Normalize optional millisecond readings: `nil` and `0` strictly map to `nil`.
    public static func sanitizePositiveMs(_ raw: UInt64?) -> UInt64? {
        guard let ms = raw, ms > 0 else { return nil }
        return ms
    }

    /// Normalize optional floating-point millisecond readings: non-finite, `<= 0` map to `nil`.
    public static func sanitizePositiveMs(_ raw: Double?) -> UInt64? {
        guard let val = raw, val.isFinite, val > 0 else { return nil }
        return max(1, UInt64(val.rounded()))
    }

    /// Resolved positive total duration (explicit `totalMs` or sum of present positive phases), or `nil`.
    public var resolvedTotalMs: UInt64? {
        if let totalMs, totalMs > 0 { return totalMs }
        let sum = (dnsMs ?? 0) &+ (connectMs ?? 0) &+ (tlsMs ?? 0) &+ (ttfbMs ?? 0)
        return sum > 0 ? sum : nil
    }

    /// Human-readable duration string (`"42 ms"` or neutral `"—"`). Never renders `"0 ms"`.
    public var formattedTotalText: String {
        guard let total = resolvedTotalMs, total > 0 else { return "—" }
        return "\(total) ms"
    }

    /// Returns only measured positive phases with proportional fractions in `(0, 1]`.
    /// Inapplicable / zero / missing phases are strictly omitted.
    public func visibleSegments(scaleTotalMs: UInt64? = nil) -> [PhaseSegment] {
        let rawPairs: [(PhaseKind, UInt64?)] = [
            (.dns, dnsMs),
            (.connect, connectMs),
            (.tls, tlsMs),
            (.ttfb, ttfbMs)
        ]
        let present = rawPairs.compactMap { kind, ms -> (PhaseKind, UInt64)? in
            guard let ms, ms > 0 else { return nil }
            return (kind, ms)
        }
        guard !present.isEmpty else { return [] }
        let sumMs = present.reduce(UInt64(0)) { $0 &+ $1.1 }
        let baseScale = max(sumMs, max(resolvedTotalMs ?? 0, scaleTotalMs ?? 0))
        guard baseScale > 0 else { return [] }
        let denom = Double(baseScale)
        return present.map { kind, ms in
            let frac = min(1.0, max(0.0, Double(ms) / denom))
            return PhaseSegment(kind: kind, durationMs: ms, fraction: frac)
        }
    }
}

/// Single captured traffic row in the Wave 84 live waterfall.
public struct WaterfallEntry: Equatable, Identifiable, Sendable {
    public let id: String
    public let method: String
    public let host: String
    public let path: String
    public let statusCode: Int?
    public let timings: WaterfallTimingPhases
    public let privacyBypassed: Bool
    public let privacyReason: String?
    public let rewriteRuleName: String?
    public let isMocked: Bool
    public let isRewritten: Bool
    public let replayable: Bool
    public let startedAtMs: UInt64?
    public let responseBytes: UInt64?

    public init(
        id: String,
        method: String,
        host: String,
        path: String = "",
        statusCode: Int? = nil,
        timings: WaterfallTimingPhases = WaterfallTimingPhases(),
        privacyBypassed: Bool? = nil,
        privacyReason: String? = nil,
        rewriteRuleName: String? = nil,
        isMocked: Bool = false,
        isRewritten: Bool = false,
        replayable: Bool = true,
        startedAtMs: UInt64? = nil,
        responseBytes: UInt64? = nil
    ) {
        let sanitized = CapturePrivacyGuard.sanitizeHostAndPath(host: host, path: path)
        let cleanMethod = method.trimmingCharacters(in: .whitespacesAndNewlines).uppercased()
        self.id = id.trimmingCharacters(in: .whitespacesAndNewlines)
        self.method = cleanMethod.isEmpty ? "REQ" : cleanMethod
        self.host = sanitized.host
        self.path = sanitized.path
        if let code = statusCode, (100...599).contains(code) {
            self.statusCode = code
        } else {
            self.statusCode = nil
        }
        self.timings = timings
        let bypassed = CapturePrivacyGuard.isPrivacyBypassed(
            host: sanitized.host,
            daemonBypassedFlag: privacyBypassed,
            privacyReason: privacyReason
        )
        self.privacyBypassed = bypassed
        self.privacyReason = privacyReason?.trimmingCharacters(in: .whitespacesAndNewlines)
        let cleanRule = rewriteRuleName?.trimmingCharacters(in: .whitespacesAndNewlines)
        self.rewriteRuleName = (cleanRule?.isEmpty == false) ? cleanRule : nil
        self.isMocked = isMocked
        self.isRewritten = isRewritten
        self.replayable = bypassed ? false : replayable
        self.startedAtMs = startedAtMs
        self.responseBytes = responseBytes
    }

    public var displayHostPath: String {
        path.isEmpty ? host : "\(host)\(path)"
    }

    public var formattedStatusCode: String {
        guard let code = statusCode else { return "—" }
        return "\(code)"
    }

    /// Fail-closed: privacy-bypassed sensitive entries cannot be replayed.
    public var canReplay: Bool {
        !privacyBypassed && replayable && !id.isEmpty
    }
}

/// Bounded snapshot returned by `capture.waterfall`.
public struct CaptureWaterfallSnapshot: Equatable, Sendable {
    /// Strict UI render cap preventing main-thread jank on high-volume capture sessions.
    public static let maxRenderedEntries: Int = 120

    public let entries: [WaterfallEntry]
    public let totalCapturedCount: Int
    public let rewriteRuleCount: Int
    public let mockRuleCount: Int
    public let captureEnabled: Bool
    public let bypassedCount: Int
    public let stateVersion: UInt64

    public var totalActiveRuleCount: Int { rewriteRuleCount + mockRuleCount }
    public var isTruncated: Bool { totalCapturedCount > entries.count }

    public init(
        entries: [WaterfallEntry],
        totalCapturedCount: Int? = nil,
        rewriteRuleCount: Int = 0,
        mockRuleCount: Int = 0,
        captureEnabled: Bool = true,
        bypassedCount: Int? = nil,
        stateVersion: UInt64 = 0,
        maxEntries: Int = CaptureWaterfallSnapshot.maxRenderedEntries
    ) {
        let cap = max(1, maxEntries)
        let bounded = Array(entries.prefix(cap))
        self.entries = bounded
        self.totalCapturedCount = max(totalCapturedCount ?? entries.count, bounded.count)
        self.rewriteRuleCount = max(0, rewriteRuleCount)
        self.mockRuleCount = max(0, mockRuleCount)
        self.captureEnabled = captureEnabled
        self.bypassedCount = max(0, bypassedCount ?? bounded.filter(\.privacyBypassed).count)
        self.stateVersion = stateVersion
    }
}

/// Decoded result of `capture.replay`.
public struct CaptureReplayResult: Equatable, Sendable {
    public let sourceId: String
    public let replayedId: String?
    public let statusCode: Int?
    public let durationMs: UInt64?

    public init(sourceId: String, replayedId: String? = nil, statusCode: Int? = nil, durationMs: UInt64? = nil) {
        self.sourceId = sourceId
        self.replayedId = replayedId
        if let code = statusCode, (100...599).contains(code) {
            self.statusCode = code
        } else {
            self.statusCode = nil
        }
        self.durationMs = WaterfallTimingPhases.sanitizePositiveMs(durationMs)
    }
}

/// Decoded and guaranteed-sanitized HAR payload returned by `capture.export_har`.
public struct CaptureHarExportResult: Equatable, Sendable {
    public let harJson: String
    public let entryCount: Int
    public let redactedFieldCount: Int
    public let suggestedFilename: String

    public init(
        harJson: String,
        entryCount: Int,
        redactedFieldCount: Int = 0,
        suggestedFilename: String = "flx-capture-sanitized.har"
    ) {
        self.harJson = harJson
        self.entryCount = max(0, entryCount)
        self.redactedFieldCount = max(0, redactedFieldCount)
        let cleanName = suggestedFilename.trimmingCharacters(in: .whitespacesAndNewlines)
        if cleanName.isEmpty {
            self.suggestedFilename = "flx-capture-sanitized.har"
        } else if cleanName.lowercased().hasSuffix(".har") {
            self.suggestedFilename = cleanName
        } else {
            self.suggestedFilename = "\(cleanName).har"
        }
    }
}
