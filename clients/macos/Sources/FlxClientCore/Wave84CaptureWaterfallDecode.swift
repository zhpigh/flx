// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Forward-compatible fail-safe decoders and bounded client-side filter for Wave 84 capture RPCs.
public extension CaptureWaterfallSnapshot {
    /// Decode `capture.waterfall` facts with strict entry cap.
    /// Returns `nil` when `facts` has no recognized waterfall keys (legacy daemon degradation).
    static func decode(
        from facts: JSONValue,
        maxEntries: Int = CaptureWaterfallSnapshot.maxRenderedEntries
    ) -> CaptureWaterfallSnapshot? {
        guard case .object(let root) = facts, !root.isEmpty else { return nil }
        let entriesVal = root["entries"] ?? root["items"] ?? root["waterfall"] ?? root["requests"] ?? root["records"]
        let rulesObj = root["rules"] ?? root["rewrite"] ?? root["stats"]
        let hasKnownField = entriesVal != nil
            || root["rewrite_rule_count"] != nil
            || root["mock_rule_count"] != nil
            || root["capture_enabled"] != nil
        guard hasKnownField else { return nil }

        let cap = max(1, maxEntries)
        var rawItems: [JSONValue] = []
        if case .array(let arr) = entriesVal {
            rawItems = arr
        }
        let decodedEntries: [WaterfallEntry] = rawItems.prefix(cap).enumerated().compactMap { idx, item in
            decodeEntry(item, fallbackIndex: idx)
        }

        let totalCount = extractInt(from: [root, rulesObj], keys: ["total_count", "total", "total_captured", "count"])
            ?? rawItems.count
        let rewriteCount = extractRuleCount(
            root: root,
            nested: rulesObj,
            countKeys: ["rewrite_rule_count", "rewrite_rules_count", "active_rewrite_rules", "rewrite_count"],
            arrayKeys: ["rewrite_rules"]
        )
        let mockCount = extractRuleCount(
            root: root,
            nested: rulesObj,
            countKeys: ["mock_rule_count", "mock_rules_count", "active_mock_rules", "mock_count"],
            arrayKeys: ["mock_rules"]
        )
        let enabled = root["capture_enabled"]?.boolValue ?? root["enabled"]?.boolValue ?? true
        let bypassedCount = extractInt(from: [root, rulesObj], keys: ["bypassed_count", "privacy_bypassed_count"])
        let stateVer = root["state_version"]?.uint64Value ?? 0

        return CaptureWaterfallSnapshot(
            entries: decodedEntries,
            totalCapturedCount: max(totalCount, rawItems.count),
            rewriteRuleCount: rewriteCount,
            mockRuleCount: mockCount,
            captureEnabled: enabled,
            bypassedCount: bypassedCount,
            stateVersion: stateVer,
            maxEntries: cap
        )
    }

    private static func decodeEntry(_ value: JSONValue, fallbackIndex: Int) -> WaterfallEntry? {
        guard case .object(let obj) = value else { return nil }
        let id = obj["id"]?.stringValue
            ?? obj["request_id"]?.stringValue
            ?? obj["entry_id"]?.stringValue
            ?? "wf-\(fallbackIndex)"
        let method = obj["method"]?.stringValue ?? obj["verb"]?.stringValue ?? "GET"
        let rawUrl = obj["url"]?.stringValue
        let host = obj["host"]?.stringValue ?? rawUrl ?? obj["authority"]?.stringValue ?? ""
        let explicitPath = obj["path"]?.stringValue ?? obj["uri"]?.stringValue ?? ""
        let path: String = {
            if !explicitPath.isEmpty { return explicitPath }
            if let rawUrl, !rawUrl.isEmpty {
                return CapturePrivacyGuard.sanitizeHostAndPath(host: rawUrl, path: nil).path
            }
            return ""
        }()
        guard !host.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return nil }

