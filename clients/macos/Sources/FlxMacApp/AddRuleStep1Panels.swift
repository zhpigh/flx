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
    let query = _flxTrimLow(appSearchQuery.wrappedValue)
    let filteredApps = query.isEmpty ? installedApps : installedApps.filter {
        _flxLow($0.name).contains(query) || ($0.bundleId?.lowercased().contains(query) ?? false)
    }
    let includeKids = includeChildProcesses.wrappedValue
    let contentView: AnyView
    if isScanningApps && installedApps.isEmpty {
        contentView = palette.u(localeStore, _Uk.rules_app_loading, _fs(24, 0, 22)).flxFlexFrame(maxWidth: .infinity, minHeight: 150)
    } else if filteredApps.isEmpty {
        contentView = palette.u(localeStore, _Uk.rules_app_empty, _fs(24, 0, 22)).flxFlexFrame(maxWidth: .infinity, minHeight: 150)
    } else {
        contentView = flxScroll(.vertical, indicators: true, flxLazyVList(spacing: 2, filteredApps.map { app in
            let isSelected = selectedApp.wrappedValue == app
            var info: [AnyView] = [flxText(app.name, 12.5, isSelected ? .semibold : .regular, palette.textPrimary).flxLineLimit(1)]
            if let bundleId = app.bundleId { info.append(palette.m(bundleId, _fs(21, 0, 23, 5))) }
            var row: [AnyView] = [
                Image(nsImage: InstalledAppsScanner.icon(forAppPath: app.appPath)).resizable().interpolation(.high).aspectRatio(contentMode: .fit).flxFrame(width: 18, height: 18),
                flxVL(1, info),
                flxSpacer(8)
            ]
            if isSelected { row.append(palette.ic("checkmark", _fs(22, 2, 25))) }
            return _flxPlainBtn(flxHL(9, row).flxPad(8, 6).craftBg(isSelected ? palette.rowSelectedFill : .clear, radius: 6).flxShapeRR(6)) {
                selectedApp.wrappedValue = app
            }
        }).flxPad(6)).flxFrame(height: 156)
    }

    var chkBox: [AnyView] = [
        flxRR(4).fill(includeKids ? palette.accent : palette.cardSurface).flxFrame(width: 14, height: 14)
            .craftBoxSurface(fill: includeKids ? palette.accent : palette.cardSurface, border: includeKids ? palette.accent : palette.cardBorder, radius: 4, lineWidth: 0.75)
    ]
    if includeKids { chkBox.append(palette.ic("checkmark", _fs(17, 3, 27))) }

    return flxV3(8, flxH2(6, palette.ic("magnifyingglass", _fs(23, 0, 23)), flxTextField(localeStore.ui(_Uk.rules_app_search), text: appSearchQuery, color: palette.textPrimary)).flxPill(palette, 28, 10, 3, 5, 7), contentView.flxBox(palette, 3, 5, 9), _flxPlainBtn(flxH2(7, flxZList(chkBox), palette.u(localeStore, _Uk.rules_app_include_children, _fs(24, 0, 22))).flxShapeRect()) {
            includeChildProcesses.wrappedValue.toggle()
        })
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
    return flxScroll(.vertical, indicators: true, flxVC(2, servicePacks.map { pack in
        let isSelected = selectedId == pack.id
        let titleKey = "rules.pack.\(_flxLow(pack.id))"
        let title = UiCopyCatalog.hasDirectTranslation(key: titleKey, locale: "en") ? localeStore.ui(titleKey) : pack.displayName
        let descKey = "rules.pack_desc.\(pack.id)"
        let desc = UiCopyCatalog.hasDirectTranslation(key: descKey, locale: "en") ? localeStore.ui(descKey) : pack.sampleDomains.joined(separator: ", ")
        var items: [AnyView] = [
            flxZList([flxRR(6).fill(palette.badgeFill).flxFrame(width: 24, height: 24), flxIcon(RuleVisuals.serviceSymbol(for: pack.id), 11.5, .medium, isSelected ? palette.accent : palette.textSecondary)]),
            flxV2(1, flxText(title, 12.5, isSelected ? .semibold : .medium, palette.textPrimary).flxLineLimit(1), palette.t(desc, _fs(22, 0, 22, 1))),
            flxSpacer(8),
            palette.t(localeStore.ui(_Uk.rules_pack_domains_count, "count", "\(pack.domainCount)"), _fs(21, 0, 23))
        ]
        if isSelected { items.append(palette.ic("checkmark", _fs(22, 2, 25))) }
        return _flxPlainBtn(flxHL(10, items).flxPad(8, 7).craftBg(isSelected ? palette.rowSelectedFill : .clear, radius: 7).flxShapeRR(7)) { onSelectPack(pack) }
    }).flxPad(6)).flxFrame(height: 196).flxBox(palette, 3, 5, 9)
}

@MainActor @inline(never)
func AddRuleWebsitePanel(websiteInput: Binding<String>, parsedHost: String, palette: FlxCraftPalette, localeStore: GlobalLocaleStore) -> AnyView {
    let previewKey = RuleTargetFormatter.isMagicDnsDomain(parsedHost) ? "rules.website_preview_magic_dns" : "rules.website_preview"
    let hint: AnyView = !parsedHost.isEmpty
        ? flxH2(6, palette.dot(28, 5.5), palette.t(localeStore.ui(previewKey, params: ["host": parsedHost]), _fs(23, 1, 28)))
        : palette.u(localeStore, _Uk.rules_website_hint, _fs(23, 0, 22))
    return flxV2(8, flxTextField(localeStore.ui(_Uk.rules_website_placeholder), text: websiteInput, size: 12.5, design: .monospaced, color: palette.textPrimary)
            .ltrTechnicalField().flxPadH(12).flxFrame(height: 36)
            .flxBox(palette, 3, 5, 8), hint).flxPad(.vertical, 4)
}
