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
            if idx > 0 { rows.append(flxDivider(palette.hairline).flxPad(.horizontal, 16)) }
            let status = center.status(for: kind)
            let ink = status == .enabled ? palette.textPrimary : (status == .notEnabled ? palette.textSecondary : palette.textTertiary)
            let capsule = flxHList(spacing: 5, [
                status == .enabled ? flxIcon("checkmark", 9.5, .semibold, ink) : CraftStatusDot(color: ink, size: 5.5),
                flxText(localeStore.ui(status.labelKey), 11, .medium, ink).flxLineLimit(1)
            ]).flxPad(.horizontal, 8).flxFrame(height: 22).craftCapsuleSurface(fill: palette.badgeFill, border: palette.badgeBorder, lineWidth: 0.5)
            var rItems: [AnyView] = [
                flxHList(alignment: .top, spacing: 8, [
                    flxIcon(kind.symbolName, 13.5, .regular, palette.textSecondary).flxFrame(width: 18).flxPad(.top, 2),
                    flxVList(alignment: .leading, spacing: 2, [
                        flxText(localeStore.ui(kind.titleKey), 13, .medium, palette.textPrimary).flxLineLimit(1),
                        flxText(localeStore.ui(kind.descriptionKey), 11, .regular, palette.textTertiary).flxFixed(horizontal: false, vertical: true)
                    ])
                ]),
                flxSpacer(10), capsule
            ]
            if status != .enabled {
                rItems.append(CraftBorderedButton(title: localeStore.ui("perm.open_settings"), height: 26, horizontalPadding: 10, palette: palette) {
                    _ = center.openSystemSettings(for: kind)
                })
            }
            rows.append(flxHList(alignment: .center, spacing: 12, rItems).flxPad(flxEdge(16, 11)))
        }
        return flxVList(alignment: .leading, spacing: 8, [
            flxHList(alignment: .center, spacing: 8, [
                flxText(localeStore.ui("perm.section_title"), 11.5, .medium, palette.textSecondary).flxPad(.leading, 4),
                flxSpacer(),
                CraftBorderedButton(title: localeStore.ui("perm.recheck"), systemImage: "arrow.clockwise", height: 24, horizontalPadding: 9, palette: palette) {
                    viewModel.refreshPermissions()
                }
            ]),
            flxVList(spacing: 0, rows).craftElevatedCard(palette: palette, cornerRadius: 12)
        ])
    }

    @inline(never)
    static func explanationBlock(kind: FlxPermissionKind, palette: FlxCraftPalette, localeStore: GlobalLocaleStore) -> AnyView {
        flxVList(alignment: .leading, spacing: 10, [
            flxText(localeStore.ui(kind.descriptionKey), 12.5, .regular, palette.textPrimary).flxFixed(horizontal: false, vertical: true),
            flxHList(alignment: .top, spacing: 8, [
                flxIcon("lock.shield", 12, .regular, palette.textSecondary).flxPad(.top, 1),
                flxText(localeStore.ui(kind.privacyKey), 11.5, .regular, palette.textSecondary).flxFixed(horizontal: false, vertical: true)
            ]).flxPad(flxEdge(12, 9)).flxFlexFrame(maxWidth: .infinity, alignment: .leading)
            .craftBoxSurface(fill: palette.cardSurface, border: palette.cardBorder, radius: 9, lineWidth: 0.5)
        ])
    }

    @inline(never)
    static func prePromptSheet(viewModel: AppViewModel, palette: FlxCraftPalette, localeStore: GlobalLocaleStore) -> AnyView {
        guard let kind = viewModel.permissionCenter.activePrePrompt else { return AnyView(EmptyView()) }
        let card = flxVList(alignment: .leading, spacing: 14, [
            flxHList(spacing: 10, [
                flxIcon(kind.symbolName, 15, .medium, palette.textPrimary).flxFrame(width: 30, height: 30)
                    .craftBoxSurface(fill: palette.cardSurface, border: palette.cardBorder, radius: 8, lineWidth: 0.5),
                flxText(localeStore.ui(kind.titleKey), 15, .semibold, palette.textPrimary).flxTrack(-0.2),
                flxSpacer()
            ]),
            explanationBlock(kind: kind, palette: palette, localeStore: localeStore),
            flxText(localeStore.ui("perm.preprompt.optional_note"), 11, .regular, palette.textTertiary).flxFixed(horizontal: false, vertical: true),
            flxHList(spacing: 8, [
                flxSpacer(),
                CraftBorderedButton(title: localeStore.ui("perm.preprompt.later"), height: 30, horizontalPadding: 14, palette: palette) { viewModel.permissionCenter.dismissPrePrompt() },
                CraftPrimaryButton(title: localeStore.ui("perm.preprompt.confirm"), height: 30, horizontalPadding: 14, fontSize: 12, palette: palette) { viewModel.permissionCenter.confirmPrePrompt() }
            ])
        ]).flxPad(20).flxFrame(width: 400).craftElevatedCard(palette: palette, cornerRadius: 12)
        return flxZList(alignment: .center, [
            AnyView(Color.black.opacity(palette.isDark ? 0.55 : 0.22)).flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity),
            card
        ])
    }
}
