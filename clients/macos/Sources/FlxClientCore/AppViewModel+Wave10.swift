// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Visual state for a single node's latency readout.
public enum NodeLatencyDisplay: Equatable, Sendable {
    case measured(UInt64)
    case timeout
    case untested
}

/// Ordered subscription/node group for clean grouped rendering.
public struct NodeGroupSection: FlxTestEquatable, Identifiable {
    public let title: String
    public let rawGroup: String
    public let nodes: [OutboundNode]
    public let infoNodes: [OutboundNode]
    public let subscription: SubscriptionMetaView?

    public var id: String { rawGroup.isEmpty ? "__manual__" : rawGroup }
    public var isManualGroup: Bool { rawGroup.isEmpty }
    public var isRealSubscription: Bool { subscription != nil }

    public init(
        title: String,
        rawGroup: String? = nil,
        nodes: [OutboundNode],
        infoNodes: [OutboundNode] = [],
        subscription: SubscriptionMetaView? = nil
    ) {
        self.title = title
        self.rawGroup = rawGroup ?? title
        self.nodes = nodes
        self.infoNodes = infoNodes
        self.subscription = subscription
    }
}

/// Wave 10A/10B real usability actions on `AppViewModel`:
/// - Master system proxy toggle (`sysproxy.apply`) + clean quit restore
/// - Concurrent TCP latency probing (`nodes.test_latency`)
/// - Safe node deletion (`nodes.remove`)
/// - Smart subscription URL fetch (`sub.fetch`) vs config/URI paste import (`nodes.import`)
/// - Live throughput telemetry (`traffic.stats`)
@MainActor
public extension AppViewModel {
    /// Non-builtin user nodes (excludes internal `direct` and `reject`).
    var userNodes: [OutboundNode] {
        nodes.filter { !$0.isBuiltin }
    }

    /// Routable user proxy nodes (excludes built-ins AND airport informational placeholder nodes).
    var routableUserNodes: [OutboundNode] {
        userNodes.filter { !$0.isInfoPlaceholder }
    }

    /// Grouped user nodes filtered by `nodeSearchQuery`:
    /// - Real subscription groups always appear first in persisted `subscriptionGroupOrder`
    ///   (falling back to `subscriptions` order then first-seen order so `sub.refresh` never jumps groups).
    /// - Manual/ungrouped nodes (`rawGroup == ""`) are always pinned last.
    /// - Airport informational placeholder nodes are demoted to the bottom of each group.
    func groupedUserNodes(defaultGroupTitle: String, preserveOriginalOrder: Bool = false) -> [NodeGroupSection] {
        let query = nodeSearchQuery.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        let filtered: [OutboundNode]
        if query.isEmpty {
            filtered = userNodes
        } else {
            filtered = userNodes.filter { node in
                node.name.lowercased().contains(query)
                    || node.protocolShortBadge.lowercased().contains(query)
                    || (node.group?.lowercased().contains(query) ?? false)
            }
        }

        var discoveryOrder: [String] = []
        var buckets: [String: [OutboundNode]] = [:]
        for node in filtered {
            let rawGroup = node.group?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            if buckets[rawGroup] == nil {
                discoveryOrder.append(rawGroup)
                buckets[rawGroup] = []
            }
            buckets[rawGroup]?.append(node)
        }

        var persistedRank: [String: Int] = [:]
        for (idx, group) in subscriptionGroupOrder.enumerated() where persistedRank[group] == nil {
            persistedRank[group] = idx
        }
        var subMetaRank: [String: Int] = [:]
        for (idx, sub) in subscriptions.enumerated() where subMetaRank[sub.group] == nil {
            subMetaRank[sub.group] = idx
        }
        var discoveryRank: [String: Int] = [:]
        for (idx, key) in discoveryOrder.enumerated() where discoveryRank[key] == nil {
            discoveryRank[key] = idx
        }

        let sortedKeys = flxSortStrings(discoveryOrder) { lhs, rhs in
            let lhsManual = lhs.isEmpty
            let rhsManual = rhs.isEmpty
            if lhsManual != rhsManual { return !lhsManual }

            let lhsIsSub = subMetaRank[lhs] != nil
            let rhsIsSub = subMetaRank[rhs] != nil
            if lhsIsSub != rhsIsSub { return lhsIsSub }

            let lhsPersisted = persistedRank[lhs] ?? Int.max
            let rhsPersisted = persistedRank[rhs] ?? Int.max
            if lhsPersisted != rhsPersisted { return lhsPersisted < rhsPersisted }

            let lhsSub = subMetaRank[lhs] ?? Int.max
            let rhsSub = subMetaRank[rhs] ?? Int.max
            if lhsSub != rhsSub { return lhsSub < rhsSub }

            return (discoveryRank[lhs] ?? Int.max) < (discoveryRank[rhs] ?? Int.max)
        }

        return sortedKeys.compactMap { rawKey in
            guard let items = buckets[rawKey], !items.isEmpty else { return nil }
            let rawReal = items.filter { !$0.isInfoPlaceholder }
            let realNodes = preserveOriginalOrder ? rawReal : sortNodesHealthFirst(rawReal)
            let infoNodes = items.filter { $0.isInfoPlaceholder }
            let title = rawKey.isEmpty ? defaultGroupTitle : rawKey
            return NodeGroupSection(
                title: title,
                rawGroup: rawKey,
                nodes: realNodes,
                infoNodes: infoNodes,
                subscription: subscription(forGroup: rawKey)
            )
        }
    }

