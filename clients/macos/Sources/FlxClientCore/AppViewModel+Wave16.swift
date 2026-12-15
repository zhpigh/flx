// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 16B four-layer routing rules, drag-reorder, per-node exclusive policies (`node_policies`),
/// Launch at Login (`SMAppService.mainApp`), and silent background subscription auto-refresh.
@MainActor
public extension AppViewModel {
    // MARK: - Drag Reorder & Edit Rule

    /// Open Add/Edit rule sheet pre-filled for editing an existing rule.
    func openEditRuleSheet(_ rule: UserRuleView) {
        editingRule = rule
        pendingDroppedApp = nil
        lastRuleMutationError = nil
        isAddRuleSheetPresented = true
        Task { await refreshRules() }
    }

    /// Reorder a rule by dragging `sourceId` onto `targetId`, persisting order via `rules.set` (`action: "reorder"`).
    @discardableResult
    func moveRule(fromId sourceId: String, toId targetId: String) async -> Bool {
        guard sourceId != targetId,
              let fromIndex = userRules.firstIndex(where: { $0.id == sourceId }),
              let toIndex = userRules.firstIndex(where: { $0.id == targetId }),
              fromIndex != toIndex else {
            return false
        }
        var next = userRules
        let item = next.remove(at: fromIndex)
        next.insert(item, at: toIndex)
        return await persistRuleOrder(next)
    }

    /// Move a rule up (`delta == -1`) or down (`delta == +1`) in priority order.
    @discardableResult
    func moveRule(id: String, by delta: Int) async -> Bool {
        guard let idx = userRules.firstIndex(where: { $0.id == id }) else { return false }
        let dest = idx + delta
        guard dest >= 0 && dest < userRules.count && dest != idx else { return false }
        var next = userRules
        let item = next.remove(at: idx)
        next.insert(item, at: dest)
        return await persistRuleOrder(next)
    }

    @discardableResult
    func persistRuleOrder(_ orderedRules: [UserRuleView]) async -> Bool {
        let previous = userRules
        userRules = orderedRules
        isMutatingRule = true
        lastRuleMutationError = nil
        defer { isMutatingRule = false }

        let ids = orderedRules.map(\.id)
        let env = await transport.reorderRules(order: ids, locale: localeStore.requestedLocale)
        lastEnvelope = env
        if env.ok, let result = env.facts.decode(RulesSetResult.self) {
            userRules = result.rules
            applyBackendNodePolicies(result.nodePolicies)
            flashRuleFeedback(localeStore.ui("rules.feedback_reordered"), isError: false)
            appendRuntimeLog(
                category: .rule,
                source: .rule,
                summary: localeStore.ui("logs.ev_rules_reordered")
            )
            await refreshIfChanged(force: true)
            return true
        } else {
            userRules = previous
            let errText = localeStore.renderEnvelopeMessage(env)
            lastRuleMutationError = errText
            flashRuleFeedback(errText, isError: true)
            appendRuntimeLog(category: .warning, source: .rule, summary: errText)
            return false
        }
    }

    // MARK: - Per-Node Exclusive Policies (`node_policies` 1:1 Backend Sync + Legacy Migration)

    /// Look up the persistent backend policy for a given node (if any).
    func nodePolicy(for nodeName: String) -> NodePolicyView? {
        nodePolicies[nodeName]
    }

    /// Sync backend `node_policies` returned by `rules.list` / `rules.set` into local view state,
    /// mirroring `modeOverride` into `nodeOverridePolicies` for instant mode reconciliation.
    internal func applyBackendNodePolicies(_ backend: [String: NodePolicyView]) {
        nodePolicies = backend
        var updatedOverrides: [String: NodeOverridePolicy] = [:]
        for (name, policy) in backend where policy.modeOverride != .followGlobal {
            updatedOverrides[name] = policy.modeOverride
        }
        // Preserve legacy local-only entries until one-shot migration completes
        if !didMigrateLegacyNodeOverrides {
            for (name, localPolicy) in nodeOverridePolicies
            where localPolicy != .followGlobal && backend[name] == nil {
                updatedOverrides[name] = localPolicy
            }
        }
        if updatedOverrides != nodeOverridePolicies {
            nodeOverridePolicies = updatedOverrides
            nodeOverrideStore.savePolicies(updatedOverrides)
        }
    }

    /// Smoothly migrate legacy local-only `NodeOverrideStore` entries to backend `rules.json` once.
    internal func migrateLegacyNodeOverridesIfNeeded(backend: [String: NodePolicyView]) async {
        guard !didMigrateLegacyNodeOverrides, connectionPhase == .connected else { return }
        didMigrateLegacyNodeOverrides = true
        let legacyOnly = nodeOverridePolicies.filter { name, policy in
            policy != .followGlobal && backend[name] == nil
        }
        guard !legacyOnly.isEmpty else { return }
        for (nodeName, modeOverride) in legacyOnly {
            let input = NodePolicyInput(modeOverride: modeOverride)
            let env = await transport.setNodePolicy(
                nodeName: nodeName,
                policy: input,
                reason: "migrate legacy node override",
                locale: localeStore.requestedLocale
            )
            if env.ok, let res = env.facts.decode(RulesSetResult.self) {
                nodePolicies = res.nodePolicies
            }
        }
    }

