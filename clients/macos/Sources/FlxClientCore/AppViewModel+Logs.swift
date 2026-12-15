// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Sanitized runtime log aggregation, filtering, copy export, and clear helpers on `AppViewModel`.
@MainActor
public extension AppViewModel {
    /// Append a sanitized client-side runtime event to the bounded 200-entry ring buffer.
    func appendRuntimeLog(
        category: RuntimeLogCategory,
        source: RuntimeLogSource,
        summary: String,
        detail: String? = nil,
        actorId: String? = "macos"
    ) {
        let nowMs = UInt64(max(0, nowProvider().timeIntervalSince1970 * 1000.0))
        let entry = RuntimeLogEntry(
            id: "rt-\(nowMs)-\(UUID().uuidString.prefix(6))",
            timestampMs: nowMs,
            category: category,
            source: source,
            summary: summary,
            detail: detail,
            actorId: actorId
        )
        runtimeLogEvents.insert(entry, at: 0)
        if runtimeLogEvents.count > 200 {
            runtimeLogEvents.removeLast(runtimeLogEvents.count - 200)
        }
    }

    /// Refresh audit ledger and active connections for the standalone Logs page.
    func refreshLogs() async {
        let locale = localeStore.requestedLocale
        let auditEnv = await transport.listAudit(locale: locale)
        if auditEnv.ok, let decoded = auditEnv.facts["entries"]?.decode([AuditEntry].self) {
            auditEntries = decoded
        }
        if connectionPhase == .connected && isSysProxyEnabled {
            await fetchConnections()
        }
    }

    /// Clear currently visible logs cleanly; only new events arriving after clear will appear.
    func clearLogs() {
        runtimeLogEvents.removeAll()
        logsClearedAtMs = UInt64(max(0, nowProvider().timeIntervalSince1970 * 1000.0))
        hiddenAuditSeqWatermark = auditEntries.map(\.seq).max() ?? hiddenAuditSeqWatermark
        hiddenConnectionIdsOnClear = Set(recentConnections.map(\.id))
    }

    /// Aggregated, strictly sanitized logs filtered by category and search query (newest first).
    func aggregatedLogs(
        filter: RuntimeLogCategory = .all,
        searchQuery: String = ""
    ) -> [RuntimeLogEntry] {
        var combined: [RuntimeLogEntry] = runtimeLogEvents

        for entry in auditEntries where entry.seq > hiddenAuditSeqWatermark {
            if logsClearedAtMs > 0 && entry.timestampMs <= logsClearedAtMs { continue }
            combined.append(
                RuntimeLogEntry(
                    id: "audit-\(entry.seq)",
                    timestampMs: entry.timestampMs,
                    category: classifyAuditEntry(entry),
                    source: .audit,
                    summary: entry.reason.isEmpty ? entry.stage : entry.reason,
                    detail: "\(entry.stage) · \(entry.code.rawValue)",
                    actorId: entry.actorId
                )
            )
        }

        for conn in recentConnections where !hiddenConnectionIdsOnClear.contains(conn.id) {
            if logsClearedAtMs > 0 && conn.startedAtMs <= logsClearedAtMs { continue }
            combined.append(
                RuntimeLogEntry(
                    id: "conn-\(conn.id)",
                    timestampMs: conn.startedAtMs,
                    category: .connection,
                    source: .connection,
                    summary: "\(conn.target) -> \(conn.outbound) (\(conn.ruleMatch))",
                    detail: "\(conn.protocolName.uppercased()) · ↑ \(TrafficFormatter.formatBytes(conn.upBytes)) ↓ \(TrafficFormatter.formatBytes(conn.downBytes))",
                    actorId: nil
                )
            )
        }

        combined.sort { lhs, rhs in
            lhs.timestampMs != rhs.timestampMs ? lhs.timestampMs > rhs.timestampMs : lhs.id > rhs.id
        }

        let trimmed = searchQuery.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        return combined.filter { entry in
            if filter != .all && entry.category != filter { return false }
            guard !trimmed.isEmpty else { return true }
            return entry.summary.lowercased().contains(trimmed)
                || (entry.detail?.lowercased().contains(trimmed) ?? false)
                || (entry.actorId?.lowercased().contains(trimmed) ?? false)
        }
    }

    /// Format filtered, sanitized log entries into multi-line clipboard text.
    func formattedLogsForCopy(
        filter: RuntimeLogCategory = .all,
        searchQuery: String = ""
    ) -> String {
        aggregatedLogs(filter: filter, searchQuery: searchQuery)
            .map { LogSanitizer.formatCopyLine($0) }
            .joined(separator: "\n")
    }

    private func classifyAuditEntry(_ entry: AuditEntry) -> RuntimeLogCategory {
        if entry.code != .ok { return .warning }
        let stage = entry.stage.lowercased()
        let key = entry.messageKey.lowercased()
        if stage.contains("reject") || stage.contains("rollback") || stage.contains("expired") || stage.contains("fail") {
            return .warning
        }
        if stage.contains("rule") || stage.contains("mode") || key.contains("rule") || key.contains("mode") {
            return .rule
        }
        return .connection
    }
}
