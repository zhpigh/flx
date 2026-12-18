// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Gentle inline feedback state shown in-place on `HomeHeroControlCard` (#074)
/// when the user taps the master switch while missing nodes or network permission.
public enum MasterSwitchInlineHint: Equatable, Sendable {
    case missingNodes
    case needsNetworkPermission

    public var messageKey: String {
        switch self {
        case .missingNodes: return "home.switch_hint_no_nodes"
        case .needsNetworkPermission: return "home.switch_hint_need_perm"
        }
    }

    public var actionKey: String {
        switch self {
        case .missingNodes: return "home.switch_hint_import_cta"
        case .needsNetworkPermission: return "home.switch_hint_perm_cta"
        }
    }
}

/// Wave 69 zero-config guidance (#074, #075) on `AppViewModel`:
/// - Gentle inline feedback when toggling the top master switch with 0 nodes or missing permission
/// - 1-click recommended split-routing rules setup for zero-config Rules state
/// - 1-click pairing sheet trigger for zero-config Mesh state
@MainActor
public extension AppViewModel {
    var masterSwitchInlineHint: MasterSwitchInlineHint? {
        get { wave3031.masterSwitchInlineHint }
        set { wave3031.masterSwitchInlineHint = newValue }
    }

    /// Hero master-switch entry point (#074): never fails silently or pops an intrusive alert.
    /// Shows a calm inline action strip in-place if nodes are missing or network permission is not yet enabled.
    func requestHeroMasterSwitchFromUI(_ enable: Bool) {
        guard enable else {
            wave3031.masterSwitchInlineHint = nil
            requestMasterSwitchFromUI(false)
            return
        }
        if routableUserNodes.isEmpty {
            wave3031.masterSwitchInlineHint = .missingNodes
            return
        }
        refreshPermissions()
        let permStatus = permissionCenter.status(for: .networkTakeover)
        if permStatus == .notEnabled && !permissionCenter.isAcknowledged(.networkTakeover) {
            wave3031.masterSwitchInlineHint = .needsNetworkPermission
            return
        }
        wave3031.masterSwitchInlineHint = nil
        requestMasterSwitchFromUI(true)
    }

    func dismissMasterSwitchInlineHint() {
        wave3031.masterSwitchInlineHint = nil
    }

    /// Execute the quick action attached to the active `masterSwitchInlineHint`.
    func performMasterSwitchInlineHintAction() {
        guard let hint = wave3031.masterSwitchInlineHint else { return }
        wave3031.masterSwitchInlineHint = nil
        switch hint {
        case .missingNodes:
            lastAddError = nil
            isAddSheetPresented = true
        case .needsNetworkPermission:
            requestMasterSwitchFromUI(true)
        }
    }

    /// Recommended zero-config split-routing presets applied in one click (#075).
    static let recommendedSplitRulePresets: [(packId: String, outbound: String)] = [
        ("china_direct", "direct"),
        ("sensitive_direct", "direct"),
        ("github", "auto:fastest")
    ]

    /// Apply curated split-routing service packs in one click when the user has 0 custom rules (#075).
    /// Returns the number of newly created rules.
    @discardableResult
    func applyRecommendedSplitRules() async -> Int {
        guard !wave3031.isApplyingRecommendedRules else { return 0 }
        wave3031.isApplyingRecommendedRules = true
        defer { wave3031.isApplyingRecommendedRules = false }

        let existingPacks = Set(
            userRules
                .filter { $0.conditionType.lowercased() == "service_pack" }
                .map { $0.conditionValue.lowercased() }
        )
        var addedCount = 0
        for preset in Self.recommendedSplitRulePresets where !existingPacks.contains(preset.packId) {
            let ok = await upsertRule(
                id: nil,
                condition: .servicePack(id: preset.packId),
                outbound: preset.outbound,
                enabled: true,
                note: nil
            )
            if ok { addedCount += 1 }
        }
        if addedCount > 0 {
            flashRuleFeedback(
                localeStore.ui("rules.recommended_applied", params: ["count": "\(addedCount)"]),
                isError: false
            )
        }
        return addedCount
    }

    /// 1-click pairing entry point from zero-config Home Mesh strip or Devices page (#075).
    func openQuickPairSheet(joinMode: Bool = false) {
        requestLocalNetworkActionFromUI { [weak self] in
            guard let self else { return }
            self.pairSheetInitialJoinMode = joinMode
            self.lastPairInspectResult = nil
            self.pairJoinError = nil
            self.isPairSheetPresented = true
            if !joinMode {
                Task { await self.createPairingCode() }
            }
        }
    }
}
