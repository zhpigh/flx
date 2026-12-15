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
                Image(systemName: "magnifyingglass")
                    .font(.system(size: 11.5))
                    .foregroundStyle(palette.textTertiary)
                TextField(localeStore.ui("rules.app_search"), text: $appSearchQuery)
                    .textFieldStyle(.plain)
                    .font(.system(size: 12))
                    .foregroundStyle(palette.textPrimary)
            }
            .padding(.horizontal, 10)
            .frame(height: 28)
            .background(palette.cardSurface, in: RoundedRectangle(cornerRadius: 7, style: .continuous))
            .overlay {
                RoundedRectangle(cornerRadius: 7, style: .continuous)
                    .strokeBorder(palette.cardBorder, lineWidth: 0.5)
            }

            Group {
                if isScanningApps && installedApps.isEmpty {
                    Text(localeStore.ui("rules.app_loading"))
                        .font(.system(size: 12))
                        .foregroundStyle(palette.textSecondary)
                        .frame(maxWidth: .infinity, minHeight: 150)
                } else if filteredApps.isEmpty {
                    Text(localeStore.ui("rules.app_empty"))
                        .font(.system(size: 12))
                        .foregroundStyle(palette.textSecondary)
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
            .background(palette.cardSurface, in: RoundedRectangle(cornerRadius: 9, style: .continuous))
            .overlay {
                RoundedRectangle(cornerRadius: 9, style: .continuous)
                    .strokeBorder(palette.cardBorder, lineWidth: 0.5)
            }

            Toggle(isOn: $includeChildProcesses) {
                Text(localeStore.ui("rules.app_include_children"))
                    .font(.system(size: 12))
                    .foregroundStyle(palette.textSecondary)
            }
            .toggleStyle(.checkbox)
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
                    Text(app.name)
                        .font(.system(size: 12.5, weight: isSelected ? .semibold : .regular))
                        .foregroundStyle(palette.textPrimary)
                        .lineLimit(1)
                    if let bundleId = app.bundleId {
                        Text(bundleId)
                            .font(.system(size: 10.5, design: .monospaced))
                            .foregroundStyle(palette.textTertiary)
                            .lineLimit(1)
                            .ltrTechnicalField()
                    }
                }

                Spacer(minLength: 8)

                if isSelected {
                    Image(systemName: "checkmark")
                        .font(.system(size: 11, weight: .semibold))
                        .foregroundStyle(palette.accent)
                }
            }
            .padding(.horizontal, 8)
            .padding(.vertical, 6)
            .background(
                isSelected ? palette.rowSelectedFill : .clear,
                in: RoundedRectangle(cornerRadius: 6, style: .continuous)
            )
            .contentShape(RoundedRectangle(cornerRadius: 6, style: .continuous))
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
                                RoundedRectangle(cornerRadius: 6, style: .continuous)
                                    .fill(palette.badgeFill)
                                    .frame(width: 24, height: 24)
                                Image(systemName: RuleVisuals.serviceSymbol(for: pack.id))
                                    .font(.system(size: 11.5, weight: .medium))
                                    .foregroundStyle(isSelected ? palette.accent : palette.textSecondary)
                            }

                            VStack(alignment: .leading, spacing: 1) {
                                Text(packDisplayTitle(for: pack))
                                    .font(.system(size: 12.5, weight: isSelected ? .semibold : .medium))
                                    .foregroundStyle(palette.textPrimary)
                                    .lineLimit(1)
                                Text(packDescription(for: pack))
                                    .font(.system(size: 11))
                                    .foregroundStyle(palette.textSecondary)
                                    .lineLimit(1)
                            }

                            Spacer(minLength: 8)

                            Text(localeStore.ui("rules.pack_domains_count", params: ["count": "\(pack.domainCount)"]))
                                .font(.system(size: 10.5))
                                .foregroundStyle(palette.textTertiary)

                            if isSelected {
                                Image(systemName: "checkmark")
                                    .font(.system(size: 11, weight: .semibold))
                                    .foregroundStyle(palette.accent)
                            }
                        }
                        .padding(.horizontal, 8)
                        .padding(.vertical, 7)
                        .background(
                            isSelected ? palette.rowSelectedFill : .clear,
                            in: RoundedRectangle(cornerRadius: 7, style: .continuous)
                        )
                        .contentShape(RoundedRectangle(cornerRadius: 7, style: .continuous))
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(6)
        }
        .frame(height: 196)
        .background(palette.cardSurface, in: RoundedRectangle(cornerRadius: 9, style: .continuous))
        .overlay {
            RoundedRectangle(cornerRadius: 9, style: .continuous)
                .strokeBorder(palette.cardBorder, lineWidth: 0.5)
        }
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
                .font(.system(size: 12.5, design: .monospaced))
                .foregroundStyle(palette.textPrimary)
                .ltrTechnicalField()
                .padding(.horizontal, 12)
                .frame(height: 36)
                .background(palette.cardSurface, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                .overlay {
                    RoundedRectangle(cornerRadius: 8, style: .continuous)
                        .strokeBorder(palette.cardBorder, lineWidth: 0.5)
                }

            if !parsedHost.isEmpty {
                HStack(spacing: 6) {
                    CraftStatusDot(color: palette.statusGreen, size: 5.5)
                    Text(localeStore.ui("rules.website_preview", params: ["host": parsedHost]))
                        .font(.system(size: 11.5, weight: .medium))
                        .foregroundStyle(palette.statusGreen)
                }
            } else {
                Text(localeStore.ui("rules.website_hint"))
                    .font(.system(size: 11.5))
                    .foregroundStyle(palette.textSecondary)
            }
        }
        .padding(.vertical, 4)
    }
}