    /// Top 5 routable user nodes for ultra-compact menu bar quick switching (skips info placeholders).
    var quickSwitchNodes: [OutboundNode] {
        let pool = routableUserNodes.isEmpty ? userNodes : routableUserNodes
        return Array(pool.prefix(5))
    }

    /// Resolved latency display for a node.
    /// Zero or negative values are strictly treated as `.untested` (never fake green `0 ms`).
    func latencyDisplay(for node: OutboundNode) -> NodeLatencyDisplay {
        if let rtt = latencyByNode[node.name] ?? node.lastRttMs, rtt > 0 {
            return .measured(rtt)
        }
        if latencyFailedNodes.contains(node.name) {
            return .timeout
        }
        return .untested
    }

    /// Master switch: ON applies macOS system proxy (`sysproxy.apply(enable: true)`);
    /// OFF restores original macOS system proxy (`sysproxy.apply(enable: false)`).
    func setMasterSwitch(_ enable: Bool) async {
        guard !isTogglingSysProxy else { return }
        isTogglingSysProxy = true
        defer { isTogglingSysProxy = false }

        let locale = localeStore.requestedLocale
        if enable {
            if status?.mode == .direct {
                let modeEnv = await transport.setMode(.rule, locale: locale)
                if modeEnv.ok {
                    globalPreferredMode = .rule
                    nodeOverrideStore.saveGlobalPreferredMode(.rule)
                    isModeOverriddenByNode = false
                }
            }
            if let current = status?.selectedOutbound, current.lowercased() == "direct",
               !routableUserNodes.isEmpty {
                let selectedAuto = await selectAutoFastest()
                if !selectedAuto, let firstEligible = firstEligibleDefaultNode {
                    await selectNodeRespectingOverride(firstEligible.name)
                }
            }
        }

        let env = await transport.applySysProxy(
            enable: enable,
            reason: enable ? "macos connect switch on" : "macos connect switch off",
            locale: locale
        )
        applyActionEnvelope(env)
        if env.ok, let result = env.facts.decode(SysProxyApplyResult.self) {
            isSysProxyEnabled = result.sysproxyEnabled
            syncAppNapActivity()
            appendRuntimeLog(
                category: .connection,
                source: .system,
                summary: localeStore.ui(
                    result.sysproxyEnabled ? "logs.ev_proxy_enabled" : "logs.ev_proxy_disabled"
                )
            )
            if !result.sysproxyEnabled {
                trafficStats = .zero
                trafficHistory = []
                recentConnections = []
            }
        } else if !env.ok {
            appendRuntimeLog(
                category: .warning,
                source: .system,
                summary: localeStore.renderEnvelopeMessage(env)
            )
        }
        await refreshIfChanged(force: true)
        if isSysProxyEnabled {
            await fetchTrafficStats()
            await fetchConnections()
        }
    }

    /// Concurrent TCP latency probe (`nodes.test_latency`) across routable user nodes or explicit targets.
    func testLatency(names: [String]? = nil) async {
        let targetNames: [String]
        if let names {
            targetNames = names
        } else {
            let pool = routableUserNodes.isEmpty ? userNodes : routableUserNodes
            targetNames = pool.map(\.name)
        }
        guard !targetNames.isEmpty else { return }

        isTestingLatency = true
        defer { isTestingLatency = false }

        let env = await transport.testNodesLatency(
            names: targetNames,
            timeoutMs: 2500,
            locale: localeStore.requestedLocale
        )
        lastEnvelope = env
        if env.ok, let response = env.facts.decode(NodesLatencyResponse.self) {
            for item in response.results {
                if item.reachable, let rtt = item.rttMs, rtt > 0 {
                    latencyByNode[item.name] = rtt
                    latencyFailedNodes.remove(item.name)
                } else if item.reachable {
                    latencyByNode.removeValue(forKey: item.name)
                    latencyFailedNodes.remove(item.name)
                } else {
                    latencyByNode.removeValue(forKey: item.name)
                    latencyFailedNodes.insert(item.name)
                }
            }
            let minRtt = response.results.compactMap(\.rttMs).filter { $0 > 0 }.min()
            let detail = minRtt.map { "\($0) ms" }
            appendRuntimeLog(
                category: response.reachableCount > 0 ? .connection : .warning,
                source: .connection,
                summary: localeStore.ui(
                    "logs.ev_latency_tested",
                    params: ["ok": "\(response.reachableCount)", "total": "\(response.testedCount)"]
                ),
                detail: detail
            )
            await reconcileAutoSelectAfterLatencyTest()
        } else if !env.ok {
            appendRuntimeLog(
                category: .warning,
                source: .connection,
                summary: localeStore.renderEnvelopeMessage(env)
            )
        }
    }

