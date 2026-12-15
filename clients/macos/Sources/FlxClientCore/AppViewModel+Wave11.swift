// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 11B zero-regex routing rules actions on `AppViewModel`:
/// - `refreshRules()` -> `rules.list`
/// - `upsertRule(...)` / `deleteRule(id:)` / `toggleRule(id:enabled:)` / `updateRuleOutbound(id:outbound:)` -> `rules.set`
/// - `createQuickDomainRule(fromTarget:outbound:)` -> 1-click rule creation from Live Connections
/// - `testRule(target:app:)` -> `rules.test`
@MainActor
public extension AppViewModel {
    /// Merged ordered list of selectable auto-region and built-in policy targets.
    var availableAutoPolicyTargets: [String] {
        var ordered: [String] = ["auto:US", "auto:JP", "auto:HK", "auto:SG"]
        for group in regionGroups where group.target.lowercased() != "auto:fastest" {
            if !ordered.contains(where: { $0.caseInsensitiveCompare(group.target) == .orderedSame }) {
                ordered.append(group.target)
            }
        }
        ordered.append("auto:fastest")
        ordered.append("direct")
        ordered.append("reject")
        return ordered
    }

    /// Look up summary metadata (node count / fastest node / RTT) for an `auto:*` target.
    func regionGroup(for target: String) -> RegionGroupSummary? {
        regionGroups.first { $0.target.caseInsensitiveCompare(target) == .orderedSame }
    }

    /// Load persistent user rules, built-in service packs, and auto-region groups via `rules.list`.
    func refreshRules() async {
        isLoadingRules = true
        defer { isLoadingRules = false }

        let env = await transport.listRules(locale: localeStore.requestedLocale)
        lastEnvelope = env
        if env.ok, let decoded = env.facts.decode(RulesListResult.self) {
            userRules = decoded.rules
            servicePacks = decoded.servicePacks
            regionGroups = decoded.regionGroups
            applyBackendNodePolicies(decoded.nodePolicies)
            await migrateLegacyNodeOverridesIfNeeded(backend: decoded.nodePolicies)
        }
    }

    /// Create or update a zero-regex user rule via `rules.set` with lightweight inline feedback.
    @discardableResult
    func upsertRule(
        id: String? = nil,
        condition: UserRuleConditionInput,
        outbound: String,
        enabled: Bool = true,
        note: String? = nil
    ) async -> Bool {
        isMutatingRule = true
        lastRuleMutationError = nil
        defer { isMutatingRule = false }

        let env = await transport.upsertRule(
            id: id,
            condition: condition,
            outbound: outbound,
            enabled: enabled,
            note: note,
            locale: localeStore.requestedLocale
        )
        lastEnvelope = env
        if env.ok, let result = env.facts.decode(RulesSetResult.self) {
            userRules = result.rules
            applyBackendNodePolicies(result.nodePolicies)
            lastRuleMutationError = nil
            let targetLabel = RuleTargetFormatter.humanOutboundLabel(for: outbound, localeStore: localeStore)
            flashRuleFeedback(
                localeStore.ui("rules.feedback_saved", params: ["target": targetLabel]),
                isError: false
            )
            appendRuntimeLog(
                category: .rule,
                source: .rule,
                summary: localeStore.ui("logs.ev_rule_saved", params: ["target": targetLabel]),
                detail: result.ruleId
            )
            await refreshIfChanged(force: true)
            await refreshRules()
            return true
        } else {
            let errText = localeStore.renderEnvelopeMessage(env)
            lastRuleMutationError = errText
            flashRuleFeedback(errText, isError: true)
            appendRuntimeLog(category: .warning, source: .rule, summary: errText)
            return false
        }
    }

    /// Delete a user rule via `rules.set` (`action: "delete"`).
    @discardableResult
    func deleteRule(id: String) async -> Bool {
        isMutatingRule = true
        defer { isMutatingRule = false }

        let env = await transport.deleteRule(id: id, locale: localeStore.requestedLocale)
        lastEnvelope = env
        if env.ok, let result = env.facts.decode(RulesSetResult.self) {
            userRules = result.rules
            applyBackendNodePolicies(result.nodePolicies)
            flashRuleFeedback(localeStore.ui("rules.feedback_deleted"), isError: false)
            appendRuntimeLog(
                category: .rule,
                source: .rule,
                summary: localeStore.ui("logs.ev_rule_deleted"),
                detail: id
            )
            await refreshIfChanged(force: true)
            await refreshRules()
            return true
        } else {
            let errText = localeStore.renderEnvelopeMessage(env)
            flashRuleFeedback(errText, isError: true)
            appendRuntimeLog(category: .warning, source: .rule, summary: errText)
            return false
        }
    }

    /// Toggle an existing rule's `enabled` state in-place via Wave 16A `rules.set` (`action: "toggle"`).
    @discardableResult
    func toggleRule(id: String, enabled: Bool) async -> Bool {
        guard userRules.contains(where: { $0.id == id }) else { return false }
        isMutatingRule = true
        lastRuleMutationError = nil
        defer { isMutatingRule = false }

        let env = await transport.toggleRule(id: id, enabled: enabled, locale: localeStore.requestedLocale)
        lastEnvelope = env
        if env.ok, let result = env.facts.decode(RulesSetResult.self) {
            userRules = result.rules
            applyBackendNodePolicies(result.nodePolicies)
            await refreshIfChanged(force: true)
            return true
        } else {
            let errText = localeStore.renderEnvelopeMessage(env)
            lastRuleMutationError = errText
            flashRuleFeedback(errText, isError: true)
            appendRuntimeLog(category: .warning, source: .rule, summary: errText)
            return false
        }
    }

