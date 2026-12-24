// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Wave 31B modal to create a new hard-isolated sovereign circle (e.g., Family / Work Team).
struct NewCircleSheetView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore
    @State private var circleName: String = ""

    private var palette: FlxCraftPalette { FlxCraftPalette.resolve(themeController.resolvedTheme) }

    var body: AnyView {
        let p = palette
        return AnyView(flxV5(14, flxSp2(8, p.u(localeStore, _Uk.w31_new_circle, _fs(34, 2, 21)).flxTrack(-0.25), _flxPlainBtn(p.ic("xmark", _fs(23, 2, 22)).flxFrame(width: 26, height: 26).flxBg(p, 9, 7)) {
                    viewModel.wave3031.isNewCircleSheetPresented = false
                }), flxTextField(localeStore.ui(_Uk.w31_circle_name_placeholder), text: $circleName, size: 13, color: p.textPrimary)
                .flxPad(10, 8).flxBox(p, 9, 5, 8), flxHList(alignment: .top, spacing: 7, [
                p.ic("lock.shield", _fs(24, 1, 28)).flxPad(.top, 1),
                p.u(localeStore, _Uk.w31_circle_isolation_hint, _fs(23, 0, 22, 2))
            ]).flxPad(10).flxBox(p, 9, 6, 8), p.div(), flxH3(8, flxSpacer(), p.ub(localeStore, _Uk.add_cancel, nil, _bf(30, 12, 24, false, false)) {
                    viewModel.wave3031.isNewCircleSheetPresented = false
                }, p.upbt(localeStore, _Uk.w31_save, nil, _bf(30, 14, 24, false, _flxTrim(circleName).isEmpty || viewModel.wave3031.isMutatingCircle)) { _ = await viewModel.createCircle(displayName: circleName) })).flxPad(20).flxFrame(width: 400).flxFillBg(p.cardSurface).preferredColorScheme(themeController.preference.preferredColorScheme))
    }
}

/// Static zero-struct `AnyView` helpers for Wave 31B multi-circle hard isolation & per-circle VPN Share.
enum Wave31CircleViews {
    @MainActor @inline(never)
    static func circleHeaderBar(viewModel: AppViewModel, palette: FlxCraftPalette, localeStore: GlobalLocaleStore) -> AnyView {
        guard viewModel.wave3031.circles.count > 1 else { return AnyView(EmptyView()) }
        return flxH2(6, palette.ic("lock.shield", _fs(22, 0, 23)), palette.u(localeStore, _Uk.w31_circle_isolation_hint, _fs(23, 0, 22, 2))).flxPadH(2)
    }

    @MainActor @inline(never)
    static func circleVpnShareCard(viewModel: AppViewModel, palette: FlxCraftPalette, localeStore: GlobalLocaleStore) -> AnyView {
        guard let circle = viewModel.activeSelectedCircle else { return AnyView(EmptyView()) }
        let isOn = circle.isVpnShareEnabled
        let groups = viewModel.wave3031.outboundGroups
        let boundLabel = groups.first { $0.groupId == circle.vpnShareTargetGroupId }?.name ?? localeStore.ui(_Uk.w31_default_shared_group)
        var rows: [AnyView] = [
            flxH3(12, flxV2(2, palette.u(localeStore, _Uk.w31_vpn_share_title, _fs(26, 1, 21)), palette.u(localeStore, _Uk.w31_vpn_share_safe_hint, _fs(22, 0, 22, 2))), flxSpacer(8), CraftToggleSwitch(isOn: isOn, activeColor: palette.accent, palette: palette, disabled: viewModel.wave3031.isMutatingCircle) { next in
                    flxTask { _ = await viewModel.setCircleVpnShare(circleId: circle.circleId, mode: next ? .exitOnly : .disabled, targetGroupId: circle.vpnShareTargetGroupId) }
                })
        ]
        if isOn {
            rows.append(palette.div())
            let shareModes = VpnShareMode.activeModes
            let curShare: VpnShareMode = circle.vpnShareMode == .fullSubSync ? .fullSubSync : .exitOnly
            rows.append(flxSegmented(labels: shareModes.map { localeStore.ui("w31.vpn_share_mode.\($0.rawValue)") }, selected: shareModes.firstIndex(of: curShare) ?? 0, palette: palette, compact: true, equalWidth: true) { idx in
                flxTask { _ = await viewModel.setCircleVpnShare(circleId: circle.circleId, mode: shareModes[idx], targetGroupId: circle.vpnShareTargetGroupId) }
            })
            if !groups.isEmpty {
                let gItems: [FlxMenuItem] = groups.map { grp in
                    .item(grp.name, icon: grp.groupId == circle.vpnShareTargetGroupId ? "checkmark" : nil) {
                        flxTask { _ = await viewModel.setCircleVpnShare(circleId: circle.circleId, mode: circle.vpnShareMode, targetGroupId: grp.groupId) }
                    }
                }
                let menuBtn = flxMenu(gItems, label: flxH2(6, palette.t(boundLabel, _fs(24, 1, 21, 1)), palette.ic("chevron.up.chevron.down", _fs(19, 1, 22))).flxPadH(9).flxFrame(height: 26)
                .flxBox(palette, 9, 5, 7), fixed: true)
                rows.append(flxSp2(8, palette.u(localeStore, _Uk.w31_vpn_share_group, _fs(24, 1, 22)), menuBtn))
            }
            let circleName = circle.isPersonal ? localeStore.ui(_Uk.w31_circle_personal) : circle.displayName
            rows.append(flxH2(6, palette.dot(28, 5.5), palette.t(localeStore.ui(_Uk.w31_vpn_share_active_status, "name", circleName), _fs(23, 0, 22, 2))))
        }
        return flxVL(10, rows).flxCard(palette, 16, 16)
    }
}
