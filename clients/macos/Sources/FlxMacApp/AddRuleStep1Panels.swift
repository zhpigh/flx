// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// Step-1 object selection panels for `AddRuleSheetView`.
@MainActor @inline(never)
func AddRuleAppPickerPanel(
    installedApps: [InstalledAppInfo],
    isScanningApps: Bool,
    appSearchQuery: Binding<String>,
    selectedApp: Binding<InstalledAppInfo?>,
    includeChildProcesses: Binding<Bool>,
    palette: FlxCraftPalette,
    localeStore: GlobalLocaleStore
) -> AnyView {
    let query = appSearchQuery.wrappedValue.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    let filteredApps = query.isEmpty ? installedApps : installedApps.filter {
        $0.name.lowercased().contains(query) || ($0.bundleId?.lowercased().contains(query) ?? false)
    }
    let includeKids = includeChildProcesses.wrappedValue
    let contentView: AnyView
    if isScanningApps && installedApps.isEmpty {
        contentView = flxText(localeStore.ui("rules.app_loading"), 12, .regular, palette.textSecondary).flxFlexFrame(maxWidth: .infinity, minHeight: 150)
    } else if filteredApps.isEmpty {
        contentView = flxText(localeStore.ui("rules.app_empty"), 12, .regular, palette.textSecondary).flxFlexFrame(maxWidth: .infinity, minHeight: 150)
    } else {
        contentView = flxScroll(.vertical, indicators: true, flxLazyVList(spacing: 2, filteredApps.map { app in
            let isSelected = selectedApp.wrappedValue == app
            var info: [AnyView] = [flxText(app.name, 12.5, isSelected ? .semibold : .regular, palette.textPrimary).flxLineLimit(1)]
            if let bundleId = app.bundleId { info.append(flxText(bundleId, 10.5, .regular, palette.textTertiary, .monospaced).flxLineLimit(1).ltrTechnicalField()) }
            var row: [AnyView] = [
                Image(nsImage: InstalledAppsScanner.icon(forAppPath: app.appPath)).resizable().interpolation(.high).aspectRatio(contentMode: .fit).flxFrame(width: 18, height: 18),
                flxVList(alignment: .leading, spacing: 1, info),
                flxSpacer(8)
            ]
            if isSelected { row.append(flxIcon("checkmark", 11, .semibold, palette.accent)) }
            return _flxPlainBtn(flxHList(spacing: 9, row).flxPad(flxEdge(8, 6)).craftBg(isSelected ? palette.rowSelectedFill : .clear, radius: 6).flxShapeRR(6)) {
                selectedApp.wrappedValue = app
            }
        }).flxPad(6)).flxFrame(height: 156)
    }

    var chkBox: [AnyView] = [
        flxRR(4).fill(includeKids ? palette.accent : palette.cardSurface).flxFrame(width: 14, height: 14)
            .craftBoxSurface(fill: includeKids ? palette.accent : palette.cardSurface, border: includeKids ? palette.accent : palette.cardBorder, radius: 4, lineWidth: 0.75)
    ]
    if includeKids { chkBox.append(flxIcon("checkmark", 8.5, .bold, palette.textOnAccent)) }

    return flxVList(alignment: .leading, spacing: 8, [
        flxHList(spacing: 6, [
            flxIcon("magnifyingglass", 11.5, .regular, palette.textTertiary),
            TextField(localeStore.ui("rules.app_search"), text: appSearchQuery).flxPlainTextField().flxSetFont(flxFont(12)).flxFg(palette.textPrimary)
        ]).flxPad(.horizontal, 10).flxFrame(height: 28).craftBoxSurface(fill: palette.cardSurface, border: palette.cardBorder, radius: 7),
        contentView.craftBoxSurface(fill: palette.cardSurface, border: palette.cardBorder, radius: 9),
        _flxPlainBtn(flxHList(spacing: 7, [flxZList(chkBox), flxText(localeStore.ui("rules.app_include_children"), 12, .regular, palette.textSecondary)]).flxShapeRect()) {
            includeChildProcesses.wrappedValue.toggle()
        }
    ])
}

@MainActor @inline(never)
func AddRuleServicePackPanel(
    servicePacks: [ServicePackSummary],
    selectedServiceId: Binding<String>,
    palette: FlxCraftPalette,
    localeStore: GlobalLocaleStore,
    onSelectPack: @escaping (ServicePackSummary) -> Void
) -> AnyView {
    let selectedId = selectedServiceId.wrappedValue
    return flxScroll(.vertical, indicators: true, flxVList(spacing: 2, servicePacks.map { pack in
        let isSelected = selectedId == pack.id
        let titleKey = "rules.pack.\(pack.id.lowercased())"
        let title = UiCopyCatalog.hasDirectTranslation(key: titleKey, locale: "en") ? localeStore.ui(titleKey) : pack.displayName
        let descKey = "rules.pack_desc.\(pack.id)"
        let desc = UiCopyCatalog.hasDirectTranslation(key: descKey, locale: "en") ? localeStore.ui(descKey) : pack.sampleDomains.joined(separator: ", ")
        var items: [AnyView] = [
            flxZList([flxRR(6).fill(palette.badgeFill).flxFrame(width: 24, height: 24), flxIcon(RuleVisuals.serviceSymbol(for: pack.id), 11.5, .medium, isSelected ? palette.accent : palette.textSecondary)]),
            flxVList(alignment: .leading, spacing: 1, [
                flxText(title, 12.5, isSelected ? .semibold : .medium, palette.textPrimary).flxLineLimit(1),
                flxText(desc, 11, .regular, palette.textSecondary).flxLineLimit(1)
            ]),
            flxSpacer(8),
            flxText(localeStore.ui("rules.pack_domains_count", params: ["count": "\(pack.domainCount)"]), 10.5, .regular, palette.textTertiary)
        ]
        if isSelected { items.append(flxIcon("checkmark", 11, .semibold, palette.accent)) }
        return _flxPlainBtn(flxHList(spacing: 10, items).flxPad(flxEdge(8, 7)).craftBg(isSelected ? palette.rowSelectedFill : .clear, radius: 7).flxShapeRR(7)) { onSelectPack(pack) }
    }).flxPad(6)).flxFrame(height: 196).craftBoxSurface(fill: palette.cardSurface, border: palette.cardBorder, radius: 9)
}

@MainActor @inline(never)
func AddRuleWebsitePanel(websiteInput: Binding<String>, parsedHost: String, palette: FlxCraftPalette, localeStore: GlobalLocaleStore) -> AnyView {
    let hint: AnyView = !parsedHost.isEmpty
        ? flxHList(spacing: 6, [CraftStatusDot(color: palette.statusGreen, size: 5.5), flxText(localeStore.ui("rules.website_preview", params: ["host": parsedHost]), 11.5, .medium, palette.statusGreen)])
        : flxText(localeStore.ui("rules.website_hint"), 11.5, .regular, palette.textSecondary)
    return flxVList(alignment: .leading, spacing: 8, [
        TextField(localeStore.ui("rules.website_placeholder"), text: websiteInput)
            .flxPlainTextField().flxSetFont(flxFont(12.5, .regular, .monospaced)).flxFg(palette.textPrimary)
            .ltrTechnicalField().flxPad(.horizontal, 12).flxFrame(height: 36)
            .craftBoxSurface(fill: palette.cardSurface, border: palette.cardBorder, radius: 8),
        hint
    ]).flxPad(.vertical, 4)
}