    /// Update an existing rule's outbound policy target inline from the rule row menu.
    @discardableResult
    func updateRuleOutbound(id: String, outbound: String) async -> Bool {
        guard let existing = userRules.first(where: { $0.id == id }) else { return false }
        return await upsertRule(
            id: existing.id,
            condition: existing.toConditionInput(),
            outbound: outbound,
            enabled: existing.enabled,
            note: existing.note
        )
    }

    /// 1-click rule creation from a Live Connections entry (`api.github.com:443` -> `domain_suffix`,
    /// `1.1.1.1:443` or `[2001:4860:4860::8888]:443` -> `ip_cidr`).
    @discardableResult
    func createQuickDomainRule(fromTarget target: String, outbound: String) async -> Bool {
        guard let condition = RuleTargetFormatter.parseHostOrCidrCondition(from: target) else {
            return false
        }
        return await upsertRule(
            id: nil,
            condition: condition,
            outbound: outbound,
            enabled: true,
            note: nil
        )
    }

    /// Evaluate any URL, domain, IP, or optional app process via `rules.test`.
    func testRule(target: String, app: String? = nil) async {
        let trimmed = target.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }

        isTestingRule = true
        lastRuleTestError = nil
        defer { isTestingRule = false }

        let env = await transport.testRule(
            target: trimmed,
            app: app,
            locale: localeStore.requestedLocale
        )
        lastEnvelope = env
        if env.ok, let decoded = env.facts.decode(RulesTestResult.self) {
            lastRuleTestResult = decoded
            let targetDisplay = displayOutboundName(decoded.resolvedOutbound ?? decoded.targetPolicy)
            appendRuntimeLog(
                category: decoded.failClosed ? .warning : .rule,
                source: .rule,
                summary: localeStore.ui(
                    "logs.ev_rule_tested",
                    params: ["host": decoded.canonicalHost, "target": targetDisplay]
                ),
                detail: decoded.matchedRule
            )
        } else {
            let errText = localeStore.renderEnvelopeMessage(env)
            lastRuleTestResult = nil
            lastRuleTestError = errText
            appendRuntimeLog(category: .warning, source: .rule, summary: errText)
        }
    }

    /// Present the 2-step Add Rule sheet pre-filled with a dropped `.app` bundle,
    /// always refreshing `rules.list` so `regionGroups` reflects the latest node topology.
    func openAddRuleSheet(withDroppedApp draft: DroppedAppDraft? = nil) {
        editingRule = nil
        pendingDroppedApp = draft
        lastRuleMutationError = nil
        isAddRuleSheetPresented = true
        Task { await refreshRules() }
    }

    /// Format a `RulesTestResult` into a single calm human-readable line.
    func formatRuleTestVerdict(_ result: RulesTestResult) -> String {
        let matchedName = humanMatchedRuleLabel(result.matchedRule)
        let policyLabel = RuleTargetFormatter.humanOutboundLabel(
            for: result.targetPolicy,
            localeStore: localeStore
        )
        if result.failClosed {
            return localeStore.ui(
                "rules.test_verdict_fail_closed",
                params: ["rule": matchedName, "policy": policyLabel]
            )
        }
        if let resolved = result.resolvedOutbound,
           resolved.caseInsensitiveCompare(result.targetPolicy) != .orderedSame {
            let resolvedLabel = RuleTargetFormatter.humanOutboundLabel(
                for: resolved,
                localeStore: localeStore
            )
            return localeStore.ui(
                "rules.test_verdict_resolved",
                params: ["rule": matchedName, "policy": policyLabel, "node": resolvedLabel]
            )
        }
        return localeStore.ui(
            "rules.test_verdict_simple",
            params: ["rule": matchedName, "policy": policyLabel]
        )
    }

    private func humanMatchedRuleLabel(_ matchedRule: String) -> String {
        if let matched = userRules.first(where: { $0.id == matchedRule }) {
            return RuleTargetFormatter.humanRuleTitle(
                for: matched,
                servicePacks: servicePacks,
                localeStore: localeStore
            )
        }
        if matchedRule.hasPrefix("pinned:") {
            return localeStore.ui("rules.matched_loopback")
        }
        if matchedRule.hasPrefix("node_policy:") {
            if matchedRule.contains(":direct_bypass:") {
                return localeStore.ui("rules.matched_node_bypass")
            }
            if matchedRule.contains(":allow_only") {
                return localeStore.ui("rules.matched_node_allow")
            }
            if matchedRule.hasSuffix(":force_global") {
                return localeStore.ui("rules.matched_node_force")
            }
            return localeStore.ui("rules.layer.node_policy")
        }
        if matchedRule.hasPrefix("builtin:") {
            let packId = String(matchedRule.dropFirst("builtin:".count))
            let key = "rules.pack.\(packId.lowercased())"
            if UiCopyCatalog.hasDirectTranslation(key: key, locale: "en") {
                return localeStore.ui(key)
            }
            return packId.capitalized
        }
        switch matchedRule {
        case "mode:direct":
            return localeStore.ui("mode.direct")
        case "mode:global":
            return localeStore.ui("mode.global")
        case "default":
            return localeStore.ui("rules.matched_default")
        default:
            return matchedRule
        }
    }

    internal func flashRuleFeedback(_ message: String, isError: Bool) {
        ruleFeedbackMessage = message
        isRuleFeedbackError = isError
        Task { [weak self] in
            try? await Task.sleep(nanoseconds: 2_600_000_000)
            guard let self, self.ruleFeedbackMessage == message else { return }
            self.ruleFeedbackMessage = nil
            self.isRuleFeedbackError = false
        }
    }
}
