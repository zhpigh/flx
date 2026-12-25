// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 16B "Auto Select (Fastest)" default exit logic & primary collection hydration on `AppViewModel`.
@MainActor
public extension AppViewModel {
    /// True when the active default exit is in automatic fastest-node selection mode
    /// (either backed natively by kernel `auto:fastest` or client-assisted fallback).
    var isAutoSelectOutbound: Bool {
        if let sel = status?.selectedOutbound.trimmingCharacters(in: .whitespacesAndNewlines).lowercased(),
           sel == "auto:fastest" || sel == "auto:any" || sel == "auto" || sel == "auto:all" {
            return true
        }
        return isClientAutoSelectActive
    }

    /// True when at least one routable user node exists and every single one timed out on probe.
    var allRoutableNodesTimedOut: Bool {
        let routable = routableUserNodes
        guard !routable.isEmpty else { return false }
        return routable.allSatisfy { latencyDisplay(for: $0) == .timeout }
    }

    /// Fastest eligible real proxy node (strictly excludes `isInfoPlaceholder` and `.ruleOnly` nodes).
    var autoSelectFastestNode: OutboundNode? {
        let eligible = routableUserNodes.filter { overridePolicy(for: $0.name) != .ruleOnly }
        guard !eligible.isEmpty else { return nil }

        let healthy = eligible.filter { !latencyFailedNodes.contains($0.name) }
        let pool = healthy.isEmpty ? eligible : healthy

        // Prefer lowest measured positive RTT among healthy eligible nodes (never stale RTT on timed-out nodes)
        let measuredBest = pool
            .compactMap { node -> (OutboundNode, UInt64)? in
                guard case .measured(let rtt) = latencyDisplay(for: node), rtt > 0 else { return nil }
                return (node, rtt)
            }
            .min { lhs, rhs in lhs.1 < rhs.1 }
        if let measuredBest {
            return measuredBest.0
        }

        // Fall back to daemon-reported `auto:fastest` winner if eligible
        if let backendWinner = regionGroup(for: "auto:fastest")?.fastestNode,
           let matched = pool.first(where: { $0.name == backendWinner }) {
            return matched
        }
        return pool.first
    }

    /// Effective concrete node backing the current default exit (resolves Auto Select & region auto groups to live fastest node).
    var effectiveDefaultExitNode: OutboundNode? {
        if isAutoSelectOutbound {
            return autoSelectFastestNode
        }
        if let active = activeOutboundNode {
            return active
        }
        if let sel = status?.selectedOutbound, _flxLow(sel).hasPrefix("auto:"),
           let winner = regionGroup(for: sel)?.fastestNode,
           let matched = nodes.first(where: { $0.name == winner }) {
            return matched
        }
        return status == nil ? autoSelectFastestNode : nil
    }

    /// Human-friendly default exit title used on Home & Nodes headers:
    /// shows `Auto Select (<Fastest Node>)` when in auto mode, or the concrete humanized node name otherwise.
    func defaultExitDisplayName() -> String {
        if isAutoSelectOutbound {
            if let fastest = autoSelectFastestNode {
                return localeStore.ui(_Uk.nodes_auto_select_display, "node", humanizedNodeLabel(fastest))
            }
            return localeStore.ui(_Uk.nodes_auto_select_title)
        }
        if let selected = status?.selectedOutbound, !selected.isEmpty {
            return _flxLow(selected) == "direct" ? localeStore.ui(_Uk.mode_direct) : humanizedNodeLabel(forOutboundName: selected)
        }
        return localeStore.ui(_Uk.mode_direct)
    }

    /// Clean Home exit label: `Auto Select · <Fastest Node>` in auto mode, or the concrete humanized node name.
    func homeExitDisplayName() -> String {
        if isAutoSelectOutbound {
            if let fastest = autoSelectFastestNode {
                return "\(localeStore.ui(_Uk.nodes_auto_select_title)) · \(humanizedNodeLabel(fastest))"
            }
            return localeStore.ui(_Uk.nodes_auto_select_title)
        }
        if let selected = status?.selectedOutbound, !selected.isEmpty {
            return _flxLow(selected) == "direct" ? localeStore.ui(_Uk.mode_direct) : humanizedNodeLabel(forOutboundName: selected)
        }
        return localeStore.ui(_Uk.mode_direct)
    }

