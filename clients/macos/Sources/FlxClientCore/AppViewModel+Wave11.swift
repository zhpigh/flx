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
        for group in regionGroups where _flxLow(group.target) != "auto:fastest" {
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
        await refreshGeoPackStatus()
        await refreshAutoEvolveStatus()
    }

    /// Shared `rules.set` mutation executor collapsing duplicate async state machines (zero async closure).
    @inline(never)
    private func runRuleMutation(
        params: [String: JSONValue],
        reason: String,
        refreshRulesAfter: Bool,
        clearError: Bool,
        feedback: String? = nil,
        logSummary: String? = nil,
        fixedLogDetail: String? = nil
    ) async -> Bool {
        isMutatingRule = true
        if clearError { lastRuleMutationError = nil }
        defer { isMutatingRule = false }

        let env = await _flxCallTrusted(transport, "rules.set", params, reason: reason, locale: localeStore.requestedLocale)
        lastEnvelope = env
        if env.ok, let result = env.facts.decode(RulesSetResult.self) {
            userRules = result.rules
            applyBackendNodePolicies(result.nodePolicies)
            if clearError { lastRuleMutationError = nil }
            if let feedback { flashRuleFeedback(feedback, isError: false) }
            if let logSummary {
                appendRuntimeLog(category: .rule, source: .rule, summary: logSummary, detail: fixedLogDetail ?? result.ruleId)
            }
            await refreshIfChanged(force: true)
            if refreshRulesAfter { await refreshRules() }
            return true
        } else {
            let errText = localeStore.renderEnvelopeMessage(env)
            if clearError { lastRuleMutationError = errText }
            flashRuleFeedback(errText, isError: true)
            appendRuntimeLog(category: .warning, source: .rule, summary: errText)
            return false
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
        let targetLabel = RuleTargetFormatter.humanOutboundLabel(for: outbound, localeStore: localeStore)
        var extra: [String: JSONValue] = [
            "action": .string("upsert"),
            "condition": condition.toJSONValue(),
            "outbound": .string(outbound),
            "enabled": .bool(enabled)
        ]
        if let id, !_flxTrim(id).isEmpty { extra["id"] = .string(id) }
        if let note, !_flxTrim(note).isEmpty { extra["note"] = .string(note) }
        return await runRuleMutation(
            params: extra,
            reason: "macos rule upsert",
            refreshRulesAfter: true,
            clearError: true,
            feedback: localeStore.ui(_Uk.rules_feedback_saved, "target", targetLabel),
            logSummary: localeStore.ui(_Uk.logs_ev_rule_saved, "target", targetLabel)
        )
    }

    /// Delete a user rule via `rules.set` (`action: "delete"`).
    @discardableResult
    func deleteRule(id: String) async -> Bool {
        await runRuleMutation(
            params: ["action": .string("delete"), "id": .string(id)],
            reason: "macos rule delete",
            refreshRulesAfter: true,
            clearError: false,
            feedback: localeStore.ui(_Uk.rules_feedback_deleted),
            logSummary: localeStore.ui(_Uk.logs_ev_rule_deleted),
            fixedLogDetail: id
        )
    }

    /// Toggle an existing rule's `enabled` state in-place via Wave 16A `rules.set` (`action: "toggle"`).
    @discardableResult
    func toggleRule(id: String, enabled: Bool) async -> Bool {
        guard userRules.contains(where: { $0.id == id }) else { return false }
        return await runRuleMutation(
            params: ["action": .string("toggle"), "id": .string(id), "enabled": .bool(enabled)],
            reason: "macos rule toggle",
            refreshRulesAfter: false,
            clearError: true
        )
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

    @inline(never)
    private func applyTestRuleEnv(_ env: ResponseEnvelope) {
        lastEnvelope = env
        if env.ok, let decoded = env.facts.decode(RulesTestResult.self) {
            lastRuleTestResult = decoded
            let targetDisplay = displayOutboundName(decoded.resolvedOutbound ?? decoded.targetPolicy)
            appendRuntimeLog(
                category: decoded.failClosed ? .warning : .rule,
                source: .rule,
                summary: localeStore.ui(_Uk.logs_ev_rule_tested, "host", decoded.canonicalHost, "target", targetDisplay),
                detail: decoded.matchedRule
            )
        } else {
            let errText = localeStore.renderEnvelopeMessage(env)
            lastRuleTestResult = nil
            lastRuleTestError = errText
            appendRuntimeLog(category: .warning, source: .rule, summary: errText)
        }
    }

    /// Evaluate any URL, domain, IP, or optional app process via `rules.test`.
    /// Strips `?query`, `#fragment`, and `user:pass@` credentials on the client before RPC dispatch.
    func testRule(target: String, app: String? = nil) async {
        let trimmed = _flxTrim(target)
        guard !trimmed.isEmpty else { return }
        isTestingRule = true; lastRuleTestError = nil
        defer { isTestingRule = false }

        let sanitized = RuleTargetFormatter.sanitizeRuleTestTarget(from: trimmed)
        let wireTarget = sanitized?.host ?? RuleTargetFormatter.extractDisplayHost(from: trimmed)
        guard !wireTarget.isEmpty else {
            lastRuleTestResult = nil; lastRuleTestError = localeStore.ui("err.invalid_argument"); return
        }
        let env = await transport.testRule(target: wireTarget, app: app, port: sanitized?.port, path: sanitized?.path, locale: localeStore.requestedLocale)
        applyTestRuleEnv(env)
    }

    /// Present the 2-step Add Rule sheet pre-filled with a dropped `.app` bundle,
    /// always refreshing `rules.list` so `regionGroups` reflects the latest node topology.
    func openAddRuleSheet(withDroppedApp draft: DroppedAppDraft? = nil) {
        editingRule = nil
        pendingDroppedApp = draft
        lastRuleMutationError = nil
        isAddRuleSheetPresented = true
        _flxRunTask { await self.refreshRules() }
    }

    /// Format a `RulesTestResult` into a single calm human-readable line.
    func formatRuleTestVerdict(_ result: RulesTestResult) -> String {
        let matchedName = humanMatchedRuleLabel(result.matchedRule, matchedSource: result.matchedSource)
        let policyLabel = RuleTargetFormatter.humanOutboundLabel(
            for: result.targetPolicy,
            localeStore: localeStore
        )
        if result.failClosed {
            return localeStore.ui(_Uk.rules_test_verdict_fail_closed, "rule", matchedName, "policy", policyLabel)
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
        return localeStore.ui(_Uk.rules_test_verdict_simple, "rule", matchedName, "policy", policyLabel)
    }

    private func humanMatchedRuleLabel(_ matchedRule: String, matchedSource: String? = nil) -> String {
        if let matched = userRules.first(where: { $0.id == matchedRule }) {
            let title = RuleTargetFormatter.humanRuleTitle(
                for: matched,
                servicePacks: servicePacks,
                localeStore: localeStore
            )
            let kindLabel = humanConditionKindLabel(matched.conditionType)
            return "\(kindLabel) · \(title)"
        }
        if matchedRule.hasPrefix("pinned:") {
            return localeStore.ui(_Uk.rules_matched_loopback)
        }
        if matchedRule.hasPrefix("node_policy:") {
            if matchedRule.contains(":direct_bypass:") {
                return localeStore.ui(_Uk.rules_matched_node_bypass)
            }
            if matchedRule.contains(":allow_only") {
                return localeStore.ui(_Uk.rules_matched_node_allow)
            }
            if matchedRule.hasSuffix(":force_global") {
                return localeStore.ui(_Uk.rules_matched_node_force)
            }
            return localeStore.ui(_Uk.rules_layer_node_policy)
        }
        if matchedRule.hasPrefix("builtin:") {
            let packId = String(matchedRule.dropFirst("builtin:".count))
            let key = "rules.pack.\(_flxLow(packId))"
            let packName = UiCopyCatalog.hasDirectTranslation(key: key, locale: "en")
                ? localeStore.ui(key)
                : packId.capitalized
            return "\(localeStore.ui("liveconn.rule_type.service_pack")) · \(packName)"
        }
        switch matchedRule {
        case "mode:direct":
            return localeStore.ui(_Uk.mode_direct)
        case "mode:global":
            return localeStore.ui(_Uk.mode_global)
        case "default":
            return localeStore.ui(_Uk.rules_matched_default)
        default:
            break
        }
        if let source = matchedSource?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased(),
           !source.isEmpty {
            if let kind = source.split(separator: ":", maxSplits: 1).dropFirst().first {
                let kindStr = String(kind)
                if source.hasPrefix("user_rule:") {
                    return humanConditionKindLabel(kindStr)
                }
                if source.hasPrefix("service_pack:") || source.hasPrefix("builtin_service_pack:") {
                    let key = "rules.pack.\(kindStr)"
                    let packName = UiCopyCatalog.hasDirectTranslation(key: key, locale: "en")
                        ? localeStore.ui(key)
                        : kindStr.capitalized
                    return "\(localeStore.ui("liveconn.rule_type.service_pack")) · \(packName)"
                }
            }
            if source == "anti_self_lockout_pin" { return localeStore.ui(_Uk.rules_matched_loopback) }
            if source == "default_outbound" { return localeStore.ui(_Uk.rules_matched_default) }
            if source == "base_or_lease_rule" { return localeStore.ui("liveconn.rule_type.rule") }
        }
        return localeStore.ui("liveconn.rule_type.rule")
    }

    private func humanConditionKindLabel(_ rawType: String) -> String {
        switch _flxLow(rawType) {
        case "service_pack": return localeStore.ui("liveconn.rule_type.service_pack")
        case "app_process": return localeStore.ui(_Uk.liveconn_rule_type_app)
        case "ip_cidr": return localeStore.ui(_Uk.liveconn_rule_type_ip)
        case "api_endpoint": return localeStore.ui(_Uk.rules_subtitle_api_endpoint)
        case "process_and_target": return localeStore.ui(_Uk.rules_subtitle_process_target)
        default: return localeStore.ui(_Uk.liveconn_rule_type_domain)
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
