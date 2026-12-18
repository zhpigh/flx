// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Page 4 (`Settings`): Six-app unified Dual-Iceberg section order (`sovereign.dual-iceberg.v1`):
/// 1. General (Language & Appearance — physically isolated to `apps/flx/config.json`, optional manual sync)
/// 2. AI & Models (Wave 48 `sovereign.brain.v1`)
/// 3. System Permissions (`sovereign.permissions.v1`)
/// 4. Feedback & Suggestions (`sovereign.feedback.v1`)
/// 5. flx Preferences (20% high-frequency L1 controls only)
/// 6. Customized (L2 — hidden when 0 overrides)
/// 7. Advanced (collapsed by default: diagnostics, config file, Activity Log & Time Machine)
/// + Quiet bottom `⌘K` light entry
struct SettingsView: View {
    private static let priorityLanguageOrder: [String] = ["zh-Hans", "zh-Hant", "en", "ja", "ko", "de", "fr", "es"]

    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore

    @State private var showSavedIndicator: Bool = false
    @State private var isLanguageMenuHovered: Bool = false

    private var palette: FlxCraftPalette { FlxCraftPalette.resolve(themeController.resolvedTheme) }
    private var followSystemLabel: String {
        localeStore.ui("prefs.language.follow_system", params: ["lang": localeStore.detectedSystemEndonym])
    }
    private var selectedLanguageLabel: String {
        let pref = localeStore.preference
        return pref.lowercased() == "system" ? followSystemLabel : (localeStore.entry(for: pref)?.endonym ?? pref)
    }

    private func selectLocale(_ next: String) {
        guard localeStore.preference.caseInsensitiveCompare(next) != .orderedSame else { return }
        flxTask { await viewModel.setLocalePreference(next); flashSavedBadge() }
    }

    private func langMenuItem(_ title: String, code: String) -> AnyView {
        let selected = localeStore.preference.caseInsensitiveCompare(code) == .orderedSame
        return AnyView(Button { selectLocale(code) } label: {
            if selected { Label(title, systemImage: "checkmark") } else { Text(title) }
        })
    }

    var body: AnyView {
        let p = palette
        var hdr: [AnyView] = [
            flxText(localeStore.ui("settings.title"), 22, .semibold, p.textPrimary).flxTrack(-0.35),
            flxSpacer()
        ]
        if showSavedIndicator {
            hdr.append(flxHList(spacing: 5, [
                flxIcon("checkmark", 10.5, .semibold, p.statusGreen),
                flxText(localeStore.ui("pair.done"), 11.5, .medium, p.textSecondary)
            ]).flxPad(.horizontal, 10).flxFrame(height: 24).craftCapsuleSurface(fill: p.cardSurface, border: p.cardBorder, lineWidth: 0.5))
        }
        var sections: [AnyView] = [
            flxHList(alignment: .center, spacing: 8, hdr),
            generalCard,
            aiModelsCard,
            FlxPermissionsUI.settingsSection(viewModel: viewModel, localeStore: localeStore, palette: p),
            feedbackCard,
            productSettingsCard
        ]
        if let customized = IcebergSettingsUI.customizedSection(viewModel: viewModel, localeStore: localeStore, palette: p) {
            sections.append(customized)
        }
        sections.append(advancedCard)
        sections.append(IcebergSettingsUI.cmdKFooter(viewModel: viewModel, localeStore: localeStore, palette: p))
        return flxScroll(.vertical, indicators: false, flxVList(alignment: .leading, spacing: 20, sections)
            .flxFlexFrame(maxWidth: 660, alignment: .leading).flxPad(flxEdge(32, 28)).flxFlexFrame(maxWidth: .infinity, alignment: .leading))
        .flxFillBg(p.stage)
        .flxOnAppear {
            localeStore.ensureFullArchiveLoaded()
            viewModel.refreshPermissions()
            flxTask { await viewModel.refreshIcebergConfig() }
        }
    }

    @inline(never)
    private func sectionCard(titleKey: String, _ rows: [AnyView]) -> AnyView {
        let p = palette
        var stacked: [AnyView] = []
        for idx in 0..<rows.count {
            if idx > 0 { stacked.append(flxDivider(p.hairline).flxPad(.horizontal, 16)) }
            stacked.append(rows[idx])
        }
        return flxVList(alignment: .leading, spacing: 8, [
            flxText(localeStore.ui(titleKey), 11.5, .medium, p.textSecondary).flxPad(.leading, 4),
            flxVList(spacing: 0, stacked).craftElevatedCard(palette: p, cornerRadius: 12)
        ])
    }

