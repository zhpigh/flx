// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// Step-1 object selection panels for `AddRuleSheetView`:
/// 1) Installed App picker with live icons & search + child-process toggle
/// 2) Built-in zero-regex Service Pack list
/// 3) Paste-any-URL Website input with live canonical domain preview
struct AddRuleAppPickerPanel: View {
    let installedApps: [InstalledAppInfo]
    let isScanningApps: Bool
    @Binding var appSearchQuery: String
    @Binding var selectedApp: InstalledAppInfo?
    @Binding var includeChildProcesses: Bool
    let palette: FlxCraftPalette
    @ObservedObject var localeStore: GlobalLocaleStore

    private var filteredApps: [InstalledAppInfo] {
        let query = appSearchQuery.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        guard !query.isEmpty else { return installedApps }
        return installedApps.filter {
            $0.name.lowercased().contains(query)
                || ($0.bundleId?.lowercased().contains(query) ?? false)
        }
    }

    var body: AnyView {
        flxErase {
        VStack(alignment: .leading, spacing: 8) {
            FlxHStack(spacing: 6) {
                flxIcon("magnifyingglass", 11.5, .regular, palette.textTertiary)
                TextField(localeStore.ui("rules.app_search"), text: $appSearchQuery)
                    .flxPlainTextField()
                    .flxSetFont(flxFont(12))
                    .flxFg(palette.textPrimary)
            }
            .flxPad(.horizontal, 10)
            .flxFrame(height: 28)
            .craftBoxSurface(fill: palette.cardSurface, border: palette.cardBorder, radius: 7)

            Group {
                if isScanningApps && installedApps.isEmpty {
                    flxText(localeStore.ui("rules.app_loading"), 12, .regular, palette.textSecondary)
                        .flxFlexFrame(maxWidth: .infinity, minHeight: 150)
                } else if filteredApps.isEmpty {
                    flxText(localeStore.ui("rules.app_empty"), 12, .regular, palette.textSecondary)
                        .flxFlexFrame(maxWidth: .infinity, minHeight: 150)
                } else {
                    FlxScroll(.vertical, showsIndicators: true) {
                        flxLazyVList(spacing: 2, filteredApps.map { appOptionRow($0) })
                            .flxPad(6)
                    }
                    .flxFrame(height: 156)
                }
            }
            .craftBoxSurface(fill: palette.cardSurface, border: palette.cardBorder, radius: 9)

            FlxBtn {
                includeChildProcesses.toggle()
            } label: {
                FlxHStack(spacing: 7) {
                    FlxZStack {
                        flxRR(4)
                            .fill(includeChildProcesses ? palette.accent : palette.cardSurface)
                            .flxFrame(width: 14, height: 14)
                            .overlay {
                                flxRR(4)
                                    .strokeBorder(includeChildProcesses ? palette.accent : palette.cardBorder, lineWidth: 0.75)
                            }
                        if includeChildProcesses {
                            flxIcon("checkmark", 8.5, .bold, palette.textOnAccent)
                        }
                    }
                    flxText(localeStore.ui("rules.app_include_children"), 12, .regular, palette.textSecondary)
                }
                .flxShapeRect()
            }
        }
    }
    }

    private func appOptionRow(_ app: InstalledAppInfo) -> AnyView {
        let isSelected = selectedApp == app
        return FlxBtn {
            selectedApp = app
        } label: {
            FlxHStack(spacing: 9) {
                Image(nsImage: InstalledAppsScanner.icon(forAppPath: app.appPath))
                    .resizable()
                    .interpolation(.high)
                    .aspectRatio(contentMode: .fit)
                    .flxFrame(width: 18, height: 18)

                FlxVStack(alignment: .leading, spacing: 1) {
                    flxText(app.name, 12.5, isSelected ? .semibold : .regular, palette.textPrimary)
                        .flxLineLimit(1)
                    if let bundleId = app.bundleId {
                        flxText(bundleId, 10.5, .regular, palette.textTertiary, .monospaced)
                            .flxLineLimit(1)
                            .ltrTechnicalField()
                    }
                }

                Spacer(minLength: 8)

                if isSelected {
                    flxIcon("checkmark", 11, .semibold, palette.accent)
                }
            }
            .flxPad(flxEdge(8, 6))
            .craftBg(isSelected ? palette.rowSelectedFill : .clear, radius: 6)
            .flxShapeRR(6)
        }
    }
}