    /// Subtitle for the pinned top "Auto Select" row in `NodeListSectionView`.
    func autoSelectRowSubtitle() -> String {
        guard let fastest = autoSelectFastestNode else {
            return localeStore.ui(_Uk.nodes_auto_select_sub_empty)
        }
        return localeStore.ui(_Uk.nodes_auto_select_sub_current, "node", humanizedNodeLabel(fastest))
    }

    /// Stable health-first node ordering:
    /// 1) Healthy measured nodes (`rtt > 0 ms`) ascending by latency
    /// 2) Untested nodes in original order
    /// 3) Timed-out / unreachable nodes sunk to the bottom in original order
    func sortNodesHealthFirst(_ list: [OutboundNode]) -> [OutboundNode] {
        guard list.count > 1 else { return list }
        var ranked: [(offset: Int, tier: Int, rtt: UInt64, node: OutboundNode)] = []
        ranked.reserveCapacity(list.count)
        for (offset, node) in list.enumerated() {
            switch latencyDisplay(for: node) {
            case .measured(let ms) where ms > 0:
                ranked.append((offset, 0, ms, node))
            case .untested, .measured:
                ranked.append((offset, 1, UInt64.max, node))
            case .timeout:
                ranked.append((offset, 2, UInt64.max, node))
            }
        }
        ranked.sort { lhs, rhs in
            if lhs.tier != rhs.tier { return lhs.tier < rhs.tier }
            if lhs.rtt != rhs.rtt { return lhs.rtt < rhs.rtt }
            return lhs.offset < rhs.offset
        }
        return ranked.map(\.node)
    }

    /// Switch the default exit to native kernel `auto:fastest` (with graceful client fallback
    /// if a lightweight transport does not accept `auto:*` targets).
    @discardableResult
    func selectAutoFastest() async -> Bool {
        let locale = localeStore.requestedLocale
        let env = await transport.selectNode(outbound: "auto:fastest", locale: locale)
        if env.ok {
            isClientAutoSelectActive = false
            applyActionEnvelope(env)
            if isModeOverriddenByNode {
                let prev = isReconcilingModeOverride
                isReconcilingModeOverride = true
                defer { isReconcilingModeOverride = prev }
                _ = await restoreGlobalPreferredMode(locale: locale)
            }
            await refreshIfChanged(force: true)
            let acceptedNativeAuto: Bool
            if let sel = status?.selectedOutbound.trimmingCharacters(in: .whitespacesAndNewlines).lowercased(),
               sel == "auto:fastest" || sel == "auto:any" || sel == "auto" || sel == "auto:all" {
                acceptedNativeAuto = true
            } else {
                acceptedNativeAuto = false
            }
            if acceptedNativeAuto {
                appendRuntimeLog(
                    category: .connection,
                    source: .connection,
                    summary: localeStore.ui(_Uk.logs_ev_node_selected, "node", localeStore.ui(_Uk.nodes_auto_select_title))
                )
                await refreshRules()
                return true
            }
            // Transport acknowledged `node.select` without adopting `auto:fastest` (e.g. lightweight mock);
            // fall through to concrete fastest eligible node below.
        }

        // Graceful fallback for mocks/older daemons that only accept literal node names
        if let fastest = autoSelectFastestNode {
            let fallbackEnv = await transport.selectNode(outbound: fastest.name, locale: locale)
            applyActionEnvelope(fallbackEnv)
            if fallbackEnv.ok {
                isClientAutoSelectActive = true
                if isModeOverriddenByNode {
                    let prev = isReconcilingModeOverride
                    isReconcilingModeOverride = true
                    defer { isReconcilingModeOverride = prev }
                    _ = await restoreGlobalPreferredMode(locale: locale)
                }
                appendRuntimeLog(
                    category: .connection,
                    source: .connection,
                    summary: localeStore.ui(_Uk.logs_ev_node_selected, "node", defaultExitDisplayName())
                )
                await refreshIfChanged(force: true)
                return true
            }
            return false
        }

        applyActionEnvelope(env)
        appendRuntimeLog(
            category: .warning,
            source: .connection,
            summary: localeStore.renderEnvelopeMessage(env)
        )
        return false
    }

