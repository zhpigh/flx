// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 14C control-plane decoupling & observability helpers on `AppViewModel`:
/// - Per-node override policies (`followGlobal` / `forceGlobal` / `ruleOnly`) persisted locally
/// - Global subscription refresh (`sub.list` -> `sub.refresh`) without touching custom rules
/// - Strictly sanitized runtime log aggregation across connections, latency, rules, recovery, and audit
@MainActor
public extension AppViewModel {
    // MARK: - Per-Node Override Policies

    /// Node currently shown in the right Node Details drawer (independent of active default exit
    /// so `ruleOnly` nodes can always be inspected, latency-tested, or reverted).
    var inspectedOutboundNode: OutboundNode? {
        if let name = inspectedNodeName, let match = nodes.first(where: { $0.name == name }) {
            return match
        }
        return activeOutboundNode ?? userNodes.first
    }

    /// Resolved override policy for a given node (defaults to `.followGlobal`).
    func overridePolicy(for nodeName: String) -> NodeOverridePolicy {
        nodeOverridePolicies[nodeName] ?? .followGlobal
    }

    /// Synchronize `globalPreferredMode` from daemon snapshots whenever no per-node mode override is active.
    internal func syncGlobalModeFromSnapshot(_ snapshot: StatusSnapshot) {
        let activePolicy = overridePolicy(for: snapshot.selectedOutbound)
        if activePolicy == .forceGlobal && snapshot.mode == .global && globalPreferredMode != .global {
            isModeOverriddenByNode = true
            return
        }
        if !isModeOverriddenByNode {
            if globalPreferredMode != snapshot.mode {
                globalPreferredMode = snapshot.mode
                nodeOverrideStore.saveGlobalPreferredMode(snapshot.mode)
            }
        }
    }

    /// Update and persist a node's override policy, immediately reconciling active mode or default exit.
    func setNodeOverridePolicy(_ policy: NodeOverridePolicy, for nodeName: String) async {
        if policy == .followGlobal {
            nodeOverridePolicies.removeValue(forKey: nodeName)
        } else {
            nodeOverridePolicies[nodeName] = policy
        }
        nodeOverrideStore.savePolicies(nodeOverridePolicies)
        inspectedNodeName = nodeName

        appendRuntimeLog(
            category: .rule,
            source: .rule,
            summary: "\(nodeName) -> \(policy.rawValue)"
        )

        guard status?.selectedOutbound == nodeName else { return }

        switch policy {
        case .forceGlobal:
            if status?.mode != .global {
                isModeOverriddenByNode = true
                let env = await transport.setMode(.global, locale: localeStore.requestedLocale)
                applyActionEnvelope(env)
                await refreshIfChanged(force: true)
            } else if globalPreferredMode != .global {
                isModeOverriddenByNode = true
            }
        case .followGlobal:
            if isModeOverriddenByNode {
                isModeOverriddenByNode = false
                if status?.mode != globalPreferredMode {
                    let env = await transport.setMode(globalPreferredMode, locale: localeStore.requestedLocale)
                    applyActionEnvelope(env)
                    await refreshIfChanged(force: true)
                }
            }
        case .ruleOnly:
            if let fallback = userNodes.first(where: { $0.name != nodeName && overridePolicy(for: $0.name) != .ruleOnly }) {
                await selectNodeRespectingOverride(fallback.name, preserveInspectedNode: true)
            } else if isModeOverriddenByNode {
                isModeOverriddenByNode = false
                if status?.mode != globalPreferredMode {
                    _ = await transport.setMode(globalPreferredMode, locale: localeStore.requestedLocale)
                    await refreshIfChanged(force: true)
                }
            }
        }
    }

    /// Select a node while enforcing `.ruleOnly` protection and `.forceGlobal` / `.followGlobal` mode semantics.
    func selectNodeRespectingOverride(
        _ outboundName: String,
        preserveInspectedNode: Bool = false
    ) async {
        if !preserveInspectedNode {
            inspectedNodeName = outboundName
        }

        let policy = overridePolicy(for: outboundName)
        if policy == .ruleOnly {
            let notice = localeStore.ui("inspector.override_rule_only_notice", params: ["node": outboundName])
            bannerMessage = notice
            isBannerError = false
            appendRuntimeLog(category: .rule, source: .rule, summary: notice)
            return
        }

        let locale = localeStore.requestedLocale
        let env = await transport.selectNode(outbound: outboundName, locale: locale)
        applyActionEnvelope(env)
        guard env.ok else {
            appendRuntimeLog(
                category: .warning,
                source: .connection,
                summary: localeStore.renderEnvelopeMessage(env)
            )
            return
        }

        if policy == .forceGlobal {
            isModeOverriddenByNode = true
            if status?.mode != .global {
                let modeEnv = await transport.setMode(.global, locale: locale)
                if !modeEnv.ok {
                    applyActionEnvelope(modeEnv)
                }
            }
        } else if isModeOverriddenByNode {
            isModeOverriddenByNode = false
            if status?.mode != globalPreferredMode {
                let restoreEnv = await transport.setMode(globalPreferredMode, locale: locale)
                if !restoreEnv.ok {
                    applyActionEnvelope(restoreEnv)
                }
            }
        }

        appendRuntimeLog(
            category: .connection,
            source: .connection,
            summary: "outbound -> \(outboundName)"
        )
        await refreshIfChanged(force: true)
    }