    /// Save a complete per-node policy (`mode_override`, `allow_only`, `direct_bypass`) to backend `rules.set`.
    @discardableResult
    func saveNodePolicy(
        for nodeName: String,
        modeOverride: NodeOverridePolicy,
        allowOnly: [UserRuleConditionInput],
        directBypass: [UserRuleConditionInput]
    ) async -> Bool {
        isMutatingRule = true
        lastRuleMutationError = nil
        defer { isMutatingRule = false }

        let input = NodePolicyInput(
            modeOverride: modeOverride,
            allowOnly: allowOnly,
            directBypass: directBypass
        )
        let env: ResponseEnvelope
        if input.isEmpty {
            env = await transport.deleteNodePolicy(nodeName: nodeName, locale: localeStore.requestedLocale)
        } else {
            env = await transport.setNodePolicy(
                nodeName: nodeName,
                policy: input,
                locale: localeStore.requestedLocale
            )
        }
        lastEnvelope = env
        if env.ok, let res = env.facts.decode(RulesSetResult.self) {
            userRules = res.rules
            applyBackendNodePolicies(res.nodePolicies)
            let notice = localeStore.ui("inspector.policy_saved", params: ["node": nodeName])
            appendRuntimeLog(
                category: .rule,
                source: .rule,
                summary: localeStore.ui("logs.ev_node_policy_saved", params: ["node": nodeName])
            )
            showToast(notice, tone: .success, logToRuntime: false)
            await refreshIfChanged(force: true)
            return true
        } else {
            let errText = localeStore.renderEnvelopeMessage(env)
            lastRuleMutationError = errText
            showToast(errText, tone: .error, logToRuntime: true)
            return false
        }
    }

    /// Append a condition to a node's `allow_only` (`toAllowOnly == true`) or `direct_bypass` list.
    @discardableResult
    func addNodePolicyCondition(
        for nodeName: String,
        condition: UserRuleConditionInput,
        toAllowOnly: Bool
    ) async -> Bool {
        let existing = nodePolicy(for: nodeName)
        let mode = existing?.modeOverride ?? overridePolicy(for: nodeName)
        var allowOnly = existing?.allowOnly.map { $0.toConditionInput() } ?? []
        var directBypass = existing?.directBypass.map { $0.toConditionInput() } ?? []

        if toAllowOnly {
            if !allowOnly.contains(condition) { allowOnly.append(condition) }
        } else {
            if !directBypass.contains(condition) { directBypass.append(condition) }
        }
        return await saveNodePolicy(
            for: nodeName,
            modeOverride: mode,
            allowOnly: allowOnly,
            directBypass: directBypass
        )
    }

    /// Remove a condition by index from a node's `allow_only` or `direct_bypass` list.
    @discardableResult
    func removeNodePolicyCondition(
        for nodeName: String,
        at index: Int,
        fromAllowOnly: Bool
    ) async -> Bool {
        guard let existing = nodePolicy(for: nodeName) else { return false }
        var allowOnly = existing.allowOnly.map { $0.toConditionInput() }
        var directBypass = existing.directBypass.map { $0.toConditionInput() }

        if fromAllowOnly {
            guard allowOnly.indices.contains(index) else { return false }
            allowOnly.remove(at: index)
        } else {
            guard directBypass.indices.contains(index) else { return false }
            directBypass.remove(at: index)
        }
        return await saveNodePolicy(
            for: nodeName,
            modeOverride: existing.modeOverride,
            allowOnly: allowOnly,
            directBypass: directBypass
        )
    }

    // MARK: - 4-Layer Attribution Display Helpers

    /// Resolve a natural-language localized label for `MatchedLayer`.
    func humanMatchedLayerLabel(_ layer: MatchedLayer) -> String {
        localeStore.ui("rules.layer.\(layer.rawValue)")
    }

    /// Infer effective `MatchedLayer` for a `RulesTestResult` (falls back gracefully for older fixtures).
    func resolvedMatchedLayer(for result: RulesTestResult) -> MatchedLayer {
        if let explicit = result.matchedLayer {
            return explicit
        }
        if result.matchedRule.hasPrefix("pinned:") { return .antiSelfLockout }
        if result.matchedRule.hasPrefix("node_policy:") { return .nodePolicy }
        if result.matchedRule == "default" || result.matchedRule.hasPrefix("mode:") { return .globalDefault }
        return .userRule
    }

    // MARK: - Launch at Login (`SMAppService.mainApp`)

