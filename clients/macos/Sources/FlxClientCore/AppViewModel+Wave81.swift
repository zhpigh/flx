// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 81B five-dimensional zero-regex routing & live Mesh path / egress helpers on `AppViewModel`:
/// 1. Direct `.app` drag-and-drop -> `app_process(includeChildren: true)` rule submission + friendly non-`.app` rejection
/// 2. Live Connections 1-click "Set as Rule" (`host:port` -> clean domain/IP rule + inline banner)
/// 3. Rule Tester 1-click "Create Rule for Domain" + humanized matched-rule attribution
/// 4. Paired Mesh device real-time path & circle egress sharing summaries (gracefully degrading)
@MainActor
public extension AppViewModel {
    // MARK: - 1. Drag-and-Drop `.app` Process-Tree Rule Creation

    /// Inspect a dropped file URL; if it is a valid `.app` bundle, immediately create an
    /// `app_process` rule with `includeChildren = true`, submit to daemon, and show calm 1-line feedback.
    /// Non-`.app` files/folders never crash and display a friendly localized prompt in place.
    @discardableResult
    func createRuleFromDroppedFileURL(
        _ url: URL,
        outbound: String = "auto:fastest"
    ) async -> Bool {
        guard let meta = AppBundleInspector.inspectAppBundle(at: url) else {
            reportInvalidDroppedApp()
            return false
        }
        let condition = UserRuleConditionInput.appProcess(
            nameOrBundle: meta.matchIdentifier,
            includeChildren: true
        )
        let saved = await upsertRule(
            id: nil,
            condition: condition,
            outbound: outbound,
            enabled: true,
            note: meta.displayName
        )
        if saved {
            flashRuleFeedback(
                localeStore.ui("rules.drop_added_feedback", params: ["app": meta.displayName]),
                isError: false
            )
        }
        return saved
    }

    /// Surface a calm inline prompt when a user drops a non-`.app` file or folder onto the Rules page.
    func reportInvalidDroppedApp() {
        flashRuleFeedback(localeStore.ui("rules.drop_invalid_app"), isError: true)
    }

    // MARK: - 2. Live Connections 1-Click "Set as Rule"

    /// Create a clean domain/IP rule from a Live Connections entry (auto-stripping `:443` / `:port`)
    /// and display a restrained inline confirmation banner inside the Live Connections sheet.
    @discardableResult
    func createRuleFromLiveConnection(target: String, outbound: String) async -> Bool {
        let cleanHost = RuleTargetFormatter.liveConnectionRuleHost(from: target)
        guard !cleanHost.isEmpty,
              let condition = RuleTargetFormatter.parseHostOrCidrCondition(from: cleanHost) else {
            setLiveConnBanner(localeStore.ui("err.internal"), isError: true)
            return false
        }
        let saved = await upsertRule(
            id: nil,
            condition: condition,
            outbound: outbound,
            enabled: true,
            note: nil
        )
        if saved {
            setLiveConnBanner(
                localeStore.ui("liveconn.rule_created", params: ["host": cleanHost]),
                isError: false
            )
        } else {
            let errText = lastRuleMutationError ?? localeStore.ui("err.internal")
            setLiveConnBanner(errText, isError: true)
        }
        return saved
    }

    // MARK: - 3. Rule Tester 1-Click "Create Rule for Domain"

    /// Returns `true` when the tested target is eligible for a 1-click dedicated domain/IP rule
    /// (not protected by anti-self-lockout and not already covered by an existing dedicated rule).
    func canQuickCreateRuleForTestResult(_ result: RulesTestResult) -> Bool {
        guard resolvedMatchedLayer(for: result) != .antiSelfLockout else { return false }
        let cleanHost = RuleTargetFormatter.extractDisplayHost(from: result.canonicalHost)
        guard !cleanHost.isEmpty,
              RuleTargetFormatter.parseHostOrCidrCondition(from: cleanHost) != nil else {
            return false
        }
        if hasDedicatedUserRule(forHost: cleanHost) {
            return false
        }
        if resolvedMatchedLayer(for: result) == .userRule,
           let source = result.matchedSource?.lowercased(),
           source == "user_rule:domain_suffix" || source == "user_rule:ip_cidr" || source == "user_rule:api_endpoint" {
            return false
        }
        return true
    }

