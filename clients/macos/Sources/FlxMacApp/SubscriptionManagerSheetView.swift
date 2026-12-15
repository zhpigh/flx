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
                Text(localeStore.ui("subs.manager_title"))
                    .font(.system(size: 15, weight: .semibold))
                    .tracking(-0.2)
                    .foregroundStyle(palette.textPrimary)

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
            Text(localeStore.ui("subs.list_section"))
                .font(.system(size: 11.5, weight: .semibold))
                .foregroundStyle(palette.textSecondary)

            if viewModel.subscriptions.isEmpty {
                Text(localeStore.ui("subs.empty"))
                    .font(.system(size: 12))
                    .foregroundStyle(palette.textSecondary)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(14)
                    .craftElevatedCard(palette: palette, cornerRadius: 10)
            } else {
                VStack(spacing: 0) {
                    ForEach(Array(viewModel.subscriptions.enumerated()), id: \.element.id) { idx, sub in
                        if idx > 0 {
                            Rectangle()
                                .fill(palette.hairline)
                                .frame(height: 0.5)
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
                        Text(sub.group)
                            .font(.system(size: 13, weight: .semibold))
                            .foregroundStyle(palette.textPrimary)
                            .lineLimit(1)

                        Text(localeStore.ui("subs.node_count", params: ["count": "\(sub.nodeCount)"]))
                            .font(.system(size: 10.5, design: .monospaced))
                            .foregroundStyle(palette.textSecondary)
                            .padding(.horizontal, 6)
                            .frame(height: 18)
                            .background(palette.badgeFill, in: Capsule())
                            .ltrTechnicalField()
                    }

                    Text(sub.urlHost)
                        .font(.system(size: 11, design: .monospaced))
                        .foregroundStyle(palette.textTertiary)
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
                            Text(quota)
                                .font(.system(size: 11, design: .monospaced))
                                .foregroundStyle(palette.textSecondary)
                                .ltrTechnicalField()
                        }
                        Spacer(minLength: 4)
                        if let exp = sub.formattedExpiryDate {
                            Text(localeStore.ui("subs.expires", params: ["date": exp]))
                                .font(.system(size: 11, design: .monospaced))
                                .foregroundStyle(palette.textTertiary)
                                .ltrTechnicalField()
                        }
                    }
                }
            }
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 11))
    }

    private var maintenanceSection: AnyView {
        let manualCount = viewModel.manualUserNodes.count
        let timeoutCount = viewModel.timedOutUserNodes.count

        return AnyView(VStack(alignment: .leading, spacing: 8) {
            Text(localeStore.ui("subs.maintenance_section"))
                .font(.system(size: 11.5, weight: .semibold))
                .foregroundStyle(palette.textSecondary)

            VStack(spacing: 0) {
                HStack(spacing: 10) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(localeStore.ui("subs.clear_manual"))
                            .font(.system(size: 12.5, weight: .medium))
                            .foregroundStyle(palette.textPrimary)
                        Text(localeStore.ui("subs.node_count", params: ["count": "\(manualCount)"]))
                            .font(.system(size: 11, design: .monospaced))
                            .foregroundStyle(palette.textTertiary)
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
                .padding(.horizontal, 14)
                .padding(.vertical, 10)

                Rectangle()
                    .fill(palette.hairline)
                    .frame(height: 0.5)

                HStack(spacing: 10) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(localeStore.ui("subs.clean_timeout"))
                            .font(.system(size: 12.5, weight: .medium))
                            .foregroundStyle(palette.textPrimary)
                        Text(localeStore.ui("subs.node_count", params: ["count": "\(timeoutCount)"]))
                            .font(.system(size: 11, design: .monospaced))
                            .foregroundStyle(palette.textTertiary)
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
                .padding(.horizontal, 14)
                .padding(.vertical, 10)
            }
            .craftElevatedCard(palette: palette, cornerRadius: 10)
        })
    }
}