    /// Reconcile Auto Select after latency probing completes.
    internal func reconcileAutoSelectAfterLatencyTest() async {
        guard isAutoSelectOutbound else { return }
        if isClientAutoSelectActive,
           let fastest = autoSelectFastestNode,
           status?.selectedOutbound != fastest.name {
            let env = await transport.selectNode(
                outbound: fastest.name,
                locale: localeStore.requestedLocale
            )
            if env.ok {
                await refreshIfChanged(force: true)
            }
        } else {
            await refreshRules()
        }
    }

    /// Prioritizes the active Home exit node first so the route capsule updates immediately,
    /// while skipping airport info placeholder nodes when probing all nodes.
    internal func resolveLatencyProbeTargets(explicitNames: [String]?) -> [String] {
        var targets: [String]
        if let explicitNames {
            targets = explicitNames
        } else {
            let pool = routableUserNodes.isEmpty ? userNodes : routableUserNodes
            targets = pool.map(\.name)
        }
        if explicitNames == nil,
           let active = effectiveDefaultExitNode,
           !active.isBuiltin,
           let idx = targets.firstIndex(of: active.name), idx > 0 {
            targets.remove(at: idx)
            targets.insert(active.name, at: 0)
        }
        return targets
    }

    @inline(never)
    private func applyLatencyBatch(_ env: ResponseEnvelope, chunk: [String], totalTested: inout Int, totalReachable: inout Int, minRtt: inout UInt64?, anyFailed: inout Bool, lastErr: inout String?) {
        lastEnvelope = env
        if env.ok, let response = env.facts.decode(NodesLatencyResponse.self) {
            var seen = Set<String>()
            for item in response.results {
                seen.insert(item.name)
                if item.reachable {
                    let rtt = max(UInt64(1), item.rttMs ?? 1)
                    latencyByNode[item.name] = rtt; latencyFailedNodes.remove(item.name)
                    minRtt = minRtt.map { min($0, rtt) } ?? rtt
                } else if item.isSkippedOrConfigError {
                    latencyByNode.removeValue(forKey: item.name); latencyFailedNodes.remove(item.name)
                } else {
                    latencyByNode.removeValue(forKey: item.name); latencyFailedNodes.insert(item.name)
                }
            }
            for name in chunk where !seen.contains(name) { latencyByNode.removeValue(forKey: name); latencyFailedNodes.insert(name) }
            totalTested += max(response.testedCount, chunk.count); totalReachable += response.reachableCount
        } else {
            anyFailed = true; lastErr = localeStore.renderEnvelopeMessage(env)
            for name in chunk { latencyByNode.removeValue(forKey: name); latencyFailedNodes.insert(name) }
        }
    }

    @inline(never)
    private func finishLatencyBatches(totalTested: Int, totalReachable: Int, minRtt: UInt64?, anyFailed: Bool, lastErr: String?) -> Bool {
        if totalTested > 0 {
            let summary = localeStore.ui(_Uk.logs_ev_latency_tested, "ok", "\(totalReachable)", "total", "\(totalTested)")
            appendRuntimeLog(category: totalReachable > 0 ? .connection : .warning, source: .connection, summary: summary, detail: minRtt.map { "\($0) ms" })
            if totalReachable == 0 { showToast(summary, tone: .error, logToRuntime: false) }
            return true
        }
        if anyFailed, let msg = lastErr { appendRuntimeLog(category: .warning, source: .connection, summary: msg); showToast(msg, tone: .error, logToRuntime: false) }
        return false
    }