    private var generalCard: AnyView { sectionCard(titleKey: "settings.general", [themeRow, languageRow, syncOthersRow]) }
    private var aiModelsCard: AnyView { FlxBrainSettingsUI.settingsSection(viewModel: viewModel, localeStore: localeStore, palette: palette) }
    private var feedbackCard: AnyView { sectionCard(titleKey: "settings.feedback_section", [feedbackRow]) }
    private var productSettingsCard: AnyView { sectionCard(titleKey: "settings.product_section", [routingModeRow, launchAtLoginRow, autoRefreshRow]) }

    @inline(never)
    private func labeledRow(icon: String, titleKey: String, hintKey: String? = nil, trailing: AnyView) -> AnyView {
        let p = palette
        let textPart: AnyView = hintKey.map { hk in
            flxVList(alignment: .leading, spacing: 2, [
                flxText(localeStore.ui(titleKey), 13, .medium, p.textPrimary),
                flxText(localeStore.ui(hk), 11, .regular, p.textTertiary).flxLineLimit(1)
            ])
        } ?? flxText(localeStore.ui(titleKey), 13, .medium, p.textPrimary)
        return flxHList(alignment: .center, spacing: 12, [
            flxHList(spacing: 8, [flxIcon(icon, 13.5, .regular, p.textSecondary).flxFrame(width: 18), textPart]),
            flxSpacer(12), trailing
        ])
    }

    private var themeRow: AnyView {
        let all = ThemePreference.allCases
        return labeledRow(
            icon: "circle.lefthalf.filled", titleKey: "prefs.theme",
            trailing: flxSegmented(labels: all.map { localeStore.ui("prefs.theme.\($0.rawValue)") }, selected: all.firstIndex(of: themeController.preference) ?? 0, palette: palette) { sel in
                flxTask { await viewModel.setThemePreference(all[sel]); flashSavedBadge() }
            }
        ).flxPad(.horizontal, 16).flxFrame(height: 52)
    }