    /// Delete a user node safely via `nodes.remove`.
    func removeNode(name: String) async {
        let wasActive = (status?.selectedOutbound == name)
        let env = await transport.removeNode(name: name, locale: localeStore.requestedLocale)
        applyActionEnvelope(env)
        if env.ok {
            latencyByNode.removeValue(forKey: name)
            latencyFailedNodes.remove(name)
            let prev = isReconcilingModeOverride
            isReconcilingModeOverride = true
            defer { isReconcilingModeOverride = prev }
            await cleanupNodeOverride(for: name, wasActiveSelected: wasActive)
            appendRuntimeLog(
                category: .connection,
                source: .system,
                summary: localeStore.ui("logs.ev_node_removed", params: ["node": name])
            )
            await refreshIfChanged(force: true)
        }
    }

    /// Smart unified add: single HTTP(S) URL uses `sub.fetch`, otherwise uses `nodes.import`.
    func submitAddInput(_ rawOverride: String? = nil) async {
        let raw = (rawOverride ?? addInputText).trimmingCharacters(in: .whitespacesAndNewlines)
        guard !raw.isEmpty else { return }

        isAddingNodes = true
        lastAddError = nil
        lastSubFetchResult = nil
        lastImportResult = nil
        defer { isAddingNodes = false }

        let locale = localeStore.requestedLocale
        if TrafficFormatter.isSubscriptionUrl(raw) {
            let env = await transport.subFetch(url: raw, locale: locale)
            lastEnvelope = env
            if env.ok, let result = env.facts.decode(SubFetchResult.self) {
                lastSubFetchResult = result
                addInputText = ""
                isAddSheetPresented = false
                appendRuntimeLog(
                    category: .connection,
                    source: .system,
                    summary: localeStore.ui(
                        "logs.ev_sub_fetched",
                        params: ["group": result.group, "count": "\(result.importedCount)"]
                    )
                )
                await refreshIfChanged(force: true)
                await refreshSubscriptionsList()
                await selectFirstUserNodeIfDirect()
                showToast(
                    localeStore.ui("add.success", params: ["count": "\(result.importedCount)"]),
                    tone: .success,
                    logToRuntime: false
                )
            } else {
                let errText = localeStore.renderEnvelopeMessage(env)
                lastAddError = errText
                appendRuntimeLog(category: .warning, source: .system, summary: errText)
            }
        } else {
            let env = await transport.importNodes(payload: raw, locale: locale)
            lastEnvelope = env
            if env.ok, let result = env.facts.decode(NodesImportResult.self) {
                lastImportResult = result
                addInputText = ""
                isAddSheetPresented = false
                appendRuntimeLog(
                    category: .connection,
                    source: .system,
                    summary: localeStore.ui(
                        "logs.ev_nodes_imported",
                        params: ["count": "\(result.imported)"]
                    )
                )
                await refreshIfChanged(force: true)
                await selectFirstUserNodeIfDirect()
                showToast(
                    localeStore.ui("add.success", params: ["count": "\(result.imported)"]),
                    tone: .success,
                    logToRuntime: false
                )
            } else {
                let errText = localeStore.renderEnvelopeMessage(env)
                lastAddError = errText
                appendRuntimeLog(category: .warning, source: .system, summary: errText)
            }
        }
    }

    /// Poll real-time upload/download throughput (`traffic.stats`) and append to sparkline history.
    func fetchTrafficStats() async {
        let env = await transport.trafficStats(locale: localeStore.requestedLocale)
        if env.ok, let decoded = env.facts.decode(TrafficStats.self) {
            if trafficStats != decoded {
                trafficStats = decoded
            }
            recordTrafficSample(Double(decoded.upBps + decoded.downBps))
        }
    }

    /// Append a throughput sample (bytes/sec) into a bounded 24-point ring buffer for smooth waveforms.
    func recordTrafficSample(_ totalBps: Double, maxPoints: Int = 24) {
        let clamped = max(0, totalBps)
        var next = trafficHistory
        next.append(clamped)
        if next.count > maxPoints {
            next.removeFirst(next.count - maxPoints)
        }
        trafficHistory = next
    }

    /// Fetch active/recent connections via `connections.list`.
    func fetchConnections() async {
        let env = await transport.listConnections(locale: localeStore.requestedLocale)
        if env.ok, let decoded = env.facts.decode(ConnectionsListResult.self) {
            recentConnections = decoded.connections
        }
    }

    private func selectFirstUserNodeIfDirect() async {
        guard let current = status?.selectedOutbound, current.lowercased() == "direct",
              let first = firstEligibleDefaultNode else {
            return
        }
        await selectNodeRespectingOverride(first.name)
    }
}
