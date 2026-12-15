// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Wave 18A sovereign subscription sharing section gently placed at the bottom of `SubscriptionManagerSheetView`:
/// 1. Peer subscription summaries (redacted: group + node count ONLY, never exposes origin URL) with 1-click Request Sync
/// 2. Incoming share requests awaiting owner approval (`Nodes Only (Hide Link)` / `Full Sync` / `Decline`)
/// 3. Active shared subscription grants with 1-click Revoke
struct SubscriptionShareSectionView: View {
    @ObservedObject var viewModel: AppViewModel
    let palette: FlxCraftPalette
    @ObservedObject var localeStore: GlobalLocaleStore

    private var hasAnyShareContent: Bool {
        !viewModel.peerSubSummaries.isEmpty
            || !viewModel.incomingSubShareRequests.isEmpty
            || !viewModel.activeSubShareGrants.isEmpty
    }

    var body: AnyView {
        guard hasAnyShareContent else {
            return AnyView(EmptyView())
        }
        return AnyView(
            VStack(alignment: .leading, spacing: 14) {
                if !viewModel.peerSubSummaries.isEmpty {
                    peerSummariesBlock
                }
                if !viewModel.incomingSubShareRequests.isEmpty {
                    incomingRequestsBlock
                }
                if !viewModel.activeSubShareGrants.isEmpty {
                    activeGrantsBlock
                }
            }
        )
    }

    private var peerSummariesBlock: AnyView {
        AnyView(VStack(alignment: .leading, spacing: 8) {
            VStack(alignment: .leading, spacing: 2) {
                Text(localeStore.ui("subs.share_peer_section"))
                    .font(.system(size: 11.5, weight: .semibold))
                    .foregroundStyle(palette.textSecondary)
                Text(localeStore.ui("subs.share_peer_hint"))
                    .font(.system(size: 10.5))
                    .foregroundStyle(palette.textTertiary)
            }

            VStack(spacing: 0) {
                ForEach(Array(viewModel.peerSubSummaries.enumerated()), id: \.element.id) { idx, item in
                    if idx > 0 {
                        Rectangle().fill(palette.hairline).frame(height: 0.5)
                    }
                    HStack(spacing: 10) {
                        VStack(alignment: .leading, spacing: 2) {
                            HStack(spacing: 6) {
                                Text(item.summary.group)
                                    .font(.system(size: 12.5, weight: .semibold))
                                    .foregroundStyle(palette.textPrimary)
                                    .lineLimit(1)
                                Text(localeStore.ui("subs.node_count", params: ["count": "\(item.summary.nodeCount)"]))
                                    .font(.system(size: 10.5, design: .monospaced))
                                    .foregroundStyle(palette.textSecondary)
                                    .padding(.horizontal, 6)
                                    .frame(height: 18)
                                    .background(palette.badgeFill, in: Capsule())
                                    .ltrTechnicalField()
                            }
                            Text(item.peerName)
                                .font(.system(size: 11))
                                .foregroundStyle(palette.textTertiary)
                                .lineLimit(1)
                        }
                        Spacer(minLength: 8)
                        if let mode = item.summary.sharedMode {
                            Text(localeStore.ui(mode == .full ? "subs.share_badge_full" : "subs.share_badge_nodes_only"))
                                .font(.system(size: 10.5, weight: .medium))
                                .foregroundStyle(palette.accent)
                                .padding(.horizontal, 8)
                                .frame(height: 22)
                                .background(palette.badgeFill, in: Capsule())
                        } else {
                            CraftBorderedButton(
                                title: localeStore.ui("subs.share_request_btn"),
                                systemImage: "arrow.down.circle",
                                height: 26,
                                horizontalPadding: 9,
                                palette: palette,
                                disabled: viewModel.isMutatingSubShare
                            ) {
                                Task {
                                    _ = await viewModel.requestPeerSubscriptionSync(
                                        peerId: item.peerId,
                                        group: item.summary.group,
                                        autoSync: item.summary.autoSyncEligible
                                    )
                                }
                            }
                        }
                    }
                    .padding(.horizontal, 14)
                    .padding(.vertical, 10)
                }
            }
            .craftElevatedCard(palette: palette, cornerRadius: 10)
        })
    }

