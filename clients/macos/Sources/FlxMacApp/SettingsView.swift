// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Page 4 (`Settings`): Clean calm settings cards (`12 pt` radius, `0.5 pt` hairline border):
/// - General card: strictly 3 Appearance options (`System | Light | Dark`) + Language menu
/// - Collapsed-by-default `DisclosureGroup` (`Advanced`) tucking away local proxy port & takeover internals
struct SettingsView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore

    @State private var showSavedIndicator: Bool = false
    @State private var isLanguageMenuHovered: Bool = false

    private var palette: FlxCraftPalette {
        FlxCraftPalette.resolve(themeController.resolvedTheme)
    }

    private var followSystemLabel: String {
        localeStore.ui("prefs.language.follow_system", params: ["lang": localeStore.detectedSystemEndonym])
    }

    private var selectedLanguageLabel: String {
        let pref = localeStore.preference
        if pref.lowercased() == "system" {
            return followSystemLabel
        }
        if let entry = localeStore.entry(for: pref) {
            return entry.endonym
        }
        return pref
    }

    private func selectLocale(_ next: String) {
        guard localeStore.preference.caseInsensitiveCompare(next) != .orderedSame else { return }
        Task {
            await viewModel.setLocalePreference(next)
            flashSavedBadge()
        }
    }

    private func langMenuItem(_ title: String, code: String) -> some View {
        Button {
            selectLocale(code)
        } label: {
            if localeStore.preference.caseInsensitiveCompare(code) == .orderedSame {
                Label(title, systemImage: "checkmark")
            } else {
                Text(title)
            }
        }
    }

    var body: AnyView {
        AnyView(ScrollView(.vertical, showsIndicators: false) {
            VStack(alignment: .leading, spacing: 20) {
                HStack(alignment: .center) {
                    flxText(localeStore.ui("settings.title"), 22, .semibold, palette.textPrimary)
                        .tracking(-0.35)

                    Spacer()

                    if showSavedIndicator {
                        HStack(spacing: 5) {
                            flxIcon("checkmark", 10.5, .semibold, palette.statusGreen)
                            flxText(localeStore.ui("pair.done"), 11.5, .medium, palette.textSecondary)
                        }
                        .padding(.horizontal, 10)
                        .frame(height: 24)
                        .craftCapsuleSurface(fill: palette.cardSurface, border: palette.cardBorder, lineWidth: 0.5)
                    }
                }

                generalCard
                advancedCard
            }
            .frame(maxWidth: 660, alignment: .leading)
            .padding(flxEdge(32, 28))
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .background(palette.stage)
        .onAppear {
            localeStore.ensureFullArchiveLoaded()
            viewModel.syncLaunchAtLoginStatus()
        })
    }

    private var generalCard: AnyView {
        AnyView(VStack(alignment: .leading, spacing: 8) {
            flxText(localeStore.ui("settings.general"), 11.5, .medium, palette.textSecondary)
                .padding(.leading, 4)

            VStack(spacing: 0) {
                themeRow
                hairlineDivider
                languageRow
                hairlineDivider
                launchAtLoginRow
                hairlineDivider
                autoRefreshRow
            }
            .craftElevatedCard(palette: palette, cornerRadius: 12)
        })
    }

    private var hairlineDivider: AnyView {
        AnyView(flxDivider(palette.hairline)
            .padding(.horizontal, 16))
    }

    private var themeRow: AnyView {
        AnyView(HStack(alignment: .center, spacing: 12) {
            HStack(spacing: 8) {
                flxIcon("circle.lefthalf.filled", 13.5, .regular, palette.textSecondary)
                    .frame(width: 18)
                flxText(localeStore.ui("prefs.theme"), 13, .medium, palette.textPrimary)
            }
            Spacer(minLength: 12)
            CraftSegmentedControl(
                options: ThemePreference.allCases,
                selection: themeController.preference,
                label: { localeStore.ui("prefs.theme.\($0.rawValue)") },
                palette: palette
            ) { pref in
                Task {
                    await viewModel.setThemePreference(pref)
                    flashSavedBadge()
                }
            }
        }
        .padding(.horizontal, 16)
        .frame(height: 52))
    }

    private var languageRow: AnyView {
        AnyView(HStack(alignment: .center, spacing: 12) {
            HStack(spacing: 8) {
                flxIcon("globe", 13.5, .regular, palette.textSecondary)
                    .frame(width: 18)
                flxText(localeStore.ui("prefs.language"), 13, .medium, palette.textPrimary)
            }
            Spacer(minLength: 12)
            HStack(spacing: 8) {
                flxText(selectedLanguageLabel, 12.5, .medium, palette.textPrimary)
                    .lineLimit(1)
                    .truncationMode(.tail)
                flxIcon("chevron.up.chevron.down", 10, .medium, palette.textSecondary)
            }
            .padding(.horizontal, 10)
            .frame(height: 28)
            .craftBoxSurface(
                fill: isLanguageMenuHovered ? palette.rowHoverFill : palette.inputFill,
                border: palette.cardBorder,
                radius: 7,
                lineWidth: 0.5
            )
            .overlay {
                Menu {
                    langMenuItem(followSystemLabel, code: "system")
                    Divider()
                    ForEach(languageChoices) { entry in
                        langMenuItem(entry.endonym, code: entry.code)
                    }
                } label: {
                    Color.clear
                }
                .menuStyle(.borderlessButton)
                .menuIndicator(.hidden)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
            .contentShape(flxRR(7))
            .onHover { isLanguageMenuHovered = $0 }
        }
        .padding(.horizontal, 16)
        .frame(height: 48))
    }

    private var launchAtLoginRow: AnyView {
        AnyView(VStack(alignment: .leading, spacing: 4) {
            HStack(alignment: .center, spacing: 12) {
                HStack(spacing: 8) {
                    flxIcon("power.circle", 13.5, .regular, palette.textSecondary)
                        .frame(width: 18)
                    VStack(alignment: .leading, spacing: 2) {
                        flxText(localeStore.ui("settings.launch_at_login"), 13, .medium, palette.textPrimary)
                        flxText(localeStore.ui("settings.launch_at_login_hint"), 11, .regular, palette.textTertiary)
                            .lineLimit(1)
                    }
                }
                Spacer(minLength: 12)
                CraftToggleSwitch(
                    isOn: viewModel.launchAtLoginEnabled,
                    activeColor: palette.accent,
                    palette: palette
                ) { next in
                    viewModel.setLaunchAtLogin(next)
                    if viewModel.launchAtLoginStatusMessage == nil { flashSavedBadge() }
                }
            }
            if let statusMsg = viewModel.launchAtLoginStatusMessage, !statusMsg.isEmpty {
                flxText(statusMsg, 11, .regular, palette.statusAmber)
                    .padding(.leading, 26)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .padding(flxEdge(16, 11)))
    }

    private var autoRefreshRow: AnyView {
        AnyView(HStack(alignment: .center, spacing: 12) {
            HStack(spacing: 8) {
                flxIcon("arrow.triangle.2.circlepath", 13.5, .regular, palette.textSecondary)
                    .frame(width: 18)
                VStack(alignment: .leading, spacing: 2) {
                    flxText(localeStore.ui("settings.auto_refresh_subs"), 13, .medium, palette.textPrimary)
                    flxText(localeStore.ui("settings.auto_refresh_subs_hint"), 11, .regular, palette.textTertiary)
                        .lineLimit(1)
                }
            }
            Spacer(minLength: 12)
            CraftToggleSwitch(
                isOn: viewModel.autoRefreshSubscriptionsEnabled,
                activeColor: palette.accent,
                palette: palette
            ) { next in
                viewModel.setAutoRefreshSubscriptions(next)
                flashSavedBadge()
            }
        }
        .padding(flxEdge(16, 11)))
    }

    private var advancedCard: AnyView {
        AnyView(DisclosureGroup(
            isExpanded: Binding(
                get: { viewModel.advancedExpanded },
                set: { viewModel.setAdvancedExpanded($0) }
            )
        ) {
            VStack(spacing: 0) {
                Rectangle().fill(palette.hairline).frame(height: 0.5).padding(.top, 10)
                HStack {
                    flxText(localeStore.ui("settings.sysproxy_state"), 12.5, .medium, palette.textPrimary)
                    Spacer()
                    HStack(spacing: 6) {
                        CraftStatusDot(color: viewModel.isSysProxyEnabled ? palette.statusGreen : palette.textTertiary, size: 6)
                        flxText(localeStore.ui(viewModel.isSysProxyEnabled ? "settings.sysproxy_on" : "settings.sysproxy_off"), 12, .regular, palette.textSecondary)
                    }
                }
                .frame(height: 42)
                Rectangle().fill(palette.hairline).frame(height: 0.5)
                HStack {
                    flxText(localeStore.ui("settings.local_proxy"), 12.5, .medium, palette.textPrimary)
                    Spacer()
                    flxText(viewModel.status?.mixedListen ?? "—", 12, .regular, palette.textSecondary, .monospaced)
                        .ltrTechnicalField()
                }
                .frame(height: 42)
                Rectangle().fill(palette.hairline).frame(height: 0.5)
                HStack {
                    flxText(localeStore.ui("settings.dns_health"), 12.5, .medium, palette.textPrimary)
                    Spacer()
                    HStack(spacing: 6) {
                        CraftStatusDot(color: dnsHealthDotColor, size: 6)
                        flxText(dnsHealthLabel, 12, .regular, palette.textSecondary)
                    }
                }
                .frame(height: 42)
                if let healthy = viewModel.status?.healthyCount, let quarantined = viewModel.status?.quarantinedCount, (healthy + quarantined) > 0 {
                    Rectangle().fill(palette.hairline).frame(height: 0.5)
                    HStack {
                        flxText(localeStore.ui("settings.node_health"), 12.5, .medium, palette.textPrimary)
                        Spacer()
                        flxText(
                            localeStore.ui("settings.node_health_summary", params: [
                                "healthy": String(healthy),
                                "quarantined": String(quarantined)
                            ]),
                            12, .regular, palette.textSecondary
                        )
                    }
                    .frame(height: 42)
                }
            }
            .padding(.top, 2)
        } label: {
            HStack(spacing: 8) {
                flxText(localeStore.ui("settings.advanced"), 13, .medium, palette.textPrimary)
                Spacer()
                flxText(localeStore.ui("settings.advanced_hint"), 11.5, .regular, palette.textTertiary)
            }
            .contentShape(Rectangle())
        }
        .padding(flxEdge(16, 12))
        .craftElevatedCard(palette: palette, cornerRadius: 12))
    }

    private var dnsHealthDotColor: Color {
        switch viewModel.status?.dnsHealth?.state {
        case "fallback_bootstrap", "probing_recovery": return palette.statusAmber
        default: return palette.statusGreen
        }
    }

    private var dnsHealthLabel: String {
        switch viewModel.status?.dnsHealth?.state {
        case "fallback_bootstrap": return localeStore.ui("settings.dns_health.fallback")
        case "probing_recovery": return localeStore.ui("settings.dns_health.recovering")
        default: return localeStore.ui("settings.dns_health.healthy")
        }
    }

    private var languageChoices: [GlobalLocaleEntry] {
        var bundled = localeStore.entries.filter { $0.packFile != nil }
        let pref = localeStore.preference
        if pref.lowercased() != "system",
           !bundled.contains(where: { $0.code.caseInsensitiveCompare(pref) == .orderedSame }),
           let selectedEntry = localeStore.entry(for: pref) {
            bundled.insert(selectedEntry, at: 0)
        }
        return bundled
    }

    private func flashSavedBadge() {
        showSavedIndicator = true
        Task {
            try? await Task.sleep(nanoseconds: 1_800_000_000)
            await MainActor.run {
                showSavedIndicator = false
            }
        }
    }
}
