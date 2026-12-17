// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Native macOS `.sheet` for complete subscription management & invalid/manual node cleanup.
struct SubscriptionManagerSheetView: View {
    @Environment(\.dismiss) private var dismiss
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore

    private var palette: FlxCraftPalette { FlxCraftPalette.resolve(themeController.resolvedTheme) }

    var body: AnyView {
        let p = palette
        let header = flxHList(spacing: 8, [
            flxText(localeStore.ui("subs.manager_title"), 15, .semibold, p.textPrimary).flxTrack(-0.2),
            flxSpacer(),
            CraftBorderedButton(title: localeStore.ui("action.add"), systemImage: "plus", height: 26, horizontalPadding: 10, palette: p) {
                dismiss(); viewModel.lastAddError = nil; viewModel.isAddSheetPresented = true
            }
        ])
        let scrollBody = flxScroll(.vertical, indicators: false, flxVList(alignment: .leading, spacing: 14, [
            subscriptionsSection(p),
            maintenanceSection(p),
            SubscriptionShareSectionView(viewModel: viewModel, palette: p, localeStore: localeStore)
        ])).flxFlexFrame(maxHeight: 420)
        let footer = flxHList(spacing: 8, [
            flxSpacer(),
            AnyView(CraftPrimaryButton(title: localeStore.ui("subs.close"), height: 30, horizontalPadding: 16, fontSize: 12.5, palette: p) { dismiss() }.keyboardShortcut(.cancelAction))
        ])
        return flxVList(alignment: .leading, spacing: 14, [header, scrollBody, footer])
            .flxPad(20).flxFrame(width: 484).flxFillBg(p.stage)
            .flxOnAppear {
                flxTask {
                    await viewModel.refreshSubscriptionsList()
                    await viewModel.fetchPeerSubscriptionSummaries()
                }
            }
    }

    @inline(never)
    private func subscriptionsSection(_ p: FlxCraftPalette) -> AnyView {
        let listCard: AnyView = viewModel.subscriptions.isEmpty
            ? flxText(localeStore.ui("subs.empty"), 12, .regular, p.textSecondary).flxFlexFrame(maxWidth: .infinity, alignment: .leading).flxPad(14).craftElevatedCard(palette: p, cornerRadius: 10)
            : flxVList(spacing: 0, viewModel.subscriptions.enumerated().flatMap { idx, sub -> [AnyView] in
                idx > 0 ? [flxDivider(p.hairline), subscriptionRow(sub, p)] : [subscriptionRow(sub, p)]
            }).craftElevatedCard(palette: p, cornerRadius: 10)
        return flxVList(alignment: .leading, spacing: 8, [
            flxText(localeStore.ui("subs.list_section"), 11.5, .semibold, p.textSecondary), listCard
        ])
    }

