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

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 6) {
                flxIcon("magnifyingglass", 11.5, .regular, palette.textTertiary)
                TextField(localeStore.ui("rules.app_search"), text: $appSearchQuery)
                    .textFieldStyle(.plain)
                    .font(flxFont(12))
                    .foregroundColor(palette.textPrimary)
            }
            .padding(.horizontal, 10)
            .frame(height: 28)
            .craftBoxSurface(fill: palette.cardSurface, border: palette.cardBorder, radius: 7)

            Group {
                if isScanningApps && installedApps.isEmpty {
                    flxText(localeStore.ui("rules.app_loading"), 12, .regular, palette.textSecondary)
                        .frame(maxWidth: .infinity, minHeight: 150)
                } else if filteredApps.isEmpty {
                    flxText(localeStore.ui("rules.app_empty"), 12, .regular, palette.textSecondary)
                        .frame(maxWidth: .infinity, minHeight: 150)
                } else {
                    ScrollView(.vertical, showsIndicators: true) {
                        LazyVStack(spacing: 2) {
                            ForEach(filteredApps) { app in
                                appOptionRow(app)
                            }
                        }
                        .padding(6)
                    }
                    .frame(height: 156)
                }
            }
            .craftBoxSurface(fill: palette.cardSurface, border: palette.cardBorder, radius: 9)

            Button {
                includeChildProcesses.toggle()
            } label: {
                HStack(spacing: 7) {
                    ZStack {
                        flxRR(4)
                            .fill(includeChildProcesses ? palette.accent : palette.cardSurface)
                            .frame(width: 14, height: 14)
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
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
        }
    }

    private func appOptionRow(_ app: InstalledAppInfo) -> some View {
        let isSelected = selectedApp == app
        return Button {
            selectedApp = app
        } label: {
            HStack(spacing: 9) {
                Image(nsImage: InstalledAppsScanner.icon(forAppPath: app.appPath))
                    .resizable()
                    .interpolation(.high)
                    .aspectRatio(contentMode: .fit)
                    .frame(width: 18, height: 18)

                VStack(alignment: .leading, spacing: 1) {
                    flxText(app.name, 12.5, isSelected ? .semibold : .regular, palette.textPrimary)
                        .lineLimit(1)
                    if let bundleId = app.bundleId {
                        flxText(bundleId, 10.5, .regular, palette.textTertiary, .monospaced)
                            .lineLimit(1)
                            .ltrTechnicalField()
                    }
                }

                Spacer(minLength: 8)

                if isSelected {
                    flxIcon("checkmark", 11, .semibold, palette.accent)
                }
            }
            .padding(flxEdge(8, 6))
            .craftBg(isSelected ? palette.rowSelectedFill : .clear, radius: 6)
            .contentShape(flxRR(6))
        }
        .buttonStyle(.plain)
    }
}

struct AddRuleServicePackPanel: View {
    let servicePacks: [ServicePackSummary]
    @Binding var selectedServiceId: String
    let palette: FlxCraftPalette
    @ObservedObject var localeStore: GlobalLocaleStore
    let onSelectPack: (ServicePackSummary) -> Void

    var body: some View {
        ScrollView(.vertical, showsIndicators: true) {
            VStack(spacing: 2) {
                ForEach(servicePacks) { pack in
                    let isSelected = selectedServiceId == pack.id
                    Button {
                        onSelectPack(pack)
                    } label: {
                        HStack(spacing: 10) {
                            ZStack {
                                flxRR(6)
                                    .fill(palette.badgeFill)
                                    .frame(width: 24, height: 24)
                                flxIcon(RuleVisuals.serviceSymbol(for: pack.id), 11.5, .medium, isSelected ? palette.accent : palette.textSecondary)
                            }

                            VStack(alignment: .leading, spacing: 1) {
                                flxText(packDisplayTitle(for: pack), 12.5, isSelected ? .semibold : .medium, palette.textPrimary)
                                    .lineLimit(1)
                                flxText(packDescription(for: pack), 11, .regular, palette.textSecondary)
                                    .lineLimit(1)
                            }

                            Spacer(minLength: 8)

                            flxText(localeStore.ui("rules.pack_domains_count", params: ["count": "\(pack.domainCount)"]), 10.5, .regular, palette.textTertiary)

                            if isSelected {
                                flxIcon("checkmark", 11, .semibold, palette.accent)
                            }
                        }
                        .padding(flxEdge(8, 7))
                        .craftBg(isSelected ? palette.rowSelectedFill : .clear, radius: 7)
                        .contentShape(flxRR(7))
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(6)
        }
        .frame(height: 196)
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

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            TextField(localeStore.ui("rules.website_placeholder"), text: $websiteInput)
                .textFieldStyle(.plain)
                .font(flxFont(12.5, .regular, .monospaced))
                .foregroundColor(palette.textPrimary)
                .ltrTechnicalField()
                .padding(.horizontal, 12)
                .frame(height: 36)
                .craftBoxSurface(fill: palette.cardSurface, border: palette.cardBorder, radius: 8)

            if !parsedHost.isEmpty {
                HStack(spacing: 6) {
                    CraftStatusDot(color: palette.statusGreen, size: 5.5)
                    flxText(localeStore.ui("rules.website_preview", params: ["host": parsedHost]), 11.5, .medium, palette.statusGreen)
                }
            } else {
                flxText(localeStore.ui("rules.website_hint"), 11.5, .regular, palette.textSecondary)
            }
        }
        .padding(.vertical, 4)
    }
}
