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
        FlxScroll(.vertical, showsIndicators: false) {
            FlxVStack(alignment: .leading, spacing: 20) {
                FlxHStack(alignment: .center) {
                    flxText(localeStore.ui("settings.title"), 22, .semibold, palette.textPrimary)
                        .flxTrack(-0.35)

                    Spacer()

                    if showSavedIndicator {
                        FlxHStack(spacing: 5) {
                            flxIcon("checkmark", 10.5, .semibold, palette.statusGreen)
                            flxText(localeStore.ui("pair.done"), 11.5, .medium, palette.textSecondary)
                        }
                        .flxPad(.horizontal, 10)
                        .flxFrame(height: 24)
                        .craftCapsuleSurface(fill: palette.cardSurface, border: palette.cardBorder, lineWidth: 0.5)
                    }
                }

                generalCard
                FlxPermissionsUI.settingsSection(
                    viewModel: viewModel,
                    localeStore: localeStore,
                    palette: palette
                )
                advancedCard
            }
            .flxFlexFrame(maxWidth: 660, alignment: .leading)
            .flxPad(flxEdge(32, 28))
            .flxFlexFrame(maxWidth: .infinity, alignment: .leading)
        }
        .flxFillBg(palette.stage)
        .flxOnAppear {
            localeStore.ensureFullArchiveLoaded()
            viewModel.refreshPermissions()
        }
    }

    private var generalCard: AnyView {
        FlxVStack(alignment: .leading, spacing: 8) {
            flxText(localeStore.ui("settings.general"), 11.5, .medium, palette.textSecondary)
                .flxPad(.leading, 4)

            FlxVStack(spacing: 0) {
                themeRow
                hairlineDivider
                languageRow
                hairlineDivider
                launchAtLoginRow
                hairlineDivider
                autoRefreshRow
                hairlineDivider
                feedbackRow
            }
            .craftElevatedCard(palette: palette, cornerRadius: 12)
        }
    }

    private var hairlineDivider: AnyView {
        flxDivider(palette.hairline)
            .flxPad(.horizontal, 16)
    }

    private var themeRow: AnyView {
        FlxHStack(alignment: .center, spacing: 12) {
            FlxHStack(spacing: 8) {
                flxIcon("circle.lefthalf.filled", 13.5, .regular, palette.textSecondary)
                    .flxFrame(width: 18)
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
        .flxPad(.horizontal, 16)
        .flxFrame(height: 52)
    }

    private var languageRow: AnyView {
        FlxHStack(alignment: .center, spacing: 12) {
            FlxHStack(spacing: 8) {
                flxIcon("globe", 13.5, .regular, palette.textSecondary)
                    .flxFrame(width: 18)
                flxText(localeStore.ui("prefs.language"), 13, .medium, palette.textPrimary)
            }
            Spacer(minLength: 12)
            FlxHStack(spacing: 8) {
                flxText(selectedLanguageLabel, 12.5, .medium, palette.textPrimary)
                    .flxLineLimit(1, trunc: .tail)
                flxIcon("chevron.up.chevron.down", 10, .medium, palette.textSecondary)
            }
            .flxPad(.horizontal, 10)
            .flxFrame(height: 28)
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
                .flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity)
            }
            .flxShapeRR(7)
            .flxHover { isLanguageMenuHovered = $0 }
        }
        .flxPad(.horizontal, 16)
        .flxFrame(height: 48)
    }

    private var launchAtLoginRow: AnyView {
        AnyView(FlxVStack(alignment: .leading, spacing: 4) {
            FlxHStack(alignment: .center, spacing: 12) {
                FlxHStack(spacing: 8) {
                    flxIcon("power.circle", 13.5, .regular, palette.textSecondary)
                        .flxFrame(width: 18)
                    FlxVStack(alignment: .leading, spacing: 2) {
                        flxText(localeStore.ui("settings.launch_at_login"), 13, .medium, palette.textPrimary)
                        flxText(localeStore.ui("settings.launch_at_login_hint"), 11, .regular, palette.textTertiary)
                            .flxLineLimit(1)
                    }
                }
                Spacer(minLength: 12)
                CraftToggleSwitch(
                    isOn: viewModel.launchAtLoginEnabled,
                    activeColor: palette.accent,
                    palette: palette
                ) { next in
                    viewModel.requestLaunchAtLoginFromUI(next)
                    if viewModel.launchAtLoginStatusMessage == nil && viewModel.permissionCenter.activePrePrompt == nil {
                        flashSavedBadge()
                    }
                }
            }
            if let statusMsg = viewModel.launchAtLoginStatusMessage, !statusMsg.isEmpty {
                flxText(statusMsg, 11, .regular, palette.statusAmber)
                    .flxPad(.leading, 26)
                    .flxFixed(horizontal: false, vertical: true)
            }
        }
        .flxPad(flxEdge(16, 11)))
    }

    private var autoRefreshRow: AnyView {
        AnyView(FlxHStack(alignment: .center, spacing: 12) {
            FlxHStack(spacing: 8) {
                flxIcon("arrow.triangle.2.circlepath", 13.5, .regular, palette.textSecondary)
                    .flxFrame(width: 18)
                FlxVStack(alignment: .leading, spacing: 2) {
                    flxText(localeStore.ui("settings.auto_refresh_subs"), 13, .medium, palette.textPrimary)
                    flxText(localeStore.ui("settings.auto_refresh_subs_hint"), 11, .regular, palette.textTertiary)
                        .flxLineLimit(1)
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
        .flxPad(flxEdge(16, 11)))
    }

    private var feedbackRow: AnyView {
        AnyView(FlxHStack(alignment: .center, spacing: 12) {
            FlxHStack(spacing: 8) {
                flxIcon("bubble.left.and.exclamationmark.bubble.right", 13.5, .regular, palette.textSecondary)
                    .flxFrame(width: 18)
                FlxVStack(alignment: .leading, spacing: 2) {
                    flxText(localeStore.ui("settings.feedback"), 13, .medium, palette.textPrimary)
                    flxText(localeStore.ui("settings.feedback_hint"), 11, .regular, palette.textTertiary)
                        .flxLineLimit(1)
                }
            }
            Spacer(minLength: 12)
            CraftBorderedButton(
                title: localeStore.ui("settings.feedback_open"),
                systemImage: "paperplane",
                height: 28,
                horizontalPadding: 11,
                palette: palette
            ) {
                viewModel.openFeedbackSheet(fromPendingCrash: false)
            }
        }
        .flxPad(flxEdge(16, 11)))
    }

    private var advancedCard: AnyView {
        AnyView(DisclosureGroup(
            isExpanded: Binding(
                get: { viewModel.advancedExpanded },
                set: { viewModel.setAdvancedExpanded($0) }
            )
        ) {
            FlxVStack(spacing: 0) {
                Rectangle().fill(palette.hairline).flxFrame(height: 0.5).flxPad(.top, 10)
                FlxHStack {
                    flxText(localeStore.ui("settings.sysproxy_state"), 12.5, .medium, palette.textPrimary)
                    Spacer()
                    FlxHStack(spacing: 6) {
                        CraftStatusDot(color: viewModel.isSysProxyEnabled ? palette.statusGreen : palette.textTertiary, size: 6)
                        flxText(localeStore.ui(viewModel.isSysProxyEnabled ? "settings.sysproxy_on" : "settings.sysproxy_off"), 12, .regular, palette.textSecondary)
                    }
                }
                .flxFrame(height: 42)
                Rectangle().fill(palette.hairline).flxFrame(height: 0.5)
                FlxHStack {
                    flxText(localeStore.ui("settings.local_proxy"), 12.5, .medium, palette.textPrimary)
                    Spacer()
                    flxText(viewModel.status?.mixedListen ?? "—", 12, .regular, palette.textSecondary, .monospaced)
                        .ltrTechnicalField()
                }
                .flxFrame(height: 42)
                Rectangle().fill(palette.hairline).flxFrame(height: 0.5)
                FlxHStack {
                    flxText(localeStore.ui("settings.dns_health"), 12.5, .medium, palette.textPrimary)
                    Spacer()
                    FlxHStack(spacing: 6) {
                        CraftStatusDot(color: dnsHealthDotColor, size: 6)
                        flxText(dnsHealthLabel, 12, .regular, palette.textSecondary)
                    }
                }
                .flxFrame(height: 42)
                if let healthy = viewModel.status?.healthyCount, let quarantined = viewModel.status?.quarantinedCount, (healthy + quarantined) > 0 {
                    Rectangle().fill(palette.hairline).flxFrame(height: 0.5)
                    FlxHStack {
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
                    .flxFrame(height: 42)
                }
            }
            .flxPad(.top, 2)
        } label: {
            FlxHStack(spacing: 8) {
                flxText(localeStore.ui("settings.advanced"), 13, .medium, palette.textPrimary)
                Spacer()
                flxText(localeStore.ui("settings.advanced_hint"), 11.5, .regular, palette.textTertiary)
            }
            .flxShapeRect()
        }
        .flxPad(flxEdge(16, 12))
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
