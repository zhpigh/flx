// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Compact `AnyView`-based UI builders for Wave 44 `sovereign.permissions.v1`
/// (Strategy B pure monochrome, zero extra SwiftUI View metadata structs).
@MainActor
enum FlxPermissionsUI {
    @inline(never)
    static func settingsSection(viewModel: AppViewModel, localeStore: GlobalLocaleStore, palette: FlxCraftPalette) -> AnyView {
        let center = viewModel.permissionCenter
        let orderedKinds = center.orderedSystemPermissionKinds()
        var rows: [AnyView] = []
        for idx in 0..<orderedKinds.count {
            let kind = orderedKinds[idx]
            if idx > 0 { rows.append(palette.div().flxPadH(16)) }
            let status = center.status(for: kind)
            let ink = status == .enabled ? palette.textPrimary : (status == .notEnabled ? palette.textSecondary : palette.textTertiary)
            let capsule = flxH2(5, status == .enabled ? flxIcon("checkmark", 9.5, .semibold, ink) : CraftStatusDot(color: ink, size: 5.5), flxUi(localeStore, status.labelKey, 11, .medium, ink).flxLineLimit(1)).flxPadH(8).flxFrame(height: 22).craftCapsuleSurface(fill: palette.badgeFill, border: palette.badgeBorder, lineWidth: 0.5)
            var rItems: [AnyView] = [
                flxHList(alignment: .top, spacing: 8, [
                    palette.ic(kind.symbolName, _fs(27, 0, 22)).flxFrame(width: 18).flxPad(.top, 2),
                    flxV2(2, palette.u(localeStore, kind.titleKey, _fs(26, 1, 21, 1)), palette.u(localeStore, kind.descriptionKey, _fs(22, 0, 23, 2)))
                ]),
                flxSpacer(10), capsule
            ]
            if status != .enabled {
                rItems.append(palette.ub(localeStore, _Uk.perm_open_settings) {
                    _ = center.openSystemSettings(for: kind)
                })
            }
            rows.append(flxHL(12, rItems).flxPad(16, 11))
        }
        let headerLead: AnyView = viewModel.releaseScope == .v1
            ? palette.t("仅在使用对应功能时引导开启，启动时不打扰。", _fs(23, 0, 22, 2))
            : palette.u(localeStore, _Uk.perm_section_title, _fs(23, 1, 22)).flxPad(.leading, 4)
        let refreshBtn: AnyView = viewModel.releaseScope == .v1
            ? palette.b("刷新状态", "arrow.clockwise") { viewModel.refreshPermissions() }
            : palette.ub(localeStore, _Uk.perm_recheck, "arrow.clockwise") { viewModel.refreshPermissions() }
        return flxV2(10, flxSp2(8, headerLead, refreshBtn), flxVC(0, rows).flxCard(palette))
    }

    @inline(never)
    static func explanationBlock(kind: FlxPermissionKind, palette: FlxCraftPalette, localeStore: GlobalLocaleStore) -> AnyView {
        flxV2(10, palette.u(localeStore, kind.descriptionKey, _fs(25, 0, 21, 2)), flxHList(alignment: .top, spacing: 8, [
                palette.ic("lock.shield", _fs(24, 0, 22)).flxPad(.top, 1),
                palette.u(localeStore, kind.privacyKey, _fs(23, 0, 22, 2))
            ]).flxPad(12, 9).flxFillWLead()
            .flxBg(palette, 4, 8))
    }

    @inline(never)
    static func prePromptSheet(viewModel: AppViewModel, palette: FlxCraftPalette, localeStore: GlobalLocaleStore) -> AnyView {
        guard let kind = viewModel.permissionCenter.activePrePrompt else { return AnyView(EmptyView()) }
        let card = flxV4(14, flxH3(10, palette.ic(kind.symbolName, _fs(30, 1, 21)).flxFrame(width: 30, height: 30)
                    .flxBox(palette, 3, 5, 8), palette.u(localeStore, kind.titleKey, _fs(30, 2, 21)).flxTrack(-0.2), flxSpacer()), explanationBlock(kind: kind, palette: palette, localeStore: localeStore), palette.u(localeStore, _Uk.perm_preprompt_optional_note, _fs(22, 0, 23, 2)), flxH3(8, flxSpacer(), palette.ub(localeStore, _Uk.perm_preprompt_later, nil, _bf(30, 14, 24, false, false)) { viewModel.permissionCenter.dismissPrePrompt() }, palette.upb(localeStore, _Uk.perm_preprompt_confirm, nil, _bf(30, 14, 24, false, false)) { viewModel.permissionCenter.confirmPrePrompt() })).flxPad(20).flxFrame(width: 400).flxCard(palette)
        return flxZList(alignment: .center, [
            AnyView(Color.black.opacity(palette.isDark ? 0.55 : 0.22)).flxFill(),
            card
        ])
    }
}
