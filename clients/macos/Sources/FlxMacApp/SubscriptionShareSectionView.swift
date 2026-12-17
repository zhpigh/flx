// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Wave 18A sovereign subscription sharing section at the bottom of `SubscriptionManagerSheetView`.
@MainActor @inline(never)
func SubscriptionShareSectionView(
    viewModel: AppViewModel,
    palette: FlxCraftPalette,
    localeStore: GlobalLocaleStore
) -> AnyView {
    guard !viewModel.peerSubSummaries.isEmpty
            || !viewModel.incomingSubShareRequests.isEmpty
            || !viewModel.activeSubShareGrants.isEmpty else {
        return AnyView(EmptyView())
    }

    func peerDisplayName(for peerId: String) -> String {
        if let tp = viewModel.trustedPeers.first(where: { $0.peerId == peerId }) { return tp.deviceName }
        if let mp = viewModel.meshPeers.first(where: { $0.id == peerId }) { return mp.identity.hostname }
        return peerId
    }

    var blocks: [AnyView] = []
    if !viewModel.peerSubSummaries.isEmpty {
        let rows: [AnyView] = viewModel.peerSubSummaries.enumerated().flatMap { idx, item -> [AnyView] in
            let row = FlxHStack(spacing: 10) {
                FlxVStack(alignment: .leading, spacing: 2) {
                    FlxHStack(spacing: 6) {
                        flxText(item.summary.group, 12.5, .semibold, palette.textPrimary).flxLineLimit(1)
                        flxText(localeStore.ui("subs.node_count", params: ["count": "\(item.summary.nodeCount)"]), 10.5, .regular, palette.textSecondary, .monospaced)
                            .flxPad(.horizontal, 6).flxFrame(height: 18).craftCapsuleBg(palette.badgeFill).ltrTechnicalField()
                    }
                    flxText(item.peerName, 11, .regular, palette.textTertiary).flxLineLimit(1)
                }
                Spacer(minLength: 8)
                if let mode = item.summary.sharedMode {
                    flxText(localeStore.ui(mode == .full ? "subs.share_badge_full" : "subs.share_badge_nodes_only"), 10.5, .medium, palette.accent)
                        .flxPad(.horizontal, 8).flxFrame(height: 22).craftCapsuleBg(palette.badgeFill)
                } else {
                    CraftBorderedButton(
                        title: localeStore.ui("subs.share_request_btn"), systemImage: "arrow.down.circle",
                        height: 26, horizontalPadding: 9, palette: palette, disabled: viewModel.isMutatingSubShare
                    ) {
                        Task { _ = await viewModel.requestPeerSubscriptionSync(peerId: item.peerId, group: item.summary.group, autoSync: item.summary.autoSyncEligible) }
                    }
                }
            }.flxPad(flxEdge(14, 10))
            return idx > 0 ? [flxDivider(palette.hairline), row] : [row]
        }
        blocks.append(FlxVStack(alignment: .leading, spacing: 8) {
            FlxVStack(alignment: .leading, spacing: 2) {
                flxText(localeStore.ui("subs.share_peer_section"), 11.5, .semibold, palette.textSecondary)
                flxText(localeStore.ui("subs.share_peer_hint"), 10.5, .regular, palette.textTertiary)
            }
            flxVList(spacing: 0, rows).craftElevatedCard(palette: palette, cornerRadius: 10)
        })
    }

    if !viewModel.incomingSubShareRequests.isEmpty {
        let rows: [AnyView] = viewModel.incomingSubShareRequests.enumerated().flatMap { idx, req -> [AnyView] in
            let row = FlxVStack(alignment: .leading, spacing: 8) {
                FlxHStack(spacing: 6) {
                    CraftStatusDot(color: palette.statusAmber, size: 5.5)
                    flxText(req.group, 12.5, .semibold, palette.textPrimary).flxLineLimit(1)
                    Text("·").flxFg(palette.textTertiary)
                    flxText(peerDisplayName(for: req.requesterPeerId), 11.5, .regular, palette.textSecondary).flxLineLimit(1)
                    Spacer()
                }
                FlxHStack(spacing: 6) {
                    CraftPrimaryButton(
                        title: localeStore.ui("subs.share_mode_nodes_only"), height: 26, horizontalPadding: 9,
                        fontSize: 11, palette: palette, disabled: viewModel.isMutatingSubShare
                    ) { Task { _ = await viewModel.respondSubShareRequest(requestId: req.requestId, mode: .nodesOnly) } }
                    CraftBorderedButton(
                        title: localeStore.ui("subs.share_mode_full"), height: 26, horizontalPadding: 9,
                        palette: palette, disabled: viewModel.isMutatingSubShare
                    ) { Task { _ = await viewModel.respondSubShareRequest(requestId: req.requestId, mode: .full) } }
                    CraftBorderedButton(
                        title: localeStore.ui("devices.reject"), height: 26, horizontalPadding: 9,
                        palette: palette, disabled: viewModel.isMutatingSubShare
                    ) { Task { _ = await viewModel.respondSubShareRequest(requestId: req.requestId, mode: .reject) } }
                    Spacer()
                }
            }.flxPad(flxEdge(14, 10))
            return idx > 0 ? [flxDivider(palette.hairline), row] : [row]
        }
        blocks.append(FlxVStack(alignment: .leading, spacing: 8) {
            flxText(localeStore.ui("subs.share_pending_section"), 11.5, .semibold, palette.textSecondary)
            flxVList(spacing: 0, rows).craftElevatedCard(palette: palette, cornerRadius: 10)
        })
    }

    if !viewModel.activeSubShareGrants.isEmpty {
        let rows: [AnyView] = viewModel.activeSubShareGrants.enumerated().flatMap { idx, grant -> [AnyView] in
            let row = FlxHStack(spacing: 10) {
                FlxVStack(alignment: .leading, spacing: 2) {
                    FlxHStack(spacing: 6) {
                        flxText(grant.group, 12.5, .semibold, palette.textPrimary).flxLineLimit(1)
                        flxText(localeStore.ui(grant.mode == .full ? "subs.share_badge_full" : "subs.share_badge_nodes_only"), 10, .medium, palette.accent)
                            .flxPad(.horizontal, 6).flxFrame(height: 17).craftCapsuleBg(palette.badgeFill)
                    }
                    flxText("\(peerDisplayName(for: grant.peerId)) · " + localeStore.ui("subs.node_count", params: ["count": "\(grant.deliveredNodeCount)"]), 11, .regular, palette.textTertiary).flxLineLimit(1)
                }
                Spacer(minLength: 8)
                CraftBorderedButton(
                    title: localeStore.ui("subs.share_revoke_btn"), destructive: true, height: 26,
                    horizontalPadding: 9, palette: palette, disabled: viewModel.isMutatingSubShare
                ) { Task { _ = await viewModel.revokeSubShareGrant(grantId: grant.grantId) } }
            }.flxPad(flxEdge(14, 10))
            return idx > 0 ? [flxDivider(palette.hairline), row] : [row]
        }
        blocks.append(FlxVStack(alignment: .leading, spacing: 8) {
            flxText(localeStore.ui("subs.share_grants_section"), 11.5, .semibold, palette.textSecondary)
            flxVList(spacing: 0, rows).craftElevatedCard(palette: palette, cornerRadius: 10)
        })
    }

    return flxVList(alignment: .leading, spacing: 14, blocks)
}
