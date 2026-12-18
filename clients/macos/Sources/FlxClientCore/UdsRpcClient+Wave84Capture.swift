// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Strict parameter builders for Wave 84 `capture.waterfall` / `capture.replay` / `capture.export_har`.
public enum Wave84CaptureRpcParams {
    public static let minLimit = 1
    public static let defaultLimit = CaptureWaterfallSnapshot.maxRenderedEntries
    public static let maxLimit = 200

    private static func cleanOpt(_ raw: String?) -> String? {
        guard let raw else { return nil }
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? nil : trimmed
    }

    public static func waterfall(query: String? = nil, limit: Int? = defaultLimit) -> JSONValue {
        var obj: [String: JSONValue] = [:]
        if let host = cleanOpt(query) { obj["host"] = .string(host) }
        if let limit {
            let clamped = min(maxLimit, max(minLimit, limit))
            obj["limit"] = .int(Int64(clamped))
        }
        return .object(obj)
    }

    public static func replay(
        id: String,
        reason: String? = nil,
        actorKind: String = "human",
        actorId: String = "macos",
        trust: String = "trusted_user"
    ) -> JSONValue {
        let cleanId = id.trimmingCharacters(in: .whitespacesAndNewlines)
        return _flxActorParams(
            ["entry_id": .string(cleanId)],
            actorKind: actorKind,
            actorId: actorId,
            trust: trust,
            reason: cleanOpt(reason)
        )
    }

    /// Daemon enforces fail-closed HAR 1.2 redaction unconditionally; only send allowlisted params.
    public static func exportHar(
        query: String? = nil,
        limit: Int? = defaultLimit
    ) -> JSONValue {
        var obj: [String: JSONValue] = [:]
        if let host = cleanOpt(query) { obj["host"] = .string(host) }
        if let limit {
            let clamped = min(maxLimit, max(minLimit, limit))
            obj["limit"] = .int(Int64(clamped))
        }
        return .object(obj)
    }
}

/// Wave 84 on-demand traffic waterfall, replay, and sanitized HAR export JSON-RPC 2.0 wrappers.
public extension FlxRpcTransport {
    func captureWaterfall(
        query: String? = nil,
        limit: Int? = Wave84CaptureRpcParams.defaultLimit,
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await call(
            method: "capture.waterfall",
            params: Wave84CaptureRpcParams.waterfall(query: query, limit: limit),
            locale: locale
        )
    }

    func captureReplay(
        id: String,
        reason: String? = nil,
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await call(
            method: "capture.replay",
            params: Wave84CaptureRpcParams.replay(id: id, reason: reason),
            locale: locale
        )
    }

    func captureExportHar(
        query: String? = nil,
        limit: Int? = Wave84CaptureRpcParams.defaultLimit,
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await call(
            method: "capture.export_har",
            params: Wave84CaptureRpcParams.exportHar(query: query, limit: limit),
            locale: locale
        )
    }
}