    /// Remove persisted override metadata when a node is deleted.
    internal func cleanupNodeOverride(for nodeName: String) {
        if nodeOverridePolicies.removeValue(forKey: nodeName) != nil {
            nodeOverrideStore.savePolicies(nodeOverridePolicies)
        }
        if inspectedNodeName == nodeName {
            inspectedNodeName = nil
        }
    }

    // MARK: - Subscription Refresh (`sub.list` -> `sub.refresh`)

    /// Refresh all saved subscriptions via Wave 14A `sub.list` + `sub.refresh` while preserving custom rules.
    func refreshAllSubscriptions() async {
        guard !isRefreshingSubscriptions else { return }
        isRefreshingSubscriptions = true
        defer { isRefreshingSubscriptions = false }

        let locale = localeStore.requestedLocale
        let listEnv = await transport.listSubscriptions(locale: locale)
        lastEnvelope = listEnv

        guard listEnv.ok, let decoded = listEnv.facts.decode(SubListResult.self) else {
            let errText = localeStore.renderEnvelopeMessage(listEnv)
            bannerMessage = errText
            isBannerError = true
            appendRuntimeLog(category: .warning, source: .system, summary: errText)
            return
        }

        subscriptions = decoded.subscriptions
        if decoded.subscriptions.isEmpty {
            let notice = localeStore.ui("subs.none_configured")
            bannerMessage = notice
            isBannerError = false
            appendRuntimeLog(category: .connection, source: .system, summary: notice)
            return
        }

        var refreshedSubs = 0
        var totalImported = 0
        var failedSubs = 0

        for sub in decoded.subscriptions {
            let refEnv = await transport.refreshSubscription(group: sub.group, locale: locale)
            lastEnvelope = refEnv
            if refEnv.ok, let res = refEnv.facts.decode(SubRefreshResult.self) {
                refreshedSubs += 1
                totalImported += res.importedCount
                appendRuntimeLog(
                    category: .connection,
                    source: .system,
                    summary: "sub.refresh \(sub.group) (\(sub.urlHost)) -> \(res.importedCount) nodes"
                )
            } else {
                failedSubs += 1
                appendRuntimeLog(
                    category: .warning,
                    source: .system,
                    summary: "sub.refresh failed (\(sub.group)): \(localeStore.renderEnvelopeMessage(refEnv))"
                )
            }
        }

        if failedSubs > 0 {
            bannerMessage = localeStore.ui("subs.refresh_failed", params: ["count": "\(failedSubs)"])
            isBannerError = true
        } else {
            bannerMessage = localeStore.ui(
                "subs.refreshed",
                params: ["subs": "\(refreshedSubs)", "nodes": "\(totalImported)"]
            )
            isBannerError = false
        }

        await refreshIfChanged(force: true)
        await refreshRules()
    }

    // MARK: - Sanitized Runtime Logs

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
            if logsClearedAtMs > 0 && entry.timestampMs <= logsClearedAtMs {
                continue
            }
            let cat = classifyAuditEntry(entry)
            let summaryText = entry.reason.isEmpty ? entry.stage : entry.reason
            let detailText = "\(entry.stage) · \(entry.code.rawValue)"
            combined.append(
                RuntimeLogEntry(
                    id: "audit-\(entry.seq)",
                    timestampMs: entry.timestampMs,
                    category: cat,
                    source: .audit,
                    summary: summaryText,
                    detail: detailText,
                    actorId: entry.actorId
                )
            )
        }

        for conn in recentConnections where !hiddenConnectionIdsOnClear.contains(conn.id) {
            if logsClearedAtMs > 0 && conn.startedAtMs <= logsClearedAtMs {
                continue
            }
            let summary = "\(conn.target) -> \(conn.outbound) (\(conn.ruleMatch))"
            let detail = "\(conn.protocolName.uppercased()) · ↑ \(TrafficFormatter.formatBytes(conn.upBytes)) ↓ \(TrafficFormatter.formatBytes(conn.downBytes))"
            combined.append(
                RuntimeLogEntry(
                    id: "conn-\(conn.id)",
                    timestampMs: conn.startedAtMs,
                    category: .connection,
                    source: .connection,
                    summary: summary,
                    detail: detail,
                    actorId: nil
                )
            )
        }

        combined.sort { lhs, rhs in
            if lhs.timestampMs != rhs.timestampMs {
                return lhs.timestampMs > rhs.timestampMs
            }
            return lhs.id > rhs.id
        }

        let trimmed = searchQuery.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        return combined.filter { entry in
            if filter != .all && entry.category != filter {
                return false
            }
            if !trimmed.isEmpty {
                let inSummary = entry.summary.lowercased().contains(trimmed)
                let inDetail = entry.detail?.lowercased().contains(trimmed) ?? false
                let inActor = entry.actorId?.lowercased().contains(trimmed) ?? false
                return inSummary || inDetail || inActor
            }
            return true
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
        if entry.code != .ok {
            return .warning
        }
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
