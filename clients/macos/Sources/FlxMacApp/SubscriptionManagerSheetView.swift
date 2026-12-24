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
        let header = flxSp2(8, p.u(localeStore, _Uk.subs_manager_title, _fs(30, 2, 21)).flxTrack(-0.2), p.ub(localeStore, _Uk.action_add, "plus", _bf(26, 10, 24, false, false)) {
                dismiss(); viewModel.lastAddError = nil; viewModel.isAddSheetPresented = true
            })
        let scrollBody = flxScroll(.vertical, indicators: false, flxV3(14, subscriptionsSection(p), maintenanceSection(p), SubscriptionShareSectionView(viewModel: viewModel, palette: p, localeStore: localeStore))).flxFlexFrame(maxHeight: 420)
        let footer = flxH2(8, flxSpacer(), AnyView(p.upb(localeStore, _Uk.subs_close, nil, _bf(30, 16, 25, false, false)) { dismiss() }.keyboardShortcut(.cancelAction)))
        return flxV3(14, header, scrollBody, footer)
            .flxPad(20).flxFrame(width: 484).flxFillBg(p.stage)
            .flxOnAppearTask {
                    await viewModel.refreshSubscriptionsList()
                    await viewModel.fetchPeerSubscriptionSummaries()
                }
    }

    @inline(never)
    private func subscriptionsSection(_ p: FlxCraftPalette) -> AnyView {
        let listCard: AnyView = viewModel.subscriptions.isEmpty
            ? p.u(localeStore, _Uk.subs_empty, _fs(24, 0, 22)).flxFillWLead().flxPad(14).craftElevatedCard(palette: p, cornerRadius: 10)
            : flxVC(0, viewModel.subscriptions.enumerated().flatMap { idx, sub -> [AnyView] in
                idx > 0 ? [p.div(), subscriptionRow(sub, p)] : [subscriptionRow(sub, p)]
            }).craftElevatedCard(palette: p, cornerRadius: 10)
        return flxV2(8, p.u(localeStore, _Uk.subs_list_section, _fs(23, 2, 22)), listCard)
    }

    @inline(never)
    private func subscriptionRow(_ sub: SubscriptionMetaView, _ p: FlxCraftPalette) -> AnyView {
        var rows: [AnyView] = [flxH5(8, flxV2(2, flxH2(6, p.t(sub.group, _fs(26, 2, 21, 1)), p.m(localeStore.ui(_Uk.subs_node_count, "count", "\(sub.nodeCount)"), _fs(21, 0, 22))
                        .flxPadH(6).flxFrame(height: 18).craftCapsuleBg(p.badgeFill).ltrTechnicalField()), p.m(sub.urlHost, _fs(22, 0, 23, 5))), flxSpacer(8), p.b("编辑", "pencil", _bf(26, 8, 22, false, false)) {
                dismiss(); viewModel.openSubEditModal(editing: sub)
            }, p.ubt(localeStore, _Uk.subs_refresh_one, "arrow.triangle.2.circlepath", _bf(26, 8, 24, false, viewModel.isRefreshingSubscriptions || viewModel.isMutatingSubscription)) { await viewModel.refreshSingleSubscription(group: sub.group) }, p.ub(localeStore, "subs.delete", "trash", _bf(26, 8, 24, true, viewModel.isMutatingSubscription)) {
                if CraftConfirmDialog.confirmDestructive(
                    title: localeStore.ui(_Uk.subs_delete_confirm_title),
                    message: localeStore.ui(_Uk.subs_delete_confirm_body, "group", sub.group, "count", "\(sub.nodeCount)"),
                    confirmTitle: localeStore.ui("subs.delete"), cancelTitle: localeStore.ui(_Uk.add_cancel)
                ) { flxTask { _ = await viewModel.removeSubscription(group: sub.group, removeNodes: true) } }
            })]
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
            if let quota = sub.formattedQuota { meta.append(p.m(quota, _fs(22, 0, 22, 4))) }
            meta.append(flxSpacer(4))
            if let exp = sub.formattedExpiryDate { meta.append(p.m(localeStore.ui(_Uk.subs_expires, "date", exp), _fs(22, 0, 23, 4))) }
            qItems.append(flxHL(8, meta))
            rows.append(flxVL(5, qItems))
        }
        return flxVL(7, rows).flxPad(14, 11)
    }

    @inline(never)
    private func maintenanceSection(_ p: FlxCraftPalette) -> AnyView {
        let manualCount = viewModel.manualUserNodes.count
        let timeoutCount = viewModel.timedOutUserNodes.count
        func row(_ titleKey: String, count: Int, btnKey: String, img: String, destructive: Bool, disabled: Bool, onTap: @escaping () -> Void) -> AnyView {
            flxSp2(10, flxV2(2, p.u(localeStore, titleKey, _fs(25, 1, 21)), p.m(localeStore.ui(_Uk.subs_node_count, "count", "\(count)"), _fs(22, 0, 23, 4))), CraftBorderedButton(title: localeStore.ui(btnKey), systemImage: img, destructive: destructive, height: 26, horizontalPadding: 10, palette: p, disabled: disabled, action: onTap)).flxPad(14, 10)
        }
        return flxV2(8, p.u(localeStore, _Uk.subs_maintenance_section, _fs(23, 2, 22)), flxVC3(0, row("subs.clear_manual", count: manualCount, btnKey: "subs.clear_short", img: "trash", destructive: true, disabled: manualCount == 0 || viewModel.isMutatingSubscription) {
                    if CraftConfirmDialog.confirmDestructive(
                        title: localeStore.ui(_Uk.subs_clear_manual_confirm_title),
                        message: localeStore.ui(_Uk.subs_clear_manual_confirm_body, "count", "\(manualCount)"),
                        confirmTitle: localeStore.ui(_Uk.subs_clear_manual), cancelTitle: localeStore.ui(_Uk.add_cancel)
                    ) { flxTask { _ = await viewModel.removeSubscription(group: "", removeNodes: true) } }
                }, p.div(), row("subs.clean_timeout", count: timeoutCount, btnKey: "subs.clean_short", img: "bolt.slash", destructive: timeoutCount > 0, disabled: timeoutCount == 0 || viewModel.isMutatingSubscription) {
                    flxTask { _ = await viewModel.cleanTimedOutNodes() }
                }).craftElevatedCard(palette: p, cornerRadius: 10))
    }
}
