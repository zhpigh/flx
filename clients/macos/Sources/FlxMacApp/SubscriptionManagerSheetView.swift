// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Native macOS `.sheet` for complete subscription management & invalid/manual node cleanup:
/// - Lists every saved subscription with used/total traffic quota bar, expiry date, individual
///   refresh (`sub.refresh`), and confirmed delete (`sub.remove`)
/// - Maintenance actions: "Clear Manual Nodes" (`sub.remove` `group: ""`) & "Clean Timed-Out Nodes"
struct SubscriptionManagerSheetView: View {
    @Environment(\.dismiss) private var dismiss
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore

    private var palette: FlxCraftPalette {
        FlxCraftPalette.resolve(themeController.resolvedTheme)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                flxText(localeStore.ui("subs.manager_title"), 15, .semibold, palette.textPrimary)
                    .tracking(-0.2)

                Spacer()

                CraftBorderedButton(
                    title: localeStore.ui("action.add"),
                    systemImage: "plus",
                    height: 26,
                    horizontalPadding: 10,
                    palette: palette
                ) {
                    dismiss()
                    viewModel.lastAddError = nil
                    viewModel.isAddSheetPresented = true
                }
            }

            ScrollView(.vertical, showsIndicators: false) {
                VStack(alignment: .leading, spacing: 14) {
                    subscriptionsSection
                    maintenanceSection
                    SubscriptionShareSectionView(
                        viewModel: viewModel,
                        palette: palette,
                        localeStore: localeStore
                    )
                }
            }
            .frame(maxHeight: 420)

