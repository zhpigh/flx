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
        return AnyView(flxVList(alignment: .leading, spacing: 14, [
            flxHList(spacing: 8, [
                flxText(localeStore.ui("w31.new_circle"), 17, .semibold, p.textPrimary).flxTrack(-0.25),
                flxSpacer(),
                _flxPlainBtn(flxIcon("xmark", 11.5, .semibold, p.textSecondary).flxFrame(width: 26, height: 26).craftBg(p.inputFill, radius: 7)) {
                    viewModel.wave3031.isNewCircleSheetPresented = false
                }
            ]),
            TextField(localeStore.ui("w31.circle_name_placeholder"), text: $circleName)
                .flxPlainTextField().flxSetFont(flxFont(13)).flxFg(p.textPrimary)
                .flxPad(flxEdge(10, 8)).craftBoxSurface(fill: p.inputFill, border: p.cardBorder, radius: 8),
            flxHList(alignment: .top, spacing: 7, [
                flxIcon("lock.shield", 12, .medium, p.statusGreen).flxPad(.top, 1),
                flxText(localeStore.ui("w31.circle_isolation_hint"), 11.5, .regular, p.textSecondary).flxFixed(horizontal: false, vertical: true)
            ]).flxPad(10).craftBoxSurface(fill: p.inputFill, border: p.hairline, radius: 8),
            flxDivider(p.hairline),
            flxHList(spacing: 8, [
                flxSpacer(),
                CraftBorderedButton(title: localeStore.ui("add.cancel"), height: 30, horizontalPadding: 12, palette: p) {
                    viewModel.wave3031.isNewCircleSheetPresented = false
                },
                CraftPrimaryButton(title: localeStore.ui("w31.save"), height: 30, horizontalPadding: 14, fontSize: 12, palette: p, disabled: circleName.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || viewModel.wave3031.isMutatingCircle) {
                    flxTask { _ = await viewModel.createCircle(displayName: circleName) }
                }
            ])
        ]).flxPad(20).flxFrame(width: 400).flxFillBg(p.cardSurface).preferredColorScheme(themeController.preference.preferredColorScheme))
    }
}

/// Static zero-struct `AnyView` helpers for Wave 31B multi-circle hard isolation & per-circle VPN Share.
enum Wave31CircleViews {
    @MainActor @inline(never)
    static func circleHeaderBar(viewModel: AppViewModel, palette: FlxCraftPalette, localeStore: GlobalLocaleStore) -> AnyView {
        guard viewModel.wave3031.circles.count > 1 else { return AnyView(EmptyView()) }
        return flxHList(spacing: 6, [
            flxIcon("lock.shield", 11, .regular, palette.textTertiary),
            flxText(localeStore.ui("w31.circle_isolation_hint"), 11.5, .regular, palette.textSecondary).flxFixed(horizontal: false, vertical: true)
        ]).flxPad(.horizontal, 2)
    }

    @MainActor @inline(never)
    static func circleVpnShareCard(viewModel: AppViewModel, palette: FlxCraftPalette, localeStore: GlobalLocaleStore) -> AnyView {
        guard let circle = viewModel.activeSelectedCircle else { return AnyView(EmptyView()) }
        let isOn = circle.isVpnShareEnabled
        let groups = viewModel.wave3031.outboundGroups
        let boundLabel = groups.first { $0.groupId == circle.vpnShareTargetGroupId }?.name ?? localeStore.ui("w31.default_shared_group")
        var rows: [AnyView] = [
            flxHList(alignment: .center, spacing: 12, [
                flxVList(alignment: .leading, spacing: 2, [
                    flxText(localeStore.ui("w31.vpn_share_title"), 13, .medium, palette.textPrimary),
                    flxText(localeStore.ui("w31.vpn_share_safe_hint"), 11, .regular, palette.textSecondary).flxFixed(horizontal: false, vertical: true)
                ]),
                flxSpacer(8),
                CraftToggleSwitch(isOn: isOn, activeColor: palette.accent, palette: palette, disabled: viewModel.wave3031.isMutatingCircle) { next in
                    flxTask { _ = await viewModel.setCircleVpnShare(circleId: circle.circleId, mode: next ? .exitOnly : .disabled, targetGroupId: circle.vpnShareTargetGroupId) }
                }
            ])
        ]
        if isOn {
            rows.append(flxDivider(palette.hairline))
            let shareModes = VpnShareMode.activeModes
            let curShare: VpnShareMode = circle.vpnShareMode == .fullSubSync ? .fullSubSync : .exitOnly
            rows.append(flxSegmented(labels: shareModes.map { localeStore.ui("w31.vpn_share_mode.\($0.rawValue)") }, selected: shareModes.firstIndex(of: curShare) ?? 0, palette: palette, compact: true, equalWidth: true) { idx in
                flxTask { _ = await viewModel.setCircleVpnShare(circleId: circle.circleId, mode: shareModes[idx], targetGroupId: circle.vpnShareTargetGroupId) }
            })
            if !groups.isEmpty {
                let menuBtn = flxHList(spacing: 6, [
                    flxText(boundLabel, 12, .medium, palette.textPrimary).flxLineLimit(1),
                    flxIcon("chevron.up.chevron.down", 9.5, .medium, palette.textSecondary)
                ]).flxPad(.horizontal, 9).flxFrame(height: 26)
                .craftBoxSurface(fill: palette.inputFill, border: palette.cardBorder, radius: 7, lineWidth: 0.5)
                .overlay {
                    Menu {
                        ForEach(groups) { grp in
                            Button { flxTask { _ = await viewModel.setCircleVpnShare(circleId: circle.circleId, mode: circle.vpnShareMode, targetGroupId: grp.groupId) } } label: {
                                if grp.groupId == circle.vpnShareTargetGroupId { Label(grp.name, systemImage: "checkmark") } else { Text(grp.name) }
                            }
                        }
                    } label: { Color.clear }.menuStyle(.borderlessButton).menuIndicator(.hidden).flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity)
                }.flxAny()
                rows.append(flxHList(spacing: 8, [flxText(localeStore.ui("w31.vpn_share_group"), 12, .medium, palette.textSecondary), flxSpacer(), menuBtn]))
            }
            let circleName = circle.isPersonal ? localeStore.ui("w31.circle_personal") : circle.displayName
            rows.append(flxHList(spacing: 6, [
                CraftStatusDot(color: palette.statusGreen, size: 5.5),
                flxText(localeStore.ui("w31.vpn_share_active_status", params: ["name": circleName]), 11.5, .regular, palette.textSecondary).flxFixed(horizontal: false, vertical: true)
            ]))
        }
        return flxVList(alignment: .leading, spacing: 10, rows).flxPad(16).craftElevatedCard(palette: palette, cornerRadius: 12)
    }
}
