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
        return activeOutboundNode ?? routableUserNodes.first ?? userNodes.first
    }

    /// Resolved override policy for a given node (defaults to `.followGlobal`).
    func overridePolicy(for nodeName: String) -> NodeOverridePolicy {
        nodeOverridePolicies[nodeName] ?? .followGlobal
    }

    /// First non-builtin user node eligible as a default exit
    /// (strictly skips airport informational placeholder nodes and `.ruleOnly` nodes).
    var firstEligibleDefaultNode: OutboundNode? {
        userNodes.first { !$0.isInfoPlaceholder && overridePolicy(for: $0.name) != .ruleOnly }
    }

    /// Reconcile `globalPreferredMode` and `isModeOverriddenByNode` whenever daemon status updates
    /// (including external node switches, `sub.refresh` replacements, or node deletion fallbacks).
    internal func reconcileOverrideFromSnapshot(_ snapshot: StatusSnapshot) async {
        let activePolicy = overridePolicy(for: snapshot.selectedOutbound)
        if isModeOverriddenByNode {
            if activePolicy == .forceGlobal {
                if snapshot.mode != .global {
                    isModeOverriddenByNode = false
                    globalPreferredMode = snapshot.mode
                    nodeOverrideStore.saveGlobalPreferredMode(snapshot.mode)
                }
                return
            }
            if snapshot.mode == globalPreferredMode {
                isModeOverriddenByNode = false
                return
            }
            guard !isReconcilingModeOverride else { return }
            isReconcilingModeOverride = true
            defer { isReconcilingModeOverride = false }
            if await restoreGlobalPreferredMode(locale: localeStore.requestedLocale) {
                let stEnv = await transport.status(locale: localeStore.requestedLocale)
                if stEnv.ok, let refreshed = stEnv.facts.decode(StatusSnapshot.self) {
                    status = refreshed
                }
            }
            return
        }

        if activePolicy == .forceGlobal && snapshot.mode == .global && globalPreferredMode != .global {
            isModeOverriddenByNode = true
            return
        }
        if globalPreferredMode != snapshot.mode {
            globalPreferredMode = snapshot.mode
            nodeOverrideStore.saveGlobalPreferredMode(snapshot.mode)
        }
    }

    /// Attempt to apply temporary `.global` mode for a `.forceGlobal` node without corrupting `globalPreferredMode`.
    @discardableResult
    internal func applyForceGlobalOverride(locale: String) async -> Bool {
        if globalPreferredMode != .global {
            nodeOverrideStore.saveGlobalPreferredMode(globalPreferredMode)
        }
        if status?.mode == .global {
            isModeOverriddenByNode = (globalPreferredMode != .global)
            return true
        }
        let env = await transport.setMode(.global, locale: locale)
        if env.ok {
            isModeOverriddenByNode = (globalPreferredMode != .global)
            return true
        }
        isModeOverriddenByNode = false
        applyActionEnvelope(env)
        appendRuntimeLog(category: .warning, source: .rule, summary: localeStore.renderEnvelopeMessage(env))
        return false
    }

    /// Attempt to restore `globalPreferredMode` after leaving a `.forceGlobal` node.
    /// On failure, preserves `isModeOverriddenByNode = true` so `globalPreferredMode` is NEVER polluted with `.global`.
    @discardableResult
    internal func restoreGlobalPreferredMode(locale: String) async -> Bool {
        if status?.mode == globalPreferredMode {
            isModeOverriddenByNode = false
            return true
        }
        let env = await transport.setMode(globalPreferredMode, locale: locale)
        if env.ok {
            isModeOverriddenByNode = false
            return true
        }
        applyActionEnvelope(env)
        appendRuntimeLog(category: .warning, source: .rule, summary: localeStore.renderEnvelopeMessage(env))
        return false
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
        let locale = localeStore.requestedLocale

        switch policy {
        case .forceGlobal:
            let prev = isReconcilingModeOverride
            isReconcilingModeOverride = true
            defer { isReconcilingModeOverride = prev }
            _ = await applyForceGlobalOverride(locale: locale)
            await refreshIfChanged(force: true)
        case .followGlobal:
            if isModeOverriddenByNode {
                let prev = isReconcilingModeOverride
                isReconcilingModeOverride = true
                defer { isReconcilingModeOverride = prev }
                _ = await restoreGlobalPreferredMode(locale: locale)
                await refreshIfChanged(force: true)
            }
        case .ruleOnly:
            if let fallback = userNodes.first(where: {
                $0.name != nodeName && !$0.isInfoPlaceholder && overridePolicy(for: $0.name) != .ruleOnly
            }) {
                await selectNodeRespectingOverride(fallback.name, preserveInspectedNode: true)
            } else if isModeOverriddenByNode {
                let prev = isReconcilingModeOverride
                isReconcilingModeOverride = true
                defer { isReconcilingModeOverride = prev }
                _ = await restoreGlobalPreferredMode(locale: locale)
                await refreshIfChanged(force: true)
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
            showToast(notice, tone: .info, logToRuntime: false)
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

        let prev = isReconcilingModeOverride
        isReconcilingModeOverride = true
        defer { isReconcilingModeOverride = prev }

        if policy == .forceGlobal {
            _ = await applyForceGlobalOverride(locale: locale)
        } else if isModeOverriddenByNode {
            _ = await restoreGlobalPreferredMode(locale: locale)
        }

        appendRuntimeLog(
            category: .connection,
            source: .connection,
            summary: "outbound -> \(outboundName)"
        )
        await refreshIfChanged(force: true)
    }

    /// Remove persisted override metadata when a node is deleted, restoring global mode if it was actively overriding.
    internal func cleanupNodeOverride(for nodeName: String, wasActiveSelected: Bool) async {
        let removedPolicy = nodeOverridePolicies.removeValue(forKey: nodeName)
        if removedPolicy != nil {
            nodeOverrideStore.savePolicies(nodeOverridePolicies)
        }
        if inspectedNodeName == nodeName {
            inspectedNodeName = nil
        }
        if wasActiveSelected && (isModeOverriddenByNode || removedPolicy == .forceGlobal) {
            isModeOverriddenByNode = true
            _ = await restoreGlobalPreferredMode(locale: localeStore.requestedLocale)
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
            showToast(errText, tone: .error, logToRuntime: true)
            return
        }

        subscriptions = decoded.subscriptions
        if decoded.subscriptions.isEmpty {
            let notice = localeStore.ui("subs.none_configured")
            showToast(notice, tone: .info, logToRuntime: true)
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
            showToast(
                localeStore.ui("subs.refresh_failed", params: ["count": "\(failedSubs)"]),
                tone: .error,
                logToRuntime: false
            )
        } else {
            showToast(
                localeStore.ui("subs.refreshed", params: ["subs": "\(refreshedSubs)", "nodes": "\(totalImported)"]),
                tone: .success,
                logToRuntime: false
            )
        }

        await refreshIfChanged(force: true)
        await refreshRules()
    }
}
