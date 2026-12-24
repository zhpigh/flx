// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Wave 18A sovereign subscription sharing section at the bottom of `SubscriptionManagerSheetView`.
@MainActor @inline(never)
func SubscriptionShareSectionView(viewModel: AppViewModel, palette: FlxCraftPalette, localeStore: GlobalLocaleStore) -> AnyView {
    guard !viewModel.peerSubSummaries.isEmpty || !viewModel.incomingSubShareRequests.isEmpty || !viewModel.activeSubShareGrants.isEmpty else {
        return AnyView(EmptyView())
    }
    func peerName(_ peerId: String) -> String {
        viewModel.trustedPeers.first(where: { $0.peerId == peerId })?.deviceName
            ?? viewModel.meshPeers.first(where: { $0.id == peerId })?.identity.hostname ?? peerId
    }
    var blocks: [AnyView] = []
    if !viewModel.peerSubSummaries.isEmpty {
        var rows: [AnyView] = []
        for (idx, item) in viewModel.peerSubSummaries.enumerated() {
            if idx > 0 { rows.append(palette.div()) }
            let trailing: AnyView = item.summary.sharedMode.map { mode in
                palette.u(localeStore, mode == .full ? "subs.share_badge_full" : "subs.share_badge_nodes_only", _fs(21, 1, 25))
                    .flxPadH(8).flxFrame(height: 22).craftCapsuleBg(palette.badgeFill)
            } ?? palette.ubt(localeStore, _Uk.subs_share_request_btn, "arrow.down.circle", _bf(26, 9, 24, false, viewModel.isMutatingSubShare)) { _ = await viewModel.requestPeerSubscriptionSync(peerId: item.peerId, group: item.summary.group, autoSync: item.summary.autoSyncEligible) }
            rows.append(flxH3(10, flxV2(2, flxH2(6, palette.t(item.summary.group, _fs(25, 2, 21, 1)), palette.m(localeStore.ui(_Uk.subs_node_count, "count", "\(item.summary.nodeCount)"), _fs(21, 0, 22))
                            .flxPadH(6).flxFrame(height: 18).craftCapsuleBg(palette.badgeFill).ltrTechnicalField()), palette.t(item.peerName, _fs(22, 0, 23, 1))), flxSpacer(8), trailing).flxPad(14, 10))
        }
        blocks.append(flxV2(8, flxV2(2, palette.u(localeStore, _Uk.subs_share_peer_section, _fs(23, 2, 22)), palette.u(localeStore, _Uk.subs_share_peer_hint, _fs(21, 0, 23))), flxVC(0, rows).craftElevatedCard(palette: palette, cornerRadius: 10)))
    }

    if !viewModel.incomingSubShareRequests.isEmpty {
        var rows: [AnyView] = []
        for (idx, req) in viewModel.incomingSubShareRequests.enumerated() {
            if idx > 0 { rows.append(palette.div()) }
            rows.append(flxV2(8, flxH5(6, palette.dot(29, 5.5), palette.t(req.group, _fs(25, 2, 21, 1)), palette.t("·", _fs(24, 0, 23)), palette.t(peerName(req.requesterPeerId), _fs(23, 0, 22, 1)), flxSpacer()), flxH4(6, palette.upbt(localeStore, _Uk.subs_share_mode_nodes_only, nil, _bf(26, 9, 22, false, viewModel.isMutatingSubShare)) { _ = await viewModel.respondSubShareRequest(requestId: req.requestId, mode: .nodesOnly) }, palette.ubt(localeStore, _Uk.subs_share_mode_full, nil, _bf(26, 9, 24, false, viewModel.isMutatingSubShare)) { _ = await viewModel.respondSubShareRequest(requestId: req.requestId, mode: .full) }, palette.ubt(localeStore, _Uk.devices_reject, nil, _bf(26, 9, 24, false, viewModel.isMutatingSubShare)) { _ = await viewModel.respondSubShareRequest(requestId: req.requestId, mode: .reject) }, flxSpacer())).flxPad(14, 10))
        }
        blocks.append(flxV2(8, palette.u(localeStore, _Uk.subs_share_pending_section, _fs(23, 2, 22)), flxVC(0, rows).craftElevatedCard(palette: palette, cornerRadius: 10)))
    }

    if !viewModel.activeSubShareGrants.isEmpty {
        var rows: [AnyView] = []
        for (idx, grant) in viewModel.activeSubShareGrants.enumerated() {
            if idx > 0 { rows.append(palette.div()) }
            rows.append(flxH3(10, flxV2(2, flxH2(6, palette.t(grant.group, _fs(25, 2, 21, 1)), palette.u(localeStore, grant.mode == .full ? "subs.share_badge_full" : "subs.share_badge_nodes_only", _fs(20, 1, 25))
                            .flxPadH(6).flxFrame(height: 17).craftCapsuleBg(palette.badgeFill)), palette.t("\(peerName(grant.peerId)) · " + localeStore.ui(_Uk.subs_node_count, "count", "\(grant.deliveredNodeCount)"), _fs(22, 0, 23, 1))), flxSpacer(8), palette.ubt(localeStore, _Uk.subs_share_revoke_btn, nil, _bf(26, 9, 24, true, viewModel.isMutatingSubShare)) { _ = await viewModel.revokeSubShareGrant(grantId: grant.grantId) }).flxPad(14, 10))
        }
        blocks.append(flxV2(8, palette.u(localeStore, _Uk.subs_share_grants_section, _fs(23, 2, 22)), flxVC(0, rows).craftElevatedCard(palette: palette, cornerRadius: 10)))
    }
    return flxVL(14, blocks)
}