        let status = extractInt(from: [obj], keys: ["status_code", "status", "http_status"])
        let timingsObj = obj["timings"] ?? obj["phases"] ?? obj["timing"]
        let timings = WaterfallTimingPhases(
            dnsMs: extractPositiveMs(from: [timingsObj, obj], keys: ["dns_ms", "dns"]),
            connectMs: extractPositiveMs(from: [timingsObj, obj], keys: ["connect_ms", "connect", "tcp_ms"]),
            tlsMs: extractPositiveMs(from: [timingsObj, obj], keys: ["tls_ms", "tls", "ssl_ms", "handshake_ms"]),
            ttfbMs: extractPositiveMs(from: [timingsObj, obj], keys: ["ttfb_ms", "ttfb", "wait_ms", "first_byte_ms"]),
            totalMs: extractPositiveMs(from: [timingsObj, obj], keys: ["total_ms", "total", "duration_ms", "elapsed_ms"])
        )

        let daemonBypassed = obj["privacy_bypassed"]?.boolValue
            ?? obj["bypassed"]?.boolValue
            ?? obj["sensitive_bypassed"]?.boolValue
            ?? obj["mitm_bypassed"]?.boolValue
            ?? obj["passthrough"]?.boolValue
        let privacyReason = obj["privacy_reason"]?.stringValue
            ?? obj["bypass_reason"]?.stringValue
            ?? obj["bypassed_reason"]?.stringValue
        let ruleName = obj["rewrite_rule"]?.stringValue
            ?? obj["rule_name"]?.stringValue
            ?? obj["mock_rule"]?.stringValue
            ?? obj["matched_rule_id"]?.stringValue
        let isMocked = obj["mocked"]?.boolValue ?? obj["is_mocked"]?.boolValue ?? (obj["mock_rule"] != nil)
        let isRewritten = obj["rewritten"]?.boolValue ?? obj["is_rewritten"]?.boolValue ?? (obj["rewrite_rule"] != nil)
        let replayable = obj["replayable"]?.boolValue ?? obj["can_replay"]?.boolValue ?? true
        let startedAtMs = obj["started_at_ms"]?.uint64Value ?? obj["timestamp_ms"]?.uint64Value
        let respBytes = obj["response_bytes"]?.uint64Value ?? obj["bytes"]?.uint64Value ?? obj["body_bytes"]?.uint64Value

        return WaterfallEntry(
            id: id,
            method: method,
            host: host,
            path: path,
            statusCode: status,
            timings: timings,
            privacyBypassed: daemonBypassed,
            privacyReason: privacyReason,
            rewriteRuleName: ruleName,
            isMocked: isMocked,
            isRewritten: isRewritten,
            replayable: replayable,
            startedAtMs: startedAtMs,
            responseBytes: respBytes
        )
    }

    private static func extractRuleCount(
        root: [String: JSONValue],
        nested: JSONValue?,
        countKeys: [String],
        arrayKeys: [String]
    ) -> Int {
        if let direct = extractInt(from: [root, nested], keys: countKeys) {
            return max(0, direct)
        }
        for key in arrayKeys {
            if case .array(let arr) = root[key] { return arr.count }
            if let nested, case .array(let arr) = nested[key] { return arr.count }
        }
        return 0
    }

    private static func extractInt(from sources: [Any?], keys: [String]) -> Int? {
        for source in sources {
            for key in keys {
                guard let val = lookupValue(in: source, key: key) else { continue }
                if case .int(let i) = val { return Int(i) }
                if case .double(let d) = val, d.isFinite { return Int(d.rounded()) }
            }
        }
        return nil
    }

    private static func extractPositiveMs(from sources: [Any?], keys: [String]) -> UInt64? {
        for source in sources {
            for key in keys {
                guard let val = lookupValue(in: source, key: key) else { continue }
                switch val {
                case .int(let i) where i > 0:
                    return UInt64(i)
                case .double(let d) where d.isFinite && d > 0:
                    return WaterfallTimingPhases.sanitizePositiveMs(d)
                default:
                    continue
                }
            }
        }
        return nil
    }

    private static func lookupValue(in source: Any?, key: String) -> JSONValue? {
        if let dict = source as? [String: JSONValue] { return dict[key] }
        if let jv = source as? JSONValue, case .object(let dict) = jv { return dict[key] }
        return nil
    }
}

