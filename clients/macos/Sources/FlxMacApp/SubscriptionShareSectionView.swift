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
            if idx > 0 { rows.append(flxDivider(palette.hairline)) }
            let trailing: AnyView = item.summary.sharedMode.map { mode in
                flxText(localeStore.ui(mode == .full ? "subs.share_badge_full" : "subs.share_badge_nodes_only"), 10.5, .medium, palette.accent)
                    .flxPad(.horizontal, 8).flxFrame(height: 22).craftCapsuleBg(palette.badgeFill)
            } ?? CraftBorderedButton(title: localeStore.ui("subs.share_request_btn"), systemImage: "arrow.down.circle", height: 26, horizontalPadding: 9, palette: palette, disabled: viewModel.isMutatingSubShare) {
                flxTask { _ = await viewModel.requestPeerSubscriptionSync(peerId: item.peerId, group: item.summary.group, autoSync: item.summary.autoSyncEligible) }
            }
            rows.append(flxHList(spacing: 10, [
                flxVList(alignment: .leading, spacing: 2, [
                    flxHList(spacing: 6, [
                        flxText(item.summary.group, 12.5, .semibold, palette.textPrimary).flxLineLimit(1),
                        flxText(localeStore.ui("subs.node_count", params: ["count": "\(item.summary.nodeCount)"]), 10.5, .regular, palette.textSecondary, .monospaced)
                            .flxPad(.horizontal, 6).flxFrame(height: 18).craftCapsuleBg(palette.badgeFill).ltrTechnicalField()
                    ]),
                    flxText(item.peerName, 11, .regular, palette.textTertiary).flxLineLimit(1)
                ]),
                flxSpacer(8), trailing
            ]).flxPad(flxEdge(14, 10)))
        }
        blocks.append(flxVList(alignment: .leading, spacing: 8, [
            flxVList(alignment: .leading, spacing: 2, [
                flxText(localeStore.ui("subs.share_peer_section"), 11.5, .semibold, palette.textSecondary),
                flxText(localeStore.ui("subs.share_peer_hint"), 10.5, .regular, palette.textTertiary)
            ]),
            flxVList(spacing: 0, rows).craftElevatedCard(palette: palette, cornerRadius: 10)
        ]))
    }

    if !viewModel.incomingSubShareRequests.isEmpty {
        var rows: [AnyView] = []
        for (idx, req) in viewModel.incomingSubShareRequests.enumerated() {
            if idx > 0 { rows.append(flxDivider(palette.hairline)) }
            rows.append(flxVList(alignment: .leading, spacing: 8, [
                flxHList(spacing: 6, [
                    CraftStatusDot(color: palette.statusAmber, size: 5.5),
                    flxText(req.group, 12.5, .semibold, palette.textPrimary).flxLineLimit(1),
                    flxText("·", 12, .regular, palette.textTertiary),
                    flxText(peerName(req.requesterPeerId), 11.5, .regular, palette.textSecondary).flxLineLimit(1),
                    flxSpacer()
                ]),
                flxHList(spacing: 6, [
                    CraftPrimaryButton(title: localeStore.ui("subs.share_mode_nodes_only"), height: 26, horizontalPadding: 9, fontSize: 11, palette: palette, disabled: viewModel.isMutatingSubShare) {
                        flxTask { _ = await viewModel.respondSubShareRequest(requestId: req.requestId, mode: .nodesOnly) }
                    },
                    CraftBorderedButton(title: localeStore.ui("subs.share_mode_full"), height: 26, horizontalPadding: 9, palette: palette, disabled: viewModel.isMutatingSubShare) {
                        flxTask { _ = await viewModel.respondSubShareRequest(requestId: req.requestId, mode: .full) }
                    },
                    CraftBorderedButton(title: localeStore.ui("devices.reject"), height: 26, horizontalPadding: 9, palette: palette, disabled: viewModel.isMutatingSubShare) {
                        flxTask { _ = await viewModel.respondSubShareRequest(requestId: req.requestId, mode: .reject) }
                    },
                    flxSpacer()
                ])
            ]).flxPad(flxEdge(14, 10)))
        }
        blocks.append(flxVList(alignment: .leading, spacing: 8, [
            flxText(localeStore.ui("subs.share_pending_section"), 11.5, .semibold, palette.textSecondary),
            flxVList(spacing: 0, rows).craftElevatedCard(palette: palette, cornerRadius: 10)
        ]))
    }

    if !viewModel.activeSubShareGrants.isEmpty {
        var rows: [AnyView] = []
        for (idx, grant) in viewModel.activeSubShareGrants.enumerated() {
            if idx > 0 { rows.append(flxDivider(palette.hairline)) }
            rows.append(flxHList(spacing: 10, [
                flxVList(alignment: .leading, spacing: 2, [
                    flxHList(spacing: 6, [
                        flxText(grant.group, 12.5, .semibold, palette.textPrimary).flxLineLimit(1),
                        flxText(localeStore.ui(grant.mode == .full ? "subs.share_badge_full" : "subs.share_badge_nodes_only"), 10, .medium, palette.accent)
                            .flxPad(.horizontal, 6).flxFrame(height: 17).craftCapsuleBg(palette.badgeFill)
                    ]),
                    flxText("\(peerName(grant.peerId)) · " + localeStore.ui("subs.node_count", params: ["count": "\(grant.deliveredNodeCount)"]), 11, .regular, palette.textTertiary).flxLineLimit(1)
                ]),
                flxSpacer(8),
                CraftBorderedButton(title: localeStore.ui("subs.share_revoke_btn"), destructive: true, height: 26, horizontalPadding: 9, palette: palette, disabled: viewModel.isMutatingSubShare) {
                    flxTask { _ = await viewModel.revokeSubShareGrant(grantId: grant.grantId) }
                }
            ]).flxPad(flxEdge(14, 10)))
        }
        blocks.append(flxVList(alignment: .leading, spacing: 8, [
            flxText(localeStore.ui("subs.share_grants_section"), 11.5, .semibold, palette.textSecondary),
            flxVList(spacing: 0, rows).craftElevatedCard(palette: palette, cornerRadius: 10)
        ]))
    }
    return flxVList(alignment: .leading, spacing: 14, blocks)
}