    /// Probes latency in timeout-safe chunks (<= 32 nodes per RPC), clamping reachable sub-ms RTT to `>= 1 ms`
    /// and marking unreachable/omitted/errored nodes `.timeout` so the Home route capsule never stays stuck at `—`.
    internal func executeLatencyProbeBatches(_ targetNames: [String]) async {
        var totalTested = 0, totalReachable = 0, anyRpcFailed = false
        var minPositiveRtt: UInt64?, lastErrorMsg: String?
        var offset = 0
        while offset < targetNames.count {
            let end = min(offset + 32, targetNames.count)
            let chunk = Array(targetNames[offset..<end])
            offset = end
            let env = await transport.testNodesLatency(names: chunk, timeoutMs: 2500, locale: localeStore.requestedLocale)
            applyLatencyBatch(env, chunk: chunk, totalTested: &totalTested, totalReachable: &totalReachable, minRtt: &minPositiveRtt, anyFailed: &anyRpcFailed, lastErr: &lastErrorMsg)
        }
        if finishLatencyBatches(totalTested: totalTested, totalReachable: totalReachable, minRtt: minPositiveRtt, anyFailed: anyRpcFailed, lastErr: lastErrorMsg) {
            await reconcileAutoSelectAfterLatencyTest()
        }
    }

    // MARK: - Extracted Daemon Polling Helpers (Keeps AppViewModel.swift <= 400 Lines)

    internal func handleDaemonUnreachable(_ env: ResponseEnvelope) {
        let now = nowProvider()
        if let firstDrop = offlineSince {
            if now.timeIntervalSince(firstDrop) >= offlineGraceSeconds {
                if connectionPhase != .offline {
                    connectionPhase = .offline
                    showToast(localeStore.renderEnvelopeMessage(env), tone: .error, logToRuntime: true)
                }
            } else if connectionPhase != .reconnecting {
                connectionPhase = .reconnecting
            }
        } else {
            offlineSince = now
            if connectionPhase != .reconnecting {
                connectionPhase = .reconnecting
            }
        }
    }

    @inline(never)
    private func applyDecodedNodes(_ decoded: [OutboundNode], syncProbeStatus: Bool = false) {
        nodes = decoded
        reconcileSubscriptionGroupOrder()
        for node in decoded {
            if let rtt = node.lastRttMs, rtt > 0 {
                if syncProbeStatus || node.probeLatencyStatus == "reachable_ms" || !latencyFailedNodes.contains(node.name) {
                    latencyByNode[node.name] = rtt
                    if syncProbeStatus || node.probeLatencyStatus == "reachable_ms" {
                        latencyFailedNodes.remove(node.name)
                    }
                }
            } else if syncProbeStatus {
                if node.probeLatencyStatus == "timeout" || node.probeLatencyStatus == "unreachable" {
                    latencyByNode.removeValue(forKey: node.name); latencyFailedNodes.insert(node.name)
                } else if node.probeLatencyStatus == "untested" {
                    latencyByNode.removeValue(forKey: node.name); latencyFailedNodes.remove(node.name)
                }
            }
        }
    }

    internal func refreshNodesLatencySnapshot() async {
        let nEnv = await transport.listNodes(locale: localeStore.requestedLocale)
        if nEnv.ok, let rawNodes = nEnv.facts["nodes"] {
            let decoded: [OutboundNode]? = await Task.detached(priority: .userInitiated) { rawNodes.decode([OutboundNode].self) }.value
            if let decoded { applyDecodedNodes(decoded, syncProbeStatus: true) }
        }
    }

    internal func fetchPrimaryCollections(snapshot: StatusSnapshot) async {
        let locale = localeStore.requestedLocale
        let nEnv = await transport.listNodes(locale: locale)
        if nEnv.ok, let rawNodes = nEnv.facts["nodes"] {
            let decoded: [OutboundNode]? = await Task.detached(priority: .userInitiated) { rawNodes.decode([OutboundNode].self) }.value
            if let decoded { applyDecodedNodes(decoded) }
        }
        if snapshot.activeLeases > 0 {
            let lEnv = await transport.listLeases(locale: locale)
            if lEnv.ok, let decoded = lEnv.facts["leases"]?.decode([TempRuleLease].self) { leases = decoded }
        } else if !leases.isEmpty { leases = [] }
        if snapshot.activeIsolatedProxies > 0 {
            let pEnv = await transport.listIsolatedProxies(locale: locale)
            if pEnv.ok, let decoded = pEnv.facts["proxies"]?.decode([IsolatedProxyInfo].self) { isolatedProxies = decoded }
        } else if !isolatedProxies.isEmpty { isolatedProxies = [] }
    }
}