public extension CaptureReplayResult {
    static func decode(from facts: JSONValue, fallbackSourceId: String) -> CaptureReplayResult {
        guard case .object(let root) = facts else {
            return CaptureReplayResult(sourceId: fallbackSourceId)
        }
        let sourceId = root["source_entry_id"]?.stringValue
            ?? root["source_id"]?.stringValue
            ?? root["id"]?.stringValue
            ?? fallbackSourceId
        let replayedId = root["replay_entry_id"]?.stringValue
            ?? root["replayed_id"]?.stringValue
            ?? root["new_id"]?.stringValue
        let status: Int? = {
            if case .int(let i) = root["status_code"] ?? root["status"] { return Int(i) }
            return nil
        }()
        let rawMs = root["duration_ms"]?.uint64Value ?? root["total_ms"]?.uint64Value ?? root["elapsed_ms"]?.uint64Value
        return CaptureReplayResult(
            sourceId: sourceId,
            replayedId: replayedId,
            statusCode: status,
            durationMs: rawMs
        )
    }
}

public extension CaptureHarExportResult {
    /// Decode `capture.export_har` facts and enforce client-side defense-in-depth redaction.
    static func decode(from facts: JSONValue) -> CaptureHarExportResult? {
        guard case .object(let root) = facts, !root.isEmpty else { return nil }
        let rawJson: String? = {
            if let s = root["har_json"]?.stringValue, !s.isEmpty { return s }
            if let s = root["har"]?.stringValue, !s.isEmpty { return s }
            if let s = root["content"]?.stringValue, !s.isEmpty { return s }
            if let s = root["payload"]?.stringValue, !s.isEmpty { return s }
            if let harObj = root["har"], case .object = harObj,
               let data = try? JSONEncoder().encode(harObj),
               let encoded = String(data: data, encoding: .utf8) {
                return encoded
            }
            if root["log"] != nil,
               let data = try? JSONEncoder().encode(facts),
               let encoded = String(data: data, encoding: .utf8) {
                return encoded
            }
            return nil
        }()
        guard let rawJson else { return nil }

        let sanitized = CaptureHarSanitizer.sanitizeIfNeeded(rawJson)
        let daemonRedacted: Int = {
            if case .int(let i) = root["redacted_count"] ?? root["redacted_fields"] ?? root["sanitized_count"] {
                return max(0, Int(i))
            }
            return 0
        }()
        let count: Int = {
            if case .int(let i) = root["entry_count"] ?? root["entries_count"] ?? root["count"] {
                return max(0, Int(i))
            }
            if let data = sanitized.json.data(using: .utf8),
               let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
               let log = obj["log"] as? [String: Any],
               let entries = log["entries"] as? [Any] {
                return entries.count
            }
            return 0
        }()
        let filename = root["filename"]?.stringValue
            ?? root["suggested_filename"]?.stringValue
            ?? "flx-capture-sanitized.har"

        return CaptureHarExportResult(
            harJson: sanitized.json,
            entryCount: count,
            redactedFieldCount: daemonRedacted + sanitized.redactedCount,
            suggestedFilename: filename
        )
    }
}

/// Client-side bounded filter for waterfall entries.
public enum CaptureWaterfallFormatter {
    public static func filterEntries(
        _ entries: [WaterfallEntry],
        query rawQuery: String,
        maxCount: Int = CaptureWaterfallSnapshot.maxRenderedEntries
    ) -> [WaterfallEntry] {
        let cap = max(1, maxCount)
        let tokens = rawQuery
            .trimmingCharacters(in: .whitespacesAndNewlines)
            .lowercased()
            .split(whereSeparator: \.isWhitespace)
            .map(String.init)
        guard !tokens.isEmpty else {
            return Array(entries.prefix(cap))
        }
        var matched: [WaterfallEntry] = []
        matched.reserveCapacity(min(cap, entries.count))
        for entry in entries {
            let haystack = [
                entry.method,
                entry.host,
                entry.path,
                entry.formattedStatusCode,
                entry.rewriteRuleName ?? "",
                entry.privacyReason ?? ""
            ].joined(separator: " ").lowercased()
            if tokens.allSatisfy({ haystack.contains($0) }) {
                matched.append(entry)
                if matched.count >= cap { break }
            }
        }
        return matched
    }
}
