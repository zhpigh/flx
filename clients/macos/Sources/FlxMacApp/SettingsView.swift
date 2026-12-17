// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Page 4 (`Settings`): Six-app unified section order (`sovereign.prefs.v1`):
/// 1. General (Language & Appearance)
/// 2. AI & Models (Wave 46 `sovereign.brain.v1` reserved entry)
/// 3. System Permissions (`sovereign.permissions.v1`)
/// 4. Feedback & Suggestions (`sovereign.feedback.v1`)
/// 5. flx Preferences (Launch at Login & Subscription auto-refresh)
/// 6. Advanced (collapsed by default)
struct SettingsView: View {
    private static let priorityLanguageOrder: [String] = [
        "zh-Hans", "zh-Hant", "en", "ja", "ko", "de", "fr", "es"
    ]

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
        if pref.lowercased() == "system" { return followSystemLabel }
        return localeStore.entry(for: pref)?.endonym ?? pref
    }

    private func selectLocale(_ next: String) {
        guard localeStore.preference.caseInsensitiveCompare(next) != .orderedSame else { return }
        Task {
            await viewModel.setLocalePreference(next)
            flashSavedBadge()
        }
    }

    private func langMenuItem(_ title: String, code: String) -> AnyView {
        let selected = localeStore.preference.caseInsensitiveCompare(code) == .orderedSame
        return AnyView(Button {
            selectLocale(code)
        } label: {
            if selected { Label(title, systemImage: "checkmark") } else { Text(title) }
        })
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

                // 1. General (Language & Appearance)
                generalCard
                // 2. AI & Models (Wave 46 placeholder)
                aiModelsCard
                // 3. System Permissions (sovereign.permissions.v1)
                FlxPermissionsUI.settingsSection(
                    viewModel: viewModel,
                    localeStore: localeStore,
                    palette: palette
                )
                // 4. Feedback & Suggestions (sovereign.feedback.v1)
                feedbackCard
                // 5. Product-Specific (flx)
                productSettingsCard
                // 6. Advanced (collapsed by default)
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

    private func sectionCard(titleKey: String, _ rows: [AnyView]) -> AnyView {
        var stacked: [AnyView] = []
        for idx in 0..<rows.count {
            if idx > 0 { stacked.append(hairlineDivider) }
            stacked.append(rows[idx])
        }
        return FlxVStack(alignment: .leading, spacing: 8) {
            flxText(localeStore.ui(titleKey), 11.5, .medium, palette.textSecondary)
                .flxPad(.leading, 4)
            flxVList(spacing: 0, stacked)
                .craftElevatedCard(palette: palette, cornerRadius: 12)
        }
    }

    private var generalCard: AnyView {
        sectionCard(titleKey: "settings.general", [themeRow, languageRow])
    }

    private func labeledRow(
        icon: String,
        titleKey: String,
        hintKey: String? = nil,
        wrapHint: Bool = false,
        trailing: AnyView
    ) -> AnyView {
        FlxHStack(alignment: .center, spacing: 12) {
            FlxHStack(spacing: 8) {
                flxIcon(icon, 13.5, .regular, palette.textSecondary).flxFrame(width: 18)
                if let hintKey {
                    let hint = flxText(localeStore.ui(hintKey), 11, .regular, palette.textTertiary)
                    FlxVStack(alignment: .leading, spacing: 2) {
                        flxText(localeStore.ui(titleKey), 13, .medium, palette.textPrimary)
                        wrapHint ? hint.flxFixed(horizontal: false, vertical: true) : hint.flxLineLimit(1)
                    }
                } else {
                    flxText(localeStore.ui(titleKey), 13, .medium, palette.textPrimary)
                }
            }
            Spacer(minLength: 12)
            trailing
        }
    }

    private var aiModelsCard: AnyView {
        let badge = flxText(localeStore.ui("settings.coming_soon"), 11, .medium, palette.textSecondary)
            .flxLineLimit(1)
            .flxPad(.horizontal, 8)
            .flxFrame(height: 22)
            .craftCapsuleSurface(fill: palette.badgeFill, border: palette.badgeBorder, lineWidth: 0.5)
        let row = labeledRow(
            icon: "cpu",
            titleKey: "settings.ai_models_title",
            hintKey: "settings.ai_models_hint",
            wrapHint: true,
            trailing: badge
        ).flxPad(flxEdge(16, 11))
        return sectionCard(titleKey: "settings.ai_models", [row])
    }

    private var feedbackCard: AnyView {
        sectionCard(titleKey: "settings.feedback_section", [feedbackRow])
    }

    private var productSettingsCard: AnyView {
        sectionCard(titleKey: "settings.product_section", [launchAtLoginRow, autoRefreshRow])
    }

    private var hairlineDivider: AnyView {
        flxDivider(palette.hairline).flxPad(.horizontal, 16)
    }

    private var themeRow: AnyView {
        labeledRow(
            icon: "circle.lefthalf.filled",
            titleKey: "prefs.theme",
            trailing: CraftSegmentedControl(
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
        )
        .flxPad(.horizontal, 16)
        .flxFrame(height: 52)
    }

    private var languageRow: AnyView {
        let picker = FlxHStack(spacing: 8) {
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
        return labeledRow(icon: "globe", titleKey: "prefs.language", trailing: picker)
            .flxPad(.horizontal, 16)
            .flxFrame(height: 48)
    }

    private var launchAtLoginRow: AnyView {
        FlxVStack(alignment: .leading, spacing: 4) {
            labeledRow(
                icon: "power.circle",
                titleKey: "settings.launch_at_login",
                hintKey: "settings.launch_at_login_hint",
                trailing: CraftToggleSwitch(
                    isOn: viewModel.launchAtLoginEnabled,
                    activeColor: palette.accent,
                    palette: palette
                ) { next in
                    viewModel.requestLaunchAtLoginFromUI(next)
                    if viewModel.launchAtLoginStatusMessage == nil && viewModel.permissionCenter.activePrePrompt == nil {
                        flashSavedBadge()
                    }
                }
            )
            if let statusMsg = viewModel.launchAtLoginStatusMessage, !statusMsg.isEmpty {
                flxText(statusMsg, 11, .regular, palette.statusAmber)
                    .flxPad(.leading, 26)
                    .flxFixed(horizontal: false, vertical: true)
            }
        }
        .flxPad(flxEdge(16, 11))
    }

    private var autoRefreshRow: AnyView {
        labeledRow(
            icon: "arrow.triangle.2.circlepath",
            titleKey: "settings.auto_refresh_subs",
            hintKey: "settings.auto_refresh_subs_hint",
            trailing: CraftToggleSwitch(
                isOn: viewModel.autoRefreshSubscriptionsEnabled,
                activeColor: palette.accent,
                palette: palette
            ) { next in
                viewModel.setAutoRefreshSubscriptions(next)
                flashSavedBadge()
            }
        )
        .flxPad(flxEdge(16, 11))
    }

    private var feedbackRow: AnyView {
        labeledRow(
            icon: "bubble.left.and.exclamationmark.bubble.right",
            titleKey: "settings.feedback",
            hintKey: "settings.feedback_hint",
            trailing: AnyView(CraftBorderedButton(
                title: localeStore.ui("settings.feedback_open"),
                systemImage: "paperplane",
                height: 28,
                horizontalPadding: 11,
                palette: palette
            ) {
                viewModel.openFeedbackSheet(fromPendingCrash: false)
            })
        )
        .flxPad(flxEdge(16, 11))
    }

    private var advancedCard: AnyView {
        AnyView(DisclosureGroup(
            isExpanded: Binding(
                get: { viewModel.advancedExpanded },
                set: { viewModel.setAdvancedExpanded($0) }
            )
        ) {
            FlxVStack(spacing: 0) {
                flxDivider(palette.hairline).flxPad(.top, 10)
                FlxHStack {
                    flxText(localeStore.ui("settings.sysproxy_state"), 12.5, .medium, palette.textPrimary)
                    Spacer()
                    FlxHStack(spacing: 6) {
                        CraftStatusDot(color: viewModel.isSysProxyEnabled ? palette.statusGreen : palette.textTertiary, size: 6)
                        flxText(localeStore.ui(viewModel.isSysProxyEnabled ? "settings.sysproxy_on" : "settings.sysproxy_off"), 12, .regular, palette.textSecondary)
                    }
                }
                .flxFrame(height: 42)
                flxDivider(palette.hairline)
                FlxHStack {
                    flxText(localeStore.ui("settings.local_proxy"), 12.5, .medium, palette.textPrimary)
                    Spacer()
                    flxText(viewModel.status?.mixedListen ?? "—", 12, .regular, palette.textSecondary, .monospaced)
                        .ltrTechnicalField()
                }
                .flxFrame(height: 42)
                flxDivider(palette.hairline)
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
                    flxDivider(palette.hairline)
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
        let rank: [String: Int] = Dictionary(uniqueKeysWithValues: Self.priorityLanguageOrder.enumerated().map { ($1.lowercased(), $0) })
        return bundled.sorted { lhs, rhs in
            let rl = rank[lhs.code.lowercased()] ?? Int.max
            let rr = rank[rhs.code.lowercased()] ?? Int.max
            if rl != rr { return rl < rr }
            return lhs.code < rhs.code
        }
    }

    private func flashSavedBadge() {
        showSavedIndicator = true
        Task {
            try? await Task.sleep(nanoseconds: 1_800_000_000)
            await MainActor.run { showSavedIndicator = false }
        }
    }
}