    /// Refresh Launch-at-Login toggle from macOS `SMAppService.mainApp.status`.
    func syncLaunchAtLoginStatus() {
        let st = launchAtLoginManager.currentState()
        launchAtLoginEnabled = (st == .enabled)
        if st == .requiresApproval {
            launchAtLoginStatusMessage = localeStore.ui("settings.launch_at_login_approval")
        } else if st == .enabled {
            launchAtLoginStatusMessage = nil
        }
    }

    /// Toggle macOS Launch at Login via `SMAppService.mainApp`; never falsely flips state or crashes on failure.
    func setLaunchAtLogin(_ enabled: Bool) {
        do {
            try launchAtLoginManager.setEnabled(enabled)
            let state = launchAtLoginManager.currentState()
            launchAtLoginEnabled = (state == .enabled)
            switch state {
            case .enabled:
                launchAtLoginStatusMessage = nil
            case .requiresApproval:
                launchAtLoginStatusMessage = localeStore.ui("settings.launch_at_login_approval")
            case .disabled:
                launchAtLoginStatusMessage = enabled
                    ? localeStore.ui("settings.launch_at_login_failed")
                    : nil
            }
        } catch {
            let actual = launchAtLoginManager.currentState()
            launchAtLoginEnabled = (actual == .enabled)
            launchAtLoginStatusMessage = localeStore.ui("settings.launch_at_login_failed")
            appendRuntimeLog(
                category: .warning,
                source: .system,
                summary: localeStore.ui("settings.launch_at_login_failed")
            )
        }
    }

    // MARK: - Silent Background Auto-Refresh Subscriptions

    /// Persist and apply the "Auto-Update Subscriptions" toggle in Settings -> General.
    func setAutoRefreshSubscriptions(_ enabled: Bool) {
        autoRefreshSubscriptionsEnabled = enabled
        autoRefreshStore.saveAutoRefreshEnabled(enabled)
    }

    /// Check saved subscriptions and silently refresh any whose `autoRefreshSecs` interval has elapsed,
    /// strictly during idle windows (zero Toast interruption; all outcomes logged cleanly).
    @discardableResult
    func tickAutoRefreshSubscriptionsIfDue() async -> Int {
        guard autoRefreshSubscriptionsEnabled,
              connectionPhase == .connected,
              !isRefreshingSubscriptions,
              !isMutatingSubscription,
              !isTestingLatency,
              !isAutoRefreshingSub else {
            return 0
        }

        // Only auto-refresh during quiet/idle connection windows to avoid disrupting active traffic
        let isIdle = !isSysProxyEnabled
            || trafficStats.activeConnections == 0
            || (trafficStats.upBps + trafficStats.downBps) < 64 * 1024
        guard isIdle else { return 0 }

        if subscriptions.isEmpty && !didInitialSubFetchForAutoRefresh {
            didInitialSubFetchForAutoRefresh = true
            await refreshSubscriptionsList()
        }
        guard !subscriptions.isEmpty else { return 0 }

        let now = nowProvider()
        let nowSecs = UInt64(max(0, Int64(now.timeIntervalSince1970)))
        let retryCooldownSecs: TimeInterval = 300

        let dueSubs = subscriptions.filter { sub in
            guard sub.autoRefreshSecs > 0 else { return false }
            let dueAt = sub.lastUpdatedUnixSecs.addingReportingOverflow(sub.autoRefreshSecs)
            let dueSecs = dueAt.overflow ? UInt64.max : dueAt.partialValue
            guard nowSecs >= dueSecs else { return false }
            if let lastFail = subAutoRefreshFailedAt[sub.group],
               now.timeIntervalSince(lastFail) < retryCooldownSecs {
                return false
            }
            return true
        }
        guard !dueSubs.isEmpty else { return 0 }

        isAutoRefreshingSub = true
        defer { isAutoRefreshingSub = false }

        var refreshed = 0
        let locale = localeStore.requestedLocale
        for sub in dueSubs {
            let env = await transport.refreshSubscription(group: sub.group, locale: locale)
            if env.ok, let res = env.facts.decode(SubRefreshResult.self) {
                refreshed += 1
                subAutoRefreshFailedAt.removeValue(forKey: sub.group)
                if let updated = res.subscription,
                   let idx = subscriptions.firstIndex(where: { $0.group == updated.group }) {
                    subscriptions[idx] = updated
                }
                appendRuntimeLog(
                    category: .connection,
                    source: .system,
                    summary: localeStore.ui(
                        "logs.ev_sub_auto_refreshed",
                        params: ["group": sub.group, "count": "\(res.importedCount)"]
                    ),
                    detail: sub.urlHost
                )
            } else {
                subAutoRefreshFailedAt[sub.group] = now
                appendRuntimeLog(
                    category: .warning,
                    source: .system,
                    summary: localeStore.ui(
                        "logs.ev_sub_auto_refresh_failed",
                        params: ["group": sub.group, "error": localeStore.renderEnvelopeMessage(env)]
                    )
                )
            }
        }
        if refreshed > 0 {
            await refreshIfChanged(force: true)
            await refreshSubscriptionsList()
        }
        return refreshed
    }
}