            HStack {
                Spacer()
                CraftPrimaryButton(
                    title: localeStore.ui("subs.close"),
                    height: 30,
                    horizontalPadding: 16,
                    fontSize: 12.5,
                    palette: palette
                ) {
                    dismiss()
                }
                .keyboardShortcut(.cancelAction)
            }
        }
        .padding(20)
        .frame(width: 484)
        .background(palette.stage)
        .onAppear {
            Task {
                await viewModel.refreshSubscriptionsList()
                await viewModel.fetchPeerSubscriptionSummaries()
            }
        }
    }

    private var subscriptionsSection: AnyView {
        AnyView(VStack(alignment: .leading, spacing: 8) {
            flxText(localeStore.ui("subs.list_section"), 11.5, .semibold, palette.textSecondary)

            if viewModel.subscriptions.isEmpty {
                flxText(localeStore.ui("subs.empty"), 12, .regular, palette.textSecondary)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(14)
                    .craftElevatedCard(palette: palette, cornerRadius: 10)
            } else {
                VStack(spacing: 0) {
                    ForEach(Array(viewModel.subscriptions.enumerated()), id: \.element.id) { idx, sub in
                        if idx > 0 {
                            flxDivider(palette.hairline)
                        }
                        subscriptionRow(sub)
                    }
                }
                .craftElevatedCard(palette: palette, cornerRadius: 10)
            }
        })
    }

    private func subscriptionRow(_ sub: SubscriptionMetaView) -> AnyView {
        AnyView(VStack(alignment: .leading, spacing: 7) {
            HStack(alignment: .center, spacing: 8) {
                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 6) {
                        flxText(sub.group, 13, .semibold, palette.textPrimary)
                            .lineLimit(1)

                        flxText(localeStore.ui("subs.node_count", params: ["count": "\(sub.nodeCount)"]), 10.5, .regular, palette.textSecondary, .monospaced)
                            .padding(.horizontal, 6)
                            .frame(height: 18)
                            .craftCapsuleBg(palette.badgeFill)
                            .ltrTechnicalField()
                    }

                    flxText(sub.urlHost, 11, .regular, palette.textTertiary, .monospaced)
                        .lineLimit(1)
                        .ltrTechnicalField()
                }

                Spacer(minLength: 8)

                CraftBorderedButton(
                    title: localeStore.ui("subs.refresh_one"),
                    systemImage: "arrow.triangle.2.circlepath",
                    height: 26,
                    horizontalPadding: 8,
                    palette: palette,
                    disabled: viewModel.isRefreshingSubscriptions || viewModel.isMutatingSubscription
                ) {
                    Task { await viewModel.refreshSingleSubscription(group: sub.group) }
                }

                CraftBorderedButton(
                    title: localeStore.ui("subs.delete"),
                    systemImage: "trash",
                    destructive: true,
                    height: 26,
                    horizontalPadding: 8,
                    palette: palette,
                    disabled: viewModel.isMutatingSubscription
                ) {
                    let ok = CraftConfirmDialog.confirmDestructive(
                        title: localeStore.ui("subs.delete_confirm_title"),
                        message: localeStore.ui("subs.delete_confirm_body", params: ["group": sub.group, "count": "\(sub.nodeCount)"]),
                        confirmTitle: localeStore.ui("subs.delete"),
                        cancelTitle: localeStore.ui("add.cancel")
                    )
                    if ok {
                        Task { _ = await viewModel.removeSubscription(group: sub.group, removeNodes: true) }
                    }
                }
            }

            if sub.formattedQuota != nil || sub.formattedExpiryDate != nil {
                VStack(alignment: .leading, spacing: 5) {
                    if let ratio = sub.usageRatio {
                        GeometryReader { geo in
                            ZStack(alignment: .leading) {
                                Capsule()
                                    .fill(palette.chipInactiveFill)
                                Capsule()
                                    .fill(ratio >= 0.85 ? palette.statusAmber : palette.accent)
                                    .frame(width: max(4, geo.size.width * CGFloat(ratio)))
                            }
                        }
                        .frame(height: 4)
                    }

                    HStack(spacing: 8) {
                        if let quota = sub.formattedQuota {
                            flxText(quota, 11, .regular, palette.textSecondary, .monospaced)
                                .ltrTechnicalField()
                        }
                        Spacer(minLength: 4)
                        if let exp = sub.formattedExpiryDate {
                            flxText(localeStore.ui("subs.expires", params: ["date": exp]), 11, .regular, palette.textTertiary, .monospaced)
                                .ltrTechnicalField()
                        }
                    }
                }
            }
        }
        .padding(flxEdge(14, 11)))
    }

    private var maintenanceSection: AnyView {
        let manualCount = viewModel.manualUserNodes.count
        let timeoutCount = viewModel.timedOutUserNodes.count

        return AnyView(VStack(alignment: .leading, spacing: 8) {
            flxText(localeStore.ui("subs.maintenance_section"), 11.5, .semibold, palette.textSecondary)

            VStack(spacing: 0) {
                HStack(spacing: 10) {
                    VStack(alignment: .leading, spacing: 2) {
                        flxText(localeStore.ui("subs.clear_manual"), 12.5, .medium, palette.textPrimary)
                        flxText(localeStore.ui("subs.node_count", params: ["count": "\(manualCount)"]), 11, .regular, palette.textTertiary, .monospaced)
                            .ltrTechnicalField()
                    }
                    Spacer()
                    CraftBorderedButton(
                        title: localeStore.ui("subs.clear_short"),
                        systemImage: "trash",
                        destructive: true,
                        height: 26,
                        horizontalPadding: 10,
                        palette: palette,
                        disabled: manualCount == 0 || viewModel.isMutatingSubscription
                    ) {
                        let ok = CraftConfirmDialog.confirmDestructive(
                            title: localeStore.ui("subs.clear_manual_confirm_title"),
                            message: localeStore.ui("subs.clear_manual_confirm_body", params: ["count": "\(manualCount)"]),
                            confirmTitle: localeStore.ui("subs.clear_manual"),
                            cancelTitle: localeStore.ui("add.cancel")
                        )
                        if ok {
                            Task { _ = await viewModel.removeSubscription(group: "", removeNodes: true) }
                        }
                    }
                }
                .padding(flxEdge(14, 10))

                flxDivider(palette.hairline)

                HStack(spacing: 10) {
                    VStack(alignment: .leading, spacing: 2) {
                        flxText(localeStore.ui("subs.clean_timeout"), 12.5, .medium, palette.textPrimary)
                        flxText(localeStore.ui("subs.node_count", params: ["count": "\(timeoutCount)"]), 11, .regular, palette.textTertiary, .monospaced)
                            .ltrTechnicalField()
                    }
                    Spacer()
                    CraftBorderedButton(
                        title: localeStore.ui("subs.clean_short"),
                        systemImage: "bolt.slash",
                        destructive: timeoutCount > 0,
                        height: 26,
                        horizontalPadding: 10,
                        palette: palette,
                        disabled: timeoutCount == 0 || viewModel.isMutatingSubscription
                    ) {
                        Task { _ = await viewModel.cleanTimedOutNodes() }
                    }
                }
                .padding(flxEdge(14, 10))
            }
            .craftElevatedCard(palette: palette, cornerRadius: 10)
        })
    }
}