struct AddRuleServicePackPanel: View {
    let servicePacks: [ServicePackSummary]
    @Binding var selectedServiceId: String
    let palette: FlxCraftPalette
    @ObservedObject var localeStore: GlobalLocaleStore
    let onSelectPack: (ServicePackSummary) -> Void

    var body: AnyView {
        FlxScroll(.vertical, showsIndicators: true) {
            flxVList(spacing: 2, servicePacks.map { pack in
                let isSelected = selectedServiceId == pack.id
                return FlxBtn {
                    onSelectPack(pack)
                } label: {
                    FlxHStack(spacing: 10) {
                        FlxZStack {
                            flxRR(6)
                                .fill(palette.badgeFill)
                                .flxFrame(width: 24, height: 24)
                            flxIcon(RuleVisuals.serviceSymbol(for: pack.id), 11.5, .medium, isSelected ? palette.accent : palette.textSecondary)
                        }

                        FlxVStack(alignment: .leading, spacing: 1) {
                            flxText(packDisplayTitle(for: pack), 12.5, isSelected ? .semibold : .medium, palette.textPrimary)
                                .flxLineLimit(1)
                            flxText(packDescription(for: pack), 11, .regular, palette.textSecondary)
                                .flxLineLimit(1)
                        }

                        Spacer(minLength: 8)

                        flxText(localeStore.ui("rules.pack_domains_count", params: ["count": "\(pack.domainCount)"]), 10.5, .regular, palette.textTertiary)

                        if isSelected {
                            flxIcon("checkmark", 11, .semibold, palette.accent)
                        }
                    }
                    .flxPad(flxEdge(8, 7))
                    .craftBg(isSelected ? palette.rowSelectedFill : .clear, radius: 7)
                    .flxShapeRR(7)
                }
            })
            .flxPad(6)
        }
        .flxFrame(height: 196)
        .craftBoxSurface(fill: palette.cardSurface, border: palette.cardBorder, radius: 9)
    }

    private func packDisplayTitle(for pack: ServicePackSummary) -> String {
        let key = "rules.pack.\(pack.id.lowercased())"
        return UiCopyCatalog.hasDirectTranslation(key: key, locale: "en")
            ? localeStore.ui(key)
            : pack.displayName
    }

    private func packDescription(for pack: ServicePackSummary) -> String {
        let key = "rules.pack_desc.\(pack.id)"
        return UiCopyCatalog.hasDirectTranslation(key: key, locale: "en")
            ? localeStore.ui(key)
            : pack.sampleDomains.joined(separator: ", ")
    }
}

struct AddRuleWebsitePanel: View {
    @Binding var websiteInput: String
    let parsedHost: String
    let palette: FlxCraftPalette
    @ObservedObject var localeStore: GlobalLocaleStore

    var body: AnyView {
        FlxVStack(alignment: .leading, spacing: 8) {
            TextField(localeStore.ui("rules.website_placeholder"), text: $websiteInput)
                .flxPlainTextField()
                .flxSetFont(flxFont(12.5, .regular, .monospaced))
                .flxFg(palette.textPrimary)
                .ltrTechnicalField()
                .flxPad(.horizontal, 12)
                .flxFrame(height: 36)
                .craftBoxSurface(fill: palette.cardSurface, border: palette.cardBorder, radius: 8)

            if !parsedHost.isEmpty {
                FlxHStack(spacing: 6) {
                    CraftStatusDot(color: palette.statusGreen, size: 5.5)
                    flxText(localeStore.ui("rules.website_preview", params: ["host": parsedHost]), 11.5, .medium, palette.statusGreen)
                }
            } else {
                flxText(localeStore.ui("rules.website_hint"), 11.5, .regular, palette.textSecondary)
            }
        }
        .flxPad(.vertical, 4)
    }
}