    private var incomingRequestsBlock: AnyView {
        AnyView(VStack(alignment: .leading, spacing: 8) {
            Text(localeStore.ui("subs.share_pending_section"))
                .font(.system(size: 11.5, weight: .semibold))
                .foregroundStyle(palette.textSecondary)

            VStack(spacing: 0) {
                ForEach(Array(viewModel.incomingSubShareRequests.enumerated()), id: \.element.id) { idx, req in
                    if idx > 0 {
                        Rectangle().fill(palette.hairline).frame(height: 0.5)
                    }
                    VStack(alignment: .leading, spacing: 8) {
                        HStack(spacing: 6) {
                            CraftStatusDot(color: palette.statusAmber, size: 5.5)
                            Text(req.group)
                                .font(.system(size: 12.5, weight: .semibold))
                                .foregroundStyle(palette.textPrimary)
                                .lineLimit(1)
                            Text("·").foregroundStyle(palette.textTertiary)
                            Text(peerDisplayName(for: req.requesterPeerId))
                                .font(.system(size: 11.5))
                                .foregroundStyle(palette.textSecondary)
                                .lineLimit(1)
                            Spacer()
                        }

                        HStack(spacing: 6) {
                            CraftPrimaryButton(
                                title: localeStore.ui("subs.share_mode_nodes_only"),
                                height: 26,
                                horizontalPadding: 9,
                                fontSize: 11,
                                palette: palette,
                                disabled: viewModel.isMutatingSubShare
                            ) {
                                Task { _ = await viewModel.respondSubShareRequest(requestId: req.requestId, mode: .nodesOnly) }
                            }

                            CraftBorderedButton(
                                title: localeStore.ui("subs.share_mode_full"),
                                height: 26,
                                horizontalPadding: 9,
                                palette: palette,
                                disabled: viewModel.isMutatingSubShare
                            ) {
                                Task { _ = await viewModel.respondSubShareRequest(requestId: req.requestId, mode: .full) }
                            }

                            CraftBorderedButton(
                                title: localeStore.ui("devices.reject"),
                                height: 26,
                                horizontalPadding: 9,
                                palette: palette,
                                disabled: viewModel.isMutatingSubShare
                            ) {
                                Task { _ = await viewModel.respondSubShareRequest(requestId: req.requestId, mode: .reject) }
                            }
                            Spacer()
                        }
                    }
                    .padding(.horizontal, 14)
                    .padding(.vertical, 10)
                }
            }
            .craftElevatedCard(palette: palette, cornerRadius: 10)
        })
    }

    private var activeGrantsBlock: AnyView {
        AnyView(VStack(alignment: .leading, spacing: 8) {
            Text(localeStore.ui("subs.share_grants_section"))
                .font(.system(size: 11.5, weight: .semibold))
                .foregroundStyle(palette.textSecondary)

            VStack(spacing: 0) {
                ForEach(Array(viewModel.activeSubShareGrants.enumerated()), id: \.element.id) { idx, grant in
                    if idx > 0 {
                        Rectangle().fill(palette.hairline).frame(height: 0.5)
                    }
                    HStack(spacing: 10) {
                        VStack(alignment: .leading, spacing: 2) {
                            HStack(spacing: 6) {
                                Text(grant.group)
                                    .font(.system(size: 12.5, weight: .semibold))
                                    .foregroundStyle(palette.textPrimary)
                                    .lineLimit(1)
                                Text(localeStore.ui(grant.mode == .full ? "subs.share_badge_full" : "subs.share_badge_nodes_only"))
                                    .font(.system(size: 10, weight: .medium))
                                    .foregroundStyle(palette.accent)
                                    .padding(.horizontal, 6)
                                    .frame(height: 17)
                                    .background(palette.badgeFill, in: Capsule())
                            }
                            Text(
                                "\(peerDisplayName(for: grant.peerId)) · "
                                + localeStore.ui("subs.node_count", params: ["count": "\(grant.deliveredNodeCount)"])
                            )
                            .font(.system(size: 11))
                            .foregroundStyle(palette.textTertiary)
                            .lineLimit(1)
                        }
                        Spacer(minLength: 8)
                        CraftBorderedButton(
                            title: localeStore.ui("subs.share_revoke_btn"),
                            destructive: true,
                            height: 26,
                            horizontalPadding: 9,
                            palette: palette,
                            disabled: viewModel.isMutatingSubShare
                        ) {
                            Task { _ = await viewModel.revokeSubShareGrant(grantId: grant.grantId) }
                        }
                    }
                    .padding(.horizontal, 14)
                    .padding(.vertical, 10)
                }
            }
            .craftElevatedCard(palette: palette, cornerRadius: 10)
        })
    }

    private func peerDisplayName(for peerId: String) -> String {
        if let tp = viewModel.trustedPeers.first(where: { $0.peerId == peerId }) {
            return tp.deviceName
        }
        if let mp = viewModel.meshPeers.first(where: { $0.id == peerId }) {
            return mp.identity.hostname
        }
        return peerId
    }
}