    private var languageRow: AnyView {
        let p = palette
        let picker = flxHList(spacing: 8, [
            flxText(selectedLanguageLabel, 12.5, .medium, p.textPrimary).flxLineLimit(1, trunc: .tail),
            flxIcon("chevron.up.chevron.down", 10, .medium, p.textSecondary)
        ])
        .flxPad(.horizontal, 10).flxFrame(height: 28)
        .craftBoxSurface(fill: isLanguageMenuHovered ? p.rowHoverFill : p.inputFill, border: p.cardBorder, radius: 7, lineWidth: 0.5)
        .overlay {
            Menu {
                langMenuItem(followSystemLabel, code: "system")
                Divider()
                ForEach(languageChoices) { entry in langMenuItem(entry.endonym, code: entry.code) }
            } label: { Color.clear }
            .menuStyle(.borderlessButton)
            .menuIndicator(.hidden)
            .flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .flxShapeRR(7).flxHover { isLanguageMenuHovered = $0 }
        return labeledRow(icon: "globe", titleKey: "prefs.language", trailing: picker).flxPad(.horizontal, 16).flxFrame(height: 48)
    }

    private var syncOthersRow: AnyView {
        let p = palette
        let st = viewModel.icebergState
        var rows: [AnyView] = [
            flxHList(alignment: .center, spacing: 10, [
                flxIcon("arrow.triangle.2.circlepath.circle", 13.5, .regular, p.textSecondary).flxFrame(width: 18),
                flxText(localeStore.ui("iceberg.prefs.sync_others"), 12.5, .regular, p.textSecondary),
                flxSpacer(),
                CraftBorderedButton(title: localeStore.ui("iceberg.prefs.sync_others"), height: 26, horizontalPadding: 10, palette: p) {
                    st.prefsSyncConfirmVisible.toggle(); st.prefsSyncNotice = nil; st.notifyChange()
                }
            ])
        ]
        if st.prefsSyncConfirmVisible {
            rows.append(flxHList(spacing: 8, [
                flxText(localeStore.ui("iceberg.prefs.sync_confirm"), 11.5, .regular, p.textSecondary).flxFixed(horizontal: false, vertical: true),
                flxSpacer(),
                CraftBorderedButton(title: localeStore.ui("iceberg.confirm.cancel"), height: 24, horizontalPadding: 9, palette: p) {
                    st.prefsSyncConfirmVisible = false; st.notifyChange()
                },
                CraftBorderedButton(title: localeStore.ui("iceberg.confirm.apply"), height: 24, horizontalPadding: 9, palette: p) {
                    _ = viewModel.syncPrefsToOtherApps()
                }
            ]).flxPad(.leading, 26))
        } else if let note = st.prefsSyncNotice, !note.isEmpty {
            rows.append(flxText(note, 11, .regular, p.textSecondary).flxPad(.leading, 26))
        }
        return flxVList(alignment: .leading, spacing: 8, rows).flxPad(flxEdge(16, 11))
    }

    private var routingModeRow: AnyView {
        let modes = RoutingMode.allCases
        let curStr = viewModel.icebergEffectiveValue(for: "routing.mode").stringValue ?? viewModel.globalPreferredMode.rawValue
        let curIdx = modes.firstIndex(where: { $0.rawValue == curStr }) ?? 0
        return labeledRow(
            icon: "arrow.triangle.branch", titleKey: "flx.cfg.routing.mode.label",
            trailing: flxSegmented(labels: modes.map { localeStore.ui("mode.\($0.rawValue)") }, selected: curIdx, palette: palette) { sel in
                let mode = modes[sel]
                flxTask {
                    await viewModel.requestIcebergSet(key: "routing.mode", value: .string(mode.rawValue), reason: "settings routing mode")
                    flashSavedBadge()
                }
            }
        ).flxPad(.horizontal, 16).flxFrame(height: 50)
    }

    private var launchAtLoginRow: AnyView {
        let p = palette
        var items: [AnyView] = [labeledRow(
            icon: "power.circle", titleKey: "settings.launch_at_login", hintKey: "settings.launch_at_login_hint",
            trailing: CraftToggleSwitch(isOn: viewModel.launchAtLoginEnabled, activeColor: p.accent, palette: p) { next in
                viewModel.requestLaunchAtLoginFromUI(next)
                if viewModel.launchAtLoginStatusMessage == nil && viewModel.permissionCenter.activePrePrompt == nil { flashSavedBadge() }
            }
        )]
        if let statusMsg = viewModel.launchAtLoginStatusMessage, !statusMsg.isEmpty {
            items.append(flxText(statusMsg, 11, .regular, p.statusAmber).flxPad(.leading, 26).flxFixed(horizontal: false, vertical: true))
        }
        return flxVList(alignment: .leading, spacing: 4, items).flxPad(flxEdge(16, 11))
    }

    private var autoRefreshRow: AnyView {
        labeledRow(
            icon: "arrow.triangle.2.circlepath", titleKey: "settings.auto_refresh_subs", hintKey: "settings.auto_refresh_subs_hint",
            trailing: CraftToggleSwitch(isOn: viewModel.autoRefreshSubscriptionsEnabled, activeColor: palette.accent, palette: palette) { next in
                viewModel.setAutoRefreshSubscriptions(next); flashSavedBadge()
            }
        ).flxPad(flxEdge(16, 11))
    }

    private var feedbackRow: AnyView {
        labeledRow(
            icon: "bubble.left.and.exclamationmark.bubble.right", titleKey: "settings.feedback", hintKey: "settings.feedback_hint",
            trailing: CraftBorderedButton(title: localeStore.ui("settings.feedback_open"), systemImage: "paperplane", height: 28, horizontalPadding: 11, palette: palette) {
                viewModel.openFeedbackSheet(fromPendingCrash: false)
            }
        ).flxPad(flxEdge(16, 11))
    }

    private var advancedCard: AnyView {
        let p = palette
        let dnsState = viewModel.status?.dnsHealth?.state
        let dnsDot = (dnsState == "fallback_bootstrap" || dnsState == "probing_recovery") ? p.statusAmber : p.statusGreen
        let dnsLbl = localeStore.ui(dnsState == "fallback_bootstrap" ? "settings.dns_health.fallback" : (dnsState == "probing_recovery" ? "settings.dns_health.recovering" : "settings.dns_health.healthy"))
        func advRow(_ key: String, _ right: AnyView) -> AnyView {
            flxHList(spacing: 8, [flxText(localeStore.ui(key), 12.5, .medium, p.textPrimary), flxSpacer(), right]).flxFrame(height: 42)
        }
        var rows: [AnyView] = [
            flxDivider(p.hairline).flxPad(.top, 10),
            advRow("settings.sysproxy_state", flxHList(spacing: 6, [
                CraftStatusDot(color: viewModel.isSysProxyEnabled ? p.statusGreen : p.textTertiary, size: 6),
                flxText(localeStore.ui(viewModel.isSysProxyEnabled ? "settings.sysproxy_on" : "settings.sysproxy_off"), 12, .regular, p.textSecondary)
            ])),
            flxDivider(p.hairline),
            advRow("settings.local_proxy", flxText(viewModel.status?.mixedListen ?? "—", 12, .regular, p.textSecondary, .monospaced).ltrTechnicalField()),
            flxDivider(p.hairline),
            advRow("settings.dns_health", flxHList(spacing: 6, [CraftStatusDot(color: dnsDot, size: 6), flxText(dnsLbl, 12, .regular, p.textSecondary)])),
            flxDivider(p.hairline),
            advRow("liveconn.open_entry", CraftBorderedButton(
                title: localeStore.ui("liveconn.open_entry"),
                systemImage: "arrow.left.arrow.right", height: 26, horizontalPadding: 10, palette: p
            ) { viewModel.openLiveConnectionsSheet() })
        ]
        if let healthy = viewModel.status?.healthyCount, let quarantined = viewModel.status?.quarantinedCount, (healthy + quarantined) > 0 {
            rows.append(flxDivider(p.hairline))
            rows.append(advRow("settings.node_health", flxText(localeStore.ui("settings.node_health_summary", params: ["healthy": "\(healthy)", "quarantined": "\(quarantined)"]), 12, .regular, p.textSecondary)))
        }
        rows.append(contentsOf: IcebergSettingsUI.advancedIcebergRows(viewModel: viewModel, localeStore: localeStore, palette: p))
        let open = viewModel.advancedExpanded
        let header = _flxPlainBtn(flxHList(spacing: 8, [
            flxIcon(open ? "chevron.down" : "chevron.right", 10, .medium, p.textSecondary),
            flxText(localeStore.ui("settings.advanced"), 13, .medium, p.textPrimary),
            flxSpacer(),
            flxText(localeStore.ui("settings.advanced_hint"), 11.5, .regular, p.textTertiary)
        ]).flxShapeRect()) { viewModel.setAdvancedExpanded(!open) }
        var cardItems: [AnyView] = [header]
        if open { cardItems.append(flxVList(spacing: 0, rows).flxPad(.top, 2)) }
        return flxVList(alignment: .leading, spacing: 0, cardItems).flxPad(flxEdge(16, 12)).craftElevatedCard(palette: p, cornerRadius: 12)
    }

    private var languageChoices: [GlobalLocaleEntry] {
        var bundled: [GlobalLocaleEntry] = []
        for entry in localeStore.entries where entry.packFile != nil { bundled.append(entry) }
        let pref = localeStore.preference
        if pref.lowercased() != "system",
           !bundled.contains(where: { $0.code.caseInsensitiveCompare(pref) == .orderedSame }),
           let selectedEntry = localeStore.entry(for: pref) { bundled.insert(selectedEntry, at: 0) }
        func rank(_ code: String) -> Int {
            let low = code.lowercased()
            for (i, pr) in Self.priorityLanguageOrder.enumerated() where pr.lowercased() == low { return i }
            return Int.max
        }
        for i in 1..<bundled.count {
            var j = i
            while j > 0 {
                let ra = rank(bundled[j].code), rb = rank(bundled[j - 1].code)
                if ra < rb || (ra == rb && bundled[j].code < bundled[j - 1].code) { bundled.swapAt(j, j - 1); j -= 1 } else { break }
            }
        }
        return bundled
    }

    private func flashSavedBadge() {
        showSavedIndicator = true
        flxTask {
            try? await Task.sleep(nanoseconds: 1_800_000_000)
            await MainActor.run { showSavedIndicator = false }
        }
    }
}
