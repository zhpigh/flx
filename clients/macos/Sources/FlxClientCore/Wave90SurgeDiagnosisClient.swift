// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Strict `deny_unknown` parameter builders for Wave 90A/90C `conn.timeline`, `conn.diagnose`, and `conn.quick_rule`.
public enum Wave90RpcParams {
    public static let minLimit = 1
    public static let maxLimit = 512

    private static func cleanOpt(_ raw: String?) -> String? {
        guard let raw else { return nil }
        let t = _flxTrim(raw)
        return t.isEmpty ? nil : t
    }

    public static func connTimeline(
        groupBy: LiveConnTimelineGroupBy? = nil,
        filter: LiveConnTimelineFilter? = nil,
        limit: Int? = nil
    ) -> JSONValue {
        var obj: [String: JSONValue] = [:]
        if let groupBy { obj["group_by"] = .string(groupBy.rawValue) }
        if let filter { obj["filter"] = .string(filter.rawValue) }
        if let limit {
            obj["limit"] = .int(Int64(min(maxLimit, max(minLimit, limit))))
        }
        return .object(obj)
    }

    public static func connDiagnose(
        id: String? = nil,
        host: String? = nil,
        processName: String? = nil
    ) -> JSONValue {
        var obj: [String: JSONValue] = [:]
        if let v = cleanOpt(id) { obj["id"] = .string(v) }
        if let v = cleanOpt(host) { obj["host"] = .string(v) }
        if let v = cleanOpt(processName) { obj["process_name"] = .string(v) }
        return .object(obj)
    }

    public static func connQuickRule(
        _ suggestion: LiveConnQuickRuleSuggestion,
        actorKind: String = "human",
        actorId: String = "macos",
        trust: String = "trusted_user"
    ) -> JSONValue {
        var extra: [String: JSONValue] = [
            "match_kind": .string(suggestion.matchKind.rawValue),
            "pattern": .string(_flxTrim(suggestion.pattern)),
            "action": .string(suggestion.action.rawValue)
        ]
        if let out = cleanOpt(suggestion.outbound) {
            extra["outbound"] = .string(out)
        }
        if let inc = suggestion.includeChildProcesses {
            extra["include_child_processes"] = .bool(inc)
        }
        return _flxActorParams(extra, actorKind: actorKind, actorId: actorId, trust: trust, reason: nil)
    }
}

/// Wave 90A/90C JSON-RPC 2.0 wrappers on `FlxRpcTransport`.
public extension FlxRpcTransport {
    @inline(__always)
    func connTimeline(
        groupBy: LiveConnTimelineGroupBy? = nil,
        filter: LiveConnTimelineFilter? = nil,
        limit: Int? = 200,
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await _flxCall(
            self,
            "conn.timeline",
            Wave90RpcParams.connTimeline(groupBy: groupBy, filter: filter, limit: limit),
            locale: locale
        )
    }

    @inline(__always)
    func connDiagnose(
        id: String? = nil,
        host: String? = nil,
        processName: String? = nil,
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await _flxCall(
            self,
            "conn.diagnose",
            Wave90RpcParams.connDiagnose(id: id, host: host, processName: processName),
            locale: locale
        )
    }

    @inline(__always)
    func connQuickRule(
        _ suggestion: LiveConnQuickRuleSuggestion,
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await _flxCall(
            self,
            "conn.quick_rule",
            Wave90RpcParams.connQuickRule(suggestion),
            locale: locale
        )
    }
}