    /// Check whether `userRules` already contains a dedicated rule for `cleanHost`.
    func hasDedicatedUserRule(forHost cleanHost: String) -> Bool {
        let lower = cleanHost.lowercased()
        return userRules.contains { rule in
            let kind = rule.conditionType.lowercased()
            let val = rule.conditionValue.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
            switch kind {
            case "domain_suffix":
                return val == lower
            case "ip_cidr":
                return val == lower || val == "\(lower)/32" || val == "\(lower)/128"
            default:
                return false
            }
        }
    }

    /// Create a dedicated rule for a tested URL's canonical host in 1 click, sync `userRules`,
    /// re-evaluate `rules.test`, and show calm inline feedback.
    @discardableResult
    func createRuleFromTestResult(
        _ result: RulesTestResult,
        outbound: String? = nil
    ) async -> Bool {
        let cleanHost = RuleTargetFormatter.extractDisplayHost(from: result.canonicalHost)
        guard !cleanHost.isEmpty,
              let condition = RuleTargetFormatter.parseHostOrCidrCondition(from: cleanHost) else {
            return false
        }
        let chosenOutbound = outbound ?? "auto:fastest"
        let saved = await upsertRule(
            id: nil,
            condition: condition,
            outbound: chosenOutbound,
            enabled: true,
            note: nil
        )
        if saved {
            await testRule(target: cleanHost, app: result.app)
            flashRuleFeedback(
                localeStore.ui("rules.test_created_feedback", params: ["host": cleanHost]),
                isError: false
            )
        }
        return saved
    }

    // MARK: - 4. Paired Mesh Real-Time Path & Circle Egress Summaries

    /// Normalized real-time path & RTT readout for a paired Mesh device:
    /// e.g. `直连 · 12 ms` / `加密中继` / `加密中继 · 48 ms` / `链路波动` / `已断开`.
    /// Never emits fake `0 ms` or dangling `· —`.
    func meshDevicePathSummary(for device: UnifiedMeshDevice) -> String {
        guard device.isConnected else {
            return localeStore.ui("devices.disconnected")
        }
        switch device.linkTruth {
        case .directVerified:
            if let rtt = device.lastRttMs {
                let effective = max(UInt32(1), rtt)
                return "\(localeStore.ui("devices.path_direct_short")) · \(effective) ms"
            }
            return localeStore.ui("devices.path_direct")
        case .relayedVerified:
            if let rtt = device.lastRttMs, rtt > 0 {
                return "\(localeStore.ui("devices.path_relayed")) · \(rtt) ms"
            }
            return localeStore.ui("devices.path_relayed")
        case .degraded:
            if let rtt = device.lastRttMs, rtt > 0 {
                return "\(localeStore.ui("devices.path_degraded")) · \(rtt) ms"
            }
            return localeStore.ui("devices.path_degraded")
        case .offline:
            return localeStore.ui("devices.offline")
        case .connecting, .pendingVerify:
            return localeStore.ui("devices.path_pending")
        }
    }

    /// Graceful summary of the active circle's shared / borrowed egress exit state.
    /// Reuses existing daemon snapshots (`activeSelectedCircle`, `outboundGroups`, `liquidStatus`, `lastLiquidDecision`)
    /// and degrades cleanly when optional fields are absent.
    func meshCircleEgressSummary() -> String {
        if let circle = activeSelectedCircle, circle.isVpnShareEnabled {
            let circleName = circle.isPersonal
                ? localeStore.ui("w31.circle_personal")
                : circle.displayName
            let groupLabel = wave3031.outboundGroups
                .first { $0.groupId == circle.vpnShareTargetGroupId }?.name
                ?? localeStore.ui("w31.default_shared_group")
            return localeStore.ui(
                "devices.egress_circle_bound",
                params: ["circle": circleName, "exit": groupLabel]
            )
        }
        if let decision = lastLiquidDecision,
           (decision.selectedKind == .peerSingleHopEgress || decision.selectedKind == .peerMultiHopCascade),
           let hop = decision.hops.first(where: { !$0.isEmpty }) {
            let peerName = unifiedMeshDevices.first(where: { $0.id == hop })?.name ?? hop
            return localeStore.ui("devices.egress_via_peer", params: ["peer": peerName])
        }
        let shareEnabled = (liquidStatus?.shareEgress ?? .auto) != .off
        guard shareEnabled else {
            return localeStore.ui("devices.egress_summary_off")
        }
        let exitLabel = routableUserNodes.isEmpty
            ? localeStore.ui("mode.direct")
            : homeExitDisplayName()
        return localeStore.ui("devices.egress_summary_on", params: ["exit": exitLabel])
    }
}