    @inline(never)
    private func subscriptionRow(_ sub: SubscriptionMetaView, _ p: FlxCraftPalette) -> AnyView {
        var rows: [AnyView] = [flxHList(alignment: .center, spacing: 8, [
            flxVList(alignment: .leading, spacing: 2, [
                flxHList(spacing: 6, [
                    flxText(sub.group, 13, .semibold, p.textPrimary).flxLineLimit(1),
                    flxText(localeStore.ui("subs.node_count", params: ["count": "\(sub.nodeCount)"]), 10.5, .regular, p.textSecondary, .monospaced)
                        .flxPad(.horizontal, 6).flxFrame(height: 18).craftCapsuleBg(p.badgeFill).ltrTechnicalField()
                ]),
                flxText(sub.urlHost, 11, .regular, p.textTertiary, .monospaced).flxLineLimit(1).ltrTechnicalField()
            ]),
            flxSpacer(8),
            CraftBorderedButton(title: localeStore.ui("subs.refresh_one"), systemImage: "arrow.triangle.2.circlepath", height: 26, horizontalPadding: 8, palette: p, disabled: viewModel.isRefreshingSubscriptions || viewModel.isMutatingSubscription) {
                flxTask { await viewModel.refreshSingleSubscription(group: sub.group) }
            },
            CraftBorderedButton(title: localeStore.ui("subs.delete"), systemImage: "trash", destructive: true, height: 26, horizontalPadding: 8, palette: p, disabled: viewModel.isMutatingSubscription) {
                if CraftConfirmDialog.confirmDestructive(
                    title: localeStore.ui("subs.delete_confirm_title"),
                    message: localeStore.ui("subs.delete_confirm_body", params: ["group": sub.group, "count": "\(sub.nodeCount)"]),
                    confirmTitle: localeStore.ui("subs.delete"), cancelTitle: localeStore.ui("add.cancel")
                ) { flxTask { _ = await viewModel.removeSubscription(group: sub.group, removeNodes: true) } }
            }
        ])]
        if sub.formattedQuota != nil || sub.formattedExpiryDate != nil {
            var qItems: [AnyView] = []
            if let ratio = sub.usageRatio {
                qItems.append(AnyView(GeometryReader { geo in
                    flxZList(alignment: .leading, [
                        AnyView(Capsule().fill(p.chipInactiveFill)),
                        AnyView(Capsule().fill(ratio >= 0.85 ? p.statusAmber : p.accent).frame(width: max(4, geo.size.width * CGFloat(ratio))))
                    ])
                }).flxFrame(height: 4))
            }
            var meta: [AnyView] = []
            if let quota = sub.formattedQuota { meta.append(flxText(quota, 11, .regular, p.textSecondary, .monospaced).ltrTechnicalField()) }
            meta.append(flxSpacer(4))
            if let exp = sub.formattedExpiryDate { meta.append(flxText(localeStore.ui("subs.expires", params: ["date": exp]), 11, .regular, p.textTertiary, .monospaced).ltrTechnicalField()) }
            qItems.append(flxHList(spacing: 8, meta))
            rows.append(flxVList(alignment: .leading, spacing: 5, qItems))
        }
        return flxVList(alignment: .leading, spacing: 7, rows).flxPad(flxEdge(14, 11))
    }

    @inline(never)
    private func maintenanceSection(_ p: FlxCraftPalette) -> AnyView {
        let manualCount = viewModel.manualUserNodes.count
        let timeoutCount = viewModel.timedOutUserNodes.count
        func row(_ titleKey: String, count: Int, btnKey: String, img: String, destructive: Bool, disabled: Bool, onTap: @escaping () -> Void) -> AnyView {
            flxHList(spacing: 10, [
                flxVList(alignment: .leading, spacing: 2, [
                    flxText(localeStore.ui(titleKey), 12.5, .medium, p.textPrimary),
                    flxText(localeStore.ui("subs.node_count", params: ["count": "\(count)"]), 11, .regular, p.textTertiary, .monospaced).ltrTechnicalField()
                ]),
                flxSpacer(),
                CraftBorderedButton(title: localeStore.ui(btnKey), systemImage: img, destructive: destructive, height: 26, horizontalPadding: 10, palette: p, disabled: disabled, action: onTap)
            ]).flxPad(flxEdge(14, 10))
        }
        return flxVList(alignment: .leading, spacing: 8, [
            flxText(localeStore.ui("subs.maintenance_section"), 11.5, .semibold, p.textSecondary),
            flxVList(spacing: 0, [
                row("subs.clear_manual", count: manualCount, btnKey: "subs.clear_short", img: "trash", destructive: true, disabled: manualCount == 0 || viewModel.isMutatingSubscription) {
                    if CraftConfirmDialog.confirmDestructive(
                        title: localeStore.ui("subs.clear_manual_confirm_title"),
                        message: localeStore.ui("subs.clear_manual_confirm_body", params: ["count": "\(manualCount)"]),
                        confirmTitle: localeStore.ui("subs.clear_manual"), cancelTitle: localeStore.ui("add.cancel")
                    ) { flxTask { _ = await viewModel.removeSubscription(group: "", removeNodes: true) } }
                },
                flxDivider(p.hairline),
                row("subs.clean_timeout", count: timeoutCount, btnKey: "subs.clean_short", img: "bolt.slash", destructive: timeoutCount > 0, disabled: timeoutCount == 0 || viewModel.isMutatingSubscription) {
                    flxTask { _ = await viewModel.cleanTimedOutNodes() }
                }
            ]).craftElevatedCard(palette: p, cornerRadius: 10)
        ])
    }
}