/// Wave 90C grouped timeline, 1-click diagnosis, and 1-click hot rule apply orchestration on `AppViewModel`.
/// Gracefully degrades on older daemons returning `NOT_FOUND` (zero error banners, zero toasts).
@MainActor
public extension AppViewModel {
    /// Unified timeline snapshot powering `LiveConnectionsSheetView`:
    /// uses daemon `conn.timeline` when supported on the active tab, or seamlessly falls back to local grouping/filtering.
    var effectiveLiveConnTimeline: LiveConnTimelineSnapshot {
        let st = liveConnState
        if st.stateFilter == .active, let snap = st.timelineSnapshot {
            let filtered = LiveConnTimelineOrganizer.filterSnapshot(snap, query: st.searchQuery)
            let total = filtered.reduce(0) { $0 + $1.connections.count }
            return LiveConnTimelineSnapshot(
                groupBy: snap.groupBy,
                filter: snap.filter,
                total: total,
                counts: snap.counts,
                groups: filtered
            )
        }
        return LiveConnTimelineOrganizer.buildLocalSnapshot(
            records: st.connections,
            groupBy: st.timelineGroupBy,
            filter: st.timelineFilter,
            query: st.searchQuery
        )
    }

    func setLiveConnTimelineFilter(_ filter: LiveConnTimelineFilter) {
        let st = liveConnState
        guard st.timelineFilter != filter else { return }
        st.timelineFilter = filter
        st.notifyChange()
        scheduleLiveConnTimelineRefresh()
    }

    func setLiveConnTimelineGroupBy(_ groupBy: LiveConnTimelineGroupBy) {
        let st = liveConnState
        guard st.timelineGroupBy != groupBy else { return }
        st.timelineGroupBy = groupBy
        st.notifyChange()
        scheduleLiveConnTimelineRefresh()
    }

    func dismissLiveConnDiagnosis() {
        let st = liveConnState
        guard st.diagnosedConnId != nil || st.activeDiagnosis != nil else { return }
        st.diagnosedConnId = nil
        st.activeDiagnosis = nil
        st.notifyChange()
    }

    private func scheduleLiveConnTimelineRefresh() {
        let st = liveConnState
        guard st.stateFilter == .active, st.isTimelineSupported else { return }
        st.timelineRefreshGeneration &+= 1
        let expectedGen = st.timelineRefreshGeneration
        st.timelineTask?.cancel()
        st.timelineTask = Task { [weak self] in
            guard let self, !Task.isCancelled else { return }
            guard self.liveConnState.timelineRefreshGeneration == expectedGen else { return }
            _ = await self.performTimelineRefresh(expectedGeneration: expectedGen)
        }
    }

    @discardableResult
    func refreshLiveConnTimeline(silent: Bool = true) async -> Bool {
        _ = silent
        return await performTimelineRefresh(expectedGeneration: nil)
    }

    @inline(never)
    private func performTimelineRefresh(expectedGeneration: UInt64?) async -> Bool {
        let st = liveConnState
        let generation: UInt64
        if let expected = expectedGeneration {
            guard expected == st.timelineRefreshGeneration && !Task.isCancelled else { return false }
            generation = expected
        } else {
            st.timelineTask?.cancel(); st.timelineTask = nil
            st.timelineRefreshGeneration &+= 1
            generation = st.timelineRefreshGeneration
        }

        let reqGroupBy = st.timelineGroupBy
        let reqFilter = st.timelineFilter
        let env = await transport.connTimeline(
            groupBy: reqGroupBy,
            filter: reqFilter,
            limit: 200,
            locale: localeStore.requestedLocale
        )
        guard generation == st.timelineRefreshGeneration && !Task.isCancelled else { return false }

        if env.code == .daemonUnreachable {
            handleDaemonUnreachable(env)
            stopLiveConnPolling()
            return false
        }
        if !env.ok {
            if env.code == .notFound {
                st.isTimelineSupported = false
                st.timelineSnapshot = nil
                st.notifyChange()
            }
            return false
        }
        guard let snap = LiveConnTimelineSnapshot(json: env.facts) else {
            st.isTimelineSupported = false
            st.timelineSnapshot = nil
            st.notifyChange()
            return false
        }
        st.isTimelineSupported = true
        st.timelineSnapshot = snap
        st.notifyChange()
        return true
    }

