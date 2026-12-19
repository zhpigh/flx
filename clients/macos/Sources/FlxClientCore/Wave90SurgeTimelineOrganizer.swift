// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Client-side search & legacy-daemon local grouping/filtering organizer for `LiveConnectionsSheetView`.
public enum LiveConnTimelineOrganizer {
    @inline(never)
    public static func filterSnapshot(_ snap: LiveConnTimelineSnapshot, query rawQuery: String) -> [LiveConnTimelineGroup] {
        let tokens = _flxTrimLow(rawQuery).split(whereSeparator: \.isWhitespace).map(String.init)
        guard !tokens.isEmpty else { return snap.groups.filter { !$0.connections.isEmpty } }
        return snap.groups.compactMap { grp in
            let matched = grp.connections.filter { item in
                let hay = [grp.key, item.host, item.processName ?? "", item.appName ?? "", item.outbound, item.status]
                    .joined(separator: " ").lowercased()
                return tokens.allSatisfy { hay.contains($0) }
            }
            guard !matched.isEmpty else { return nil }
            return LiveConnTimelineGroup(
                key: grp.key, count: matched.count,
                slowCount: matched.filter(\.isSlow).count,
                blockedCount: matched.filter(\.isBlocked).count,
                connections: matched
            )
        }
    }

    @inline(never)
    public static func buildLocalSnapshot(
        records: [LiveConnRecord],
        groupBy: LiveConnTimelineGroupBy,
        filter: LiveConnTimelineFilter,
        query: String = ""
    ) -> LiveConnTimelineSnapshot {
        let items = records.map { rec in
            LiveConnTimelineItem(
                id: rec.id, host: rec.sanitizedHostPort,
                processName: rec.processName ?? processHint(from: rec),
                appName: rec.appName ?? processHint(from: rec),
                outbound: rec.outbound, status: rec.state.rawValue,
                upBytes: rec.uploadBytes, downBytes: rec.downloadBytes
            )
        }
        let counts = LiveConnTimelineCounts(
            all: items.count,
            slow: items.filter(\.isSlow).count,
            blocked: items.filter(\.isBlocked).count,
            proxy: items.filter(\.isProxy).count,
            direct: items.filter(\.isDirect).count
        )
        let stateFiltered = items.filter { matches($0, filter: filter) }
        let grouped = groupItems(stateFiltered, by: groupBy)
        let base = LiveConnTimelineSnapshot(groupBy: groupBy, filter: filter, total: stateFiltered.count, counts: counts, groups: grouped)
        let queryGroups = filterSnapshot(base, query: query)
        return LiveConnTimelineSnapshot(
            groupBy: groupBy,
            filter: filter,
            total: queryGroups.reduce(0) { $0 + $1.connections.count },
            counts: counts,
            groups: queryGroups
        )
    }

    private static func matches(_ item: LiveConnTimelineItem, filter: LiveConnTimelineFilter) -> Bool {
        switch filter {
        case .all: return true
        case .slow: return item.isSlow
        case .blocked: return item.isBlocked
        case .proxy: return item.isProxy
        case .direct: return item.isDirect
        }
    }

    private static func groupItems(_ items: [LiveConnTimelineItem], by groupBy: LiveConnTimelineGroupBy) -> [LiveConnTimelineGroup] {
        guard !items.isEmpty else { return [] }
        if groupBy == .none {
            return [LiveConnTimelineGroup(key: "all", count: items.count, slowCount: items.filter(\.isSlow).count, blockedCount: items.filter(\.isBlocked).count, connections: items)]
        }
        var order: [String] = []
        var buckets: [String: [LiveConnTimelineItem]] = [:]
        for item in items {
            let k = groupKey(for: item, by: groupBy)
            if buckets[k] == nil { order.append(k) }
            buckets[k, default: []].append(item)
        }
        return order.compactMap { k in
            guard let list = buckets[k] else { return nil }
            return LiveConnTimelineGroup(key: k, count: list.count, slowCount: list.filter(\.isSlow).count, blockedCount: list.filter(\.isBlocked).count, connections: list)
        }
    }

    private static func groupKey(for item: LiveConnTimelineItem, by groupBy: LiveConnTimelineGroupBy) -> String {
        switch groupBy {
        case .none: return "all"
        case .app: return item.appName ?? item.processName ?? normalizedDomain(from: item.host)
        case .process: return item.processName ?? item.appName ?? normalizedDomain(from: item.host)
        case .domain: return normalizedDomain(from: item.host)
        }
    }

    private static func processHint(from rec: LiveConnRecord) -> String? {
        let rt = _flxTrimLow(rec.ruleType)
        guard rt == "process" || rt == "app_process" || rt == "process_and_target" else { return nil }
        let p = _flxTrim(rec.rulePayload)
        return p.isEmpty ? nil : p
    }

    public static func normalizedDomain(from rawHost: String) -> String {
        let hostOnly = RuleTargetFormatter.liveConnectionRuleHost(from: rawHost)
        let parts = hostOnly.split(separator: ".")
        if parts.count >= 2 && parts.last?.allSatisfy(\.isNumber) == false {
            return parts.suffix(2).joined(separator: ".")
        }
        return hostOnly.isEmpty ? "—" : hostOnly
    }
}
