// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Forward-compatible fail-safe decoders and bounded client-side filter for Wave 84 capture RPCs.
public extension CaptureWaterfallSnapshot {
    /// Decode `capture.waterfall` facts with strict entry cap.
    /// Returns `nil` when `facts` has no recognized waterfall keys (legacy daemon degradation).
    @inline(never)
    private static func firstVal(_ d: [String: JSONValue], _ keys: String) -> JSONValue? {
        for k in keys.split(separator: " ") { if let v = d[String(k)] { return v } }
        return nil
    }
    @inline(never)
    private static func firstStr(_ d: [String: JSONValue], _ keys: String) -> String? {
        for k in keys.split(separator: " ") { if let s = d[String(k)]?.stringValue { return s } }
        return nil
    }
    @inline(never)
    private static func firstBool(_ d: [String: JSONValue], _ keys: String) -> Bool? {
        for k in keys.split(separator: " ") { if let b = d[String(k)]?.boolValue { return b } }
        return nil
    }
    @inline(never)
    private static func firstU64(_ d: [String: JSONValue], _ keys: String) -> UInt64? {
        for k in keys.split(separator: " ") { if let u = d[String(k)]?.uint64Value { return u } }
        return nil
    }
    @inline(never)
    private static func firstInt(_ a: [String: JSONValue], _ b: [String: JSONValue]?, _ keys: String) -> Int? {
        for src in [a, b].compactMap({ $0 }) {
            for k in keys.split(separator: " ") {
                guard let val = src[String(k)] else { continue }
                if case .int(let i) = val { return Int(i) }
                if case .double(let d) = val, d.isFinite { return Int(d.rounded()) }
            }
        }
        return nil
    }
    @inline(never)
    private static func firstMs(_ a: [String: JSONValue]?, _ b: [String: JSONValue], _ keys: String) -> UInt64? {
        for src in [a, b].compactMap({ $0 }) {
            for k in keys.split(separator: " ") {
                guard let val = src[String(k)] else { continue }
                if case .int(let i) = val, i > 0 { return UInt64(i) }
                if case .double(let d) = val, d.isFinite && d > 0 { return WaterfallTimingPhases.sanitizePositiveMs(d) }
            }
        }
        return nil
    }
    @inline(never)
    private static func asDict(_ v: JSONValue?) -> [String: JSONValue]? {
        if case .object(let d) = v { return d }
        return nil
    }

    static func decode(
        from facts: JSONValue,
        maxEntries: Int = CaptureWaterfallSnapshot.maxRenderedEntries
    ) -> CaptureWaterfallSnapshot? {
        guard case .object(let root) = facts, !root.isEmpty else { return nil }
        let entriesVal = firstVal(root, "entries items waterfall requests records")
        let rulesDict = asDict(firstVal(root, "rules rewrite stats"))
        guard entriesVal != nil || root["rewrite_rule_count"] != nil || root["mock_rule_count"] != nil || root["capture_enabled"] != nil else { return nil }

        let cap = max(1, maxEntries)
        var rawItems: [JSONValue] = []
        if case .array(let arr) = entriesVal { rawItems = arr }
        let decodedEntries = rawItems.prefix(cap).enumerated().compactMap { decodeEntry($1, fallbackIndex: $0) }

        let totalCount = firstInt(root, rulesDict, "total_count total total_captured count") ?? rawItems.count
        let rewriteCount = extractRuleCount(root: root, nested: rulesDict, countKeys: "rewrite_rule_count rewrite_rules_count active_rewrite_rules rewrite_count", arrayKey: "rewrite_rules")
        let mockCount = extractRuleCount(root: root, nested: rulesDict, countKeys: "mock_rule_count mock_rules_count active_mock_rules mock_count", arrayKey: "mock_rules")
        let enabled = firstBool(root, "capture_enabled enabled") ?? true
        let bypassedCount = firstInt(root, rulesDict, "bypassed_count privacy_bypassed_count")
        let stateVer = root["state_version"]?.uint64Value ?? 0

        return CaptureWaterfallSnapshot(
            entries: decodedEntries, totalCapturedCount: max(totalCount, rawItems.count),
            rewriteRuleCount: rewriteCount, mockRuleCount: mockCount, captureEnabled: enabled,
            bypassedCount: bypassedCount, stateVersion: stateVer, maxEntries: cap
        )
    }

    @inline(never)
    private static func decodeEntry(_ value: JSONValue, fallbackIndex: Int) -> WaterfallEntry? {
        guard case .object(let obj) = value else { return nil }
        let id = firstStr(obj, "id request_id entry_id") ?? "wf-\(fallbackIndex)"
        let method = firstStr(obj, "method verb") ?? "GET"
        let rawUrl = obj["url"]?.stringValue
        let host = firstStr(obj, "host url authority") ?? ""
        let explicitPath = firstStr(obj, "path uri") ?? ""
        let path: String = !explicitPath.isEmpty ? explicitPath : ((rawUrl?.isEmpty == false) ? CapturePrivacyGuard.sanitizeHostAndPath(host: rawUrl ?? "", path: nil).path : "")
        guard !_flxTrim(host).isEmpty else { return nil }

        let status = firstInt(obj, nil, "status_code status http_status")
        let tDict = asDict(firstVal(obj, "timings phases timing"))
        let timings = WaterfallTimingPhases(
            dnsMs: firstMs(tDict, obj, "dns_ms dns"),
            connectMs: firstMs(tDict, obj, "connect_ms connect tcp_ms"),
            tlsMs: firstMs(tDict, obj, "tls_ms tls ssl_ms handshake_ms"),
            ttfbMs: firstMs(tDict, obj, "ttfb_ms ttfb wait_ms first_byte_ms"),
            totalMs: firstMs(tDict, obj, "total_ms total duration_ms elapsed_ms")
        )
        return WaterfallEntry(
            id: id, method: method, host: host, path: path, statusCode: status, timings: timings,
            privacyBypassed: firstBool(obj, "privacy_bypassed bypassed sensitive_bypassed mitm_bypassed passthrough"),
            privacyReason: firstStr(obj, "privacy_reason bypass_reason bypassed_reason"),
            rewriteRuleName: firstStr(obj, "rewrite_rule rule_name mock_rule matched_rule_id"),
            isMocked: firstBool(obj, "mocked is_mocked") ?? (obj["mock_rule"] != nil),
            isRewritten: firstBool(obj, "rewritten is_rewritten") ?? (obj["rewrite_rule"] != nil),
            replayable: firstBool(obj, "replayable can_replay") ?? true,
            startedAtMs: firstU64(obj, "started_at_ms timestamp_ms"),
            responseBytes: firstU64(obj, "response_bytes bytes body_bytes")
        )
    }

    private static func extractRuleCount(root: [String: JSONValue], nested: [String: JSONValue]?, countKeys: String, arrayKey: String) -> Int {
        if let direct = firstInt(root, nested, countKeys) { return max(0, direct) }
        if case .array(let arr) = root[arrayKey] { return arr.count }
        if case .array(let arr) = nested?[arrayKey] { return arr.count }
        return 0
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
               let data = harObj.encodedJsonData(),
               let encoded = String(data: data, encoding: .utf8) {
                return encoded
            }
            if root["log"] != nil,
               let data = facts.encodedJsonData(),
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