    /// Run 1-click connection diagnosis via `conn.diagnose`.
    /// Degrades silently on legacy daemons returning `NOT_FOUND` (zero error banners/toasts).
    @discardableResult
    @inline(never)
    func diagnoseLiveConnection(
        id: String?,
        host: String?,
        processName: String? = nil
    ) async -> LiveConnDiagnosisReport? {
        let st = liveConnState
        let targetId = _flxTrim(id)
        let keyId = targetId.isEmpty ? _flxTrim(host) : targetId
        guard !keyId.isEmpty else { return nil }
        if st.diagnosedConnId == keyId && st.activeDiagnosis != nil && st.diagnosingConnId == nil {
            dismissLiveConnDiagnosis()
            return nil
        }
        guard st.diagnosingConnId != keyId else { return nil }

        st.diagnosingConnId = keyId
        st.diagnosedConnId = keyId
        st.activeDiagnosis = nil
        st.notifyChange()
        defer {
            if st.diagnosingConnId == keyId { st.diagnosingConnId = nil; st.notifyChange() }
        }

        let env = await transport.connDiagnose(
            id: targetId.isEmpty ? nil : targetId,
            host: host,
            processName: processName,
            locale: localeStore.requestedLocale
        )
        if env.code == .daemonUnreachable {
            handleDaemonUnreachable(env)
            stopLiveConnPolling()
            st.diagnosedConnId = nil
            st.activeDiagnosis = nil
            return nil
        }
        if env.code == .notFound {
            st.isDiagnoseSupported = false
            st.diagnosedConnId = nil
            st.activeDiagnosis = nil
            st.notifyChange()
            return nil
        }
        guard env.ok, let report = LiveConnDiagnosisReport(json: env.facts) else {
            st.diagnosedConnId = nil
            st.activeDiagnosis = nil
            if !env.ok {
                lastEnvelope = env
                setLiveConnBanner(localeStore.renderEnvelopeMessage(env), isError: true)
            }
            return nil
        }
        st.isDiagnoseSupported = true
        st.diagnosedConnId = keyId
        st.activeDiagnosis = report
        st.notifyChange()
        return report
    }

    /// Apply a 1-click hot rule from diagnosis via `conn.quick_rule` and immediately refresh live connections.
    /// Degrades silently on legacy daemons returning `NOT_FOUND`.
    @discardableResult
    @inline(never)
    func applyLiveConnQuickRule(_ suggestion: LiveConnQuickRuleSuggestion) async -> LiveConnQuickRuleResult? {
        let st = liveConnState
        let pattern = _flxTrim(suggestion.pattern)
        guard !pattern.isEmpty, !st.isApplyingQuickRule else { return nil }
        st.isApplyingQuickRule = true
        st.notifyChange()
        defer { st.isApplyingQuickRule = false; st.notifyChange() }

        let env = await transport.connQuickRule(suggestion, locale: localeStore.requestedLocale)
        if env.code == .daemonUnreachable {
            handleDaemonUnreachable(env)
            stopLiveConnPolling()
            setLiveConnBanner(localeStore.renderEnvelopeMessage(env), isError: true)
            return nil
        }
        if env.code == .notFound {
            return nil
        }
        lastEnvelope = env
        guard env.ok, let result = LiveConnQuickRuleResult(json: env.facts), result.applied else {
            let msg = env.ok ? localeStore.ui(_Uk.err_internal) : localeStore.renderEnvelopeMessage(env)
            setLiveConnBanner(msg, isError: true)
            return nil
        }
        st.diagnosedConnId = nil
        st.activeDiagnosis = nil
        let summary: String = result.disconnectedCount > 0
            ? localeStore.ui(_Uk.liveconn_diag_rule_applied_closed, "pattern", pattern, "count", "\(result.disconnectedCount)")
            : localeStore.ui(_Uk.liveconn_diag_rule_applied, "pattern", pattern)
        setLiveConnBanner(summary, isError: false)
        await refreshLiveConnectionsSnapshot(silent: true)
        return result
    }
}
