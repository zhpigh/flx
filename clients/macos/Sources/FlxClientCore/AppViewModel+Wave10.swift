// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Visual state for a single node's latency readout.
public enum NodeLatencyDisplay: Equatable, Sendable {
    case measured(UInt64)
    case timeout
    case untested
}

/// Ordered subscription/node group for clean grouped rendering.
public struct NodeGroupSection: Equatable, Sendable, Identifiable {
    public let title: String
    public let nodes: [OutboundNode]

    public var id: String { title }

    public init(title: String, nodes: [OutboundNode]) {
        self.title = title
        self.nodes = nodes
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

    /// Grouped user nodes filtered by `nodeSearchQuery`, preserving insertion order.
    func groupedUserNodes(defaultGroupTitle: String) -> [NodeGroupSection] {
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

        var order: [String] = []
        var buckets: [String: [OutboundNode]] = [:]
        for node in filtered {
            let trimmed = node.group?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            let groupTitle = trimmed.isEmpty ? defaultGroupTitle : trimmed
            if buckets[groupTitle] == nil {
                order.append(groupTitle)
                buckets[groupTitle] = []
            }
            buckets[groupTitle]?.append(node)
        }
        return order.compactMap { key in
            guard let items = buckets[key], !items.isEmpty else { return nil }
            return NodeGroupSection(title: key, nodes: items)
        }
    }

    /// Top 5 user nodes for ultra-compact menu bar quick switching.
    var quickSwitchNodes: [OutboundNode] {
        Array(userNodes.prefix(5))
    }

    /// Resolved latency display for a node.
    func latencyDisplay(for node: OutboundNode) -> NodeLatencyDisplay {
        if let rtt = latencyByNode[node.name] ?? node.lastRttMs {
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
               let firstEligible = firstEligibleDefaultNode {
                await selectNodeRespectingOverride(firstEligible.name)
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
            appendRuntimeLog(
                category: .connection,
                source: .system,
                summary: result.sysproxyEnabled ? "proxy enabled" : "proxy disabled"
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

    /// Concurrent TCP latency probe (`nodes.test_latency`) across all user nodes or a single node.
    func testLatency(names: [String]? = nil) async {
        let targetNames: [String]
        if let names {
            targetNames = names
        } else {
            targetNames = userNodes.map(\.name)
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
                if item.reachable, let rtt = item.rttMs {
                    latencyByNode[item.name] = rtt
                    latencyFailedNodes.remove(item.name)
                } else {
                    latencyByNode.removeValue(forKey: item.name)
                    latencyFailedNodes.insert(item.name)
                }
            }
            let minRtt = response.results.compactMap(\.rttMs).min()
            let detail = minRtt.map { "min \($0) ms" }
            appendRuntimeLog(
                category: response.reachableCount > 0 ? .connection : .warning,
                source: .connection,
                summary: "latency test: \(response.reachableCount)/\(response.testedCount) reachable",
                detail: detail
            )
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
            appendRuntimeLog(category: .connection, source: .system, summary: "node removed: \(name)")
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
                appendRuntimeLog(
                    category: .connection,
                    source: .system,
                    summary: "sub.fetch \(result.group) -> \(result.importedCount) nodes"
                )
                await refreshIfChanged(force: true)
                await selectFirstUserNodeIfDirect()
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
                appendRuntimeLog(
                    category: .connection,
                    source: .system,
                    summary: "nodes.import -> \(result.imported) nodes"
                )
                await refreshIfChanged(force: true)
                await selectFirstUserNodeIfDirect()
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
