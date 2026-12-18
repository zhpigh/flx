// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Page 4 (`Settings`): Six-app unified left 7-section fixed sidebar + right scrollable content
/// (`sovereign.dual-iceberg.v1` §1.1, Strategy B pure monochrome, zero system-blue controls).
struct SettingsView: View {
    private static let priorityLanguageOrder: [String] = ["zh-Hans", "zh-Hant", "en", "ja", "ko", "de", "fr", "es"]
    private static let sidebarWidth: CGFloat = 196

    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore

    @State private var showSavedIndicator: Bool = false
    @State private var isLanguageMenuHovered: Bool = false
    @State private var hoveredSidebarId: String? = nil

    private var palette: FlxCraftPalette { FlxCraftPalette.resolve(themeController.resolvedTheme) }
    private var activeSection: SettingsSection {
        let sec = viewModel.activeSettingsSection
        return (sec == .customized && !viewModel.icebergState.hasCustomizedOverrides) ? .general : sec
    }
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
        return flxHList(spacing: 0, [
            settingsSidebar(p),
            Rectangle().fill(p.hairline).flxFrame(width: 1).flxFlexFrame(maxHeight: .infinity),
            rightContentStage(p)
        ])
        .flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity).flxFillBg(p.stage)
        .flxOnAppear {
            localeStore.ensureFullArchiveLoaded()
            viewModel.icebergState.reconcileActiveSettingsSection()
            viewModel.refreshPermissions()
            flxTask { await viewModel.refreshIcebergConfig() }
        }
    }

    // MARK: - Right Independent Scrollable Content Stage

    private func rightContentStage(_ p: FlxCraftPalette) -> AnyView {
        var hdr: [AnyView] = [flxText(localeStore.ui(activeSection.titleKey), 20, .semibold, p.textPrimary).flxTrack(-0.3), flxSpacer()]
        if showSavedIndicator {
            hdr.append(flxHList(spacing: 5, [
                CraftStatusDot(color: p.statusGreen, size: 5.5),
                flxText(localeStore.ui("iceberg.status.applied"), 11.5, .medium, p.textSecondary)
            ]).flxPad(.horizontal, 10).flxFrame(height: 24).craftCapsuleSurface(fill: p.cardSurface, border: p.cardBorder, lineWidth: 0.5))
        }
        return flxScroll(.vertical, indicators: false,
            flxVList(alignment: .leading, spacing: 18, [flxHList(alignment: .center, spacing: 8, hdr), activeSectionContent(p)])
                .flxFlexFrame(maxWidth: 660, alignment: .leading)
                .flxPad(EdgeInsets(top: 34, leading: 28, bottom: 28, trailing: 28))
                .flxFlexFrame(maxWidth: .infinity, alignment: .leading)
        ).flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity).flxFillBg(p.stage)
    }

    /// Strict 7-section dispatch in exact `sovereign.dual-iceberg.v1` order.
    private func activeSectionContent(_ p: FlxCraftPalette) -> AnyView {
        switch activeSection {
        case .general: return generalCard
        case .aiModels: return aiModelsCard
        case .permissions: return FlxPermissionsUI.settingsSection(viewModel: viewModel, localeStore: localeStore, palette: p)
        case .feedback: return feedbackCard
        case .product: return productSettingsCard
        case .customized: return IcebergSettingsUI.customizedSection(viewModel: viewModel, localeStore: localeStore, palette: p) ?? generalCard
        case .advanced: return advancedCard
        }
    }

    // MARK: - Left Fixed 7-Section Sidebar (Strategy B Pure Monochrome)

    private func settingsSidebar(_ p: FlxCraftPalette) -> AnyView {
        var navRows: [AnyView] = []
        for section in viewModel.visibleSettingsSections {
            navRows.append(sidebarItemButton(section, palette: p))
            if section == .advanced && viewModel.advancedExpanded {
                navRows.append(contentsOf: advancedSidebarSubItems(p))
            }
        }
        return flxVList(alignment: .leading, spacing: 0, [
            flxText(localeStore.ui("settings.title"), 14, .semibold, p.textPrimary).flxTrack(-0.2)
                .flxPad(EdgeInsets(top: 38, leading: 16, bottom: 12, trailing: 16)),
            flxScroll(.vertical, indicators: false, flxVList(alignment: .leading, spacing: 3, navRows).flxPad(.horizontal, 10))
                .flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity),
            flxDivider(p.hairline).flxPad(.horizontal, 14),
            IcebergSettingsUI.cmdKFooter(viewModel: viewModel, localeStore: localeStore, palette: p)
                .flxPad(EdgeInsets(top: 6, leading: 8, bottom: 10, trailing: 8))
        ]).flxFrame(width: Self.sidebarWidth).flxFlexFrame(maxHeight: .infinity).flxFillBg(p.listColumn)
    }

    private func sidebarItemButton(_ section: SettingsSection, palette p: FlxCraftPalette) -> AnyView {
        let isSelected = activeSection == section && !(section == .advanced && viewModel.icebergState.isAuditPanelExpanded)
        let isHovered = hoveredSidebarId == section.rawValue
        let fg: Color = isSelected ? p.chipActiveText : (isHovered ? p.textPrimary : p.textSecondary)
        var row: [AnyView] = [
            flxIcon(section.symbolName, 13, isSelected ? .semibold : .regular, fg).flxFrame(width: 17, alignment: .center),
            flxText(localeStore.ui(section.titleKey), 12.5, isSelected ? .semibold : .medium, fg).flxLineLimit(1),
            flxSpacer(4)
        ]
        if section == .customized {
            row.append(
                flxText("\(viewModel.icebergState.customizedCount)", 10.5, .semibold, isSelected ? p.chipActiveText : p.textSecondary, .monospaced)
                    .flxPad(.horizontal, 6).flxFrame(height: 18)
                    .craftCapsuleSurface(fill: isSelected ? p.chipActiveText.opacity(0.18) : p.badgeFill, border: isSelected ? p.chipActiveText.opacity(0.26) : p.badgeBorder, lineWidth: 0.5)
            )
        } else if section == .advanced {
            row.append(flxIcon(viewModel.advancedExpanded ? "chevron.down" : "chevron.right", 9.5, .semibold, fg))
        }
        return _flxPlainBtn(
            flxHList(spacing: 8, row).flxFlexFrame(maxWidth: .infinity, alignment: .leading)
                .flxPad(.horizontal, 10).flxFrame(height: 34)
                .craftBg(isSelected ? p.chipActiveFill : (isHovered ? p.rowHoverFill : .clear), radius: 8).flxShapeRR(8)
        ) {
            if section == .advanced { viewModel.toggleAdvancedSidebarSection() }
            else { viewModel.selectSettingsSection(section) }
        }
        .flxHover { hoveredSidebarId = $0 ? section.rawValue : (hoveredSidebarId == section.rawValue ? nil : hoveredSidebarId) }
    }

    private func advancedSidebarSubItems(_ p: FlxCraftPalette) -> [AnyView] {
        let st = viewModel.icebergState
        var subs: [(String, String, Bool, () -> Void)] = [
            ("adv.open_cfg", localeStore.ui("iceberg.adv.open_config"), false, { IcebergSettingsUI.revealConfigFile(viewModel: viewModel, localeStore: localeStore) }),
            ("adv.audit_log", localeStore.ui("iceberg.adv.audit_log"), activeSection == .advanced && st.isAuditPanelExpanded, { viewModel.openSettings(section: .advanced, showAuditLog: true) }),
            ("adv.copy_cli", localeStore.ui(st.cliCopiedNotice ? "iceberg.adv.copied" : "iceberg.adv.copy_cli"), false, { IcebergSettingsUI.copyCliCommands(viewModel: viewModel) })
        ]
        if st.hasCustomizedOverrides {
            subs.append(("adv.reset_all", localeStore.ui("iceberg.l2.reset_all"), false, { flxTask { await viewModel.requestIcebergResetAll() } }))
        }
        return subs.map { id, title, sel, act in
            let hov = hoveredSidebarId == id
            return _flxPlainBtn(
                flxHList(spacing: 6, [flxText(title, 11.5, sel ? .semibold : .regular, (sel || hov) ? p.textPrimary : p.textSecondary).flxLineLimit(1), flxSpacer(0)])
                    .flxPad(.horizontal, 10).flxFrame(height: 27)
                    .craftBg(sel ? p.rowSelectedFill : (hov ? p.rowHoverFill : .clear), radius: 6).flxShapeRR(6).flxPad(.leading, 14),
                action: act
            ).flxHover { hoveredSidebarId = $0 ? id : (hoveredSidebarId == id ? nil : hoveredSidebarId) }
        }
    }

    // MARK: - Section Cards

    @inline(never)
    private func sectionCard(titleKey: String? = nil, _ rows: [AnyView]) -> AnyView {
        let p = palette
        var stacked: [AnyView] = []
        for idx in 0..<rows.count {
            if idx > 0 { stacked.append(flxDivider(p.hairline).flxPad(.horizontal, 16)) }
            stacked.append(rows[idx])
        }
        let card = flxVList(spacing: 0, stacked).craftElevatedCard(palette: p, cornerRadius: 12)
        guard let titleKey else { return card }
        return flxVList(alignment: .leading, spacing: 8, [flxText(localeStore.ui(titleKey), 11.5, .medium, p.textSecondary).flxPad(.leading, 4), card])
    }

    private var generalCard: AnyView { sectionCard([themeRow, languageRow, syncOthersRow]) }
    private var aiModelsCard: AnyView { FlxBrainSettingsUI.settingsSection(viewModel: viewModel, localeStore: localeStore, palette: palette) }
    private var feedbackCard: AnyView {
        AnyView(FeedbackFormView(viewModel: viewModel, themeController: themeController, localeStore: localeStore, embeddedInSettings: true))
    }
    private var productSettingsCard: AnyView {
        sectionCard([routingModeRow, activeNodeRow, liveConnectionsRow, launchAtLoginRow, autoRefreshRow])
    }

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
        ]).flxPad(.horizontal, 10).flxFrame(height: 28)
        .craftBoxSurface(fill: isLanguageMenuHovered ? p.rowHoverFill : p.inputFill, border: p.cardBorder, radius: 7, lineWidth: 0.5)
        .overlay {
            Menu {
                langMenuItem(followSystemLabel, code: "system")
                Divider()
                ForEach(languageChoices) { entry in langMenuItem(entry.endonym, code: entry.code) }
            } label: { Color.clear }
            .menuStyle(.borderlessButton).menuIndicator(.hidden).flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity)
        }.flxShapeRR(7).flxHover { isLanguageMenuHovered = $0 }
        return labeledRow(icon: "globe", titleKey: "prefs.language", trailing: picker).flxPad(.horizontal, 16).flxFrame(height: 48)
    }

    private var syncOthersRow: AnyView {
        let p = palette, st = viewModel.icebergState
        var rows: [AnyView] = [flxHList(alignment: .center, spacing: 10, [
            flxIcon("arrow.triangle.2.circlepath.circle", 13.5, .regular, p.textSecondary).flxFrame(width: 18),
            flxText(localeStore.ui("iceberg.prefs.sync_others"), 12.5, .regular, p.textSecondary),
            flxSpacer(),
            CraftBorderedButton(title: localeStore.ui("iceberg.prefs.sync_others"), height: 26, horizontalPadding: 10, palette: p) {
                st.prefsSyncConfirmVisible.toggle(); st.prefsSyncNotice = nil; st.notifyChange()
            }
        ])]
        if st.prefsSyncConfirmVisible {
            rows.append(flxHList(spacing: 8, [
                flxText(localeStore.ui("iceberg.prefs.sync_confirm"), 11.5, .regular, p.textSecondary).flxFixed(horizontal: false, vertical: true),
                flxSpacer(),
                CraftBorderedButton(title: localeStore.ui("iceberg.confirm.cancel"), height: 24, horizontalPadding: 9, palette: p) { st.prefsSyncConfirmVisible = false; st.notifyChange() },
                CraftBorderedButton(title: localeStore.ui("iceberg.confirm.apply"), height: 24, horizontalPadding: 9, palette: p) { _ = viewModel.syncPrefsToOtherApps() }
            ]).flxPad(.leading, 26))
        } else if let note = st.prefsSyncNotice, !note.isEmpty {
            rows.append(flxText(note, 11, .regular, p.textSecondary).flxPad(.leading, 26))
        }
        return flxVList(alignment: .leading, spacing: 8, rows).flxPad(flxEdge(16, 11))
    }

    private var routingModeRow: AnyView {
        let modes = RoutingMode.allCases
        let curStr = viewModel.icebergEffectiveValue(for: "routing.mode").stringValue ?? viewModel.globalPreferredMode.rawValue
        return labeledRow(
            icon: "arrow.triangle.branch", titleKey: "flx.cfg.routing.mode.label",
            trailing: flxSegmented(labels: modes.map { localeStore.ui("mode.\($0.rawValue)") }, selected: modes.firstIndex(where: { $0.rawValue == curStr }) ?? 0, palette: palette) { sel in
                flxTask { await viewModel.requestIcebergSet(key: "routing.mode", value: .string(modes[sel].rawValue), reason: "settings routing mode"); flashSavedBadge() }
            }
        ).flxPad(.horizontal, 16).flxFrame(height: 50)
    }

    private var activeNodeRow: AnyView {
        let p = palette
        let activeName = viewModel.routableUserNodes.isEmpty
            ? localeStore.ui("iceberg.val.auto")
            : viewModel.defaultExitDisplayName()
        return labeledRow(icon: "globe", titleKey: "flx.cfg.routing.exit_outbound.label", trailing: flxHList(spacing: 8, [
            flxText(activeName, 12, .medium, p.textSecondary).flxLineLimit(1),
            CraftBorderedButton(title: localeStore.ui("nav.nodes"), height: 26, horizontalPadding: 10, palette: p) { viewModel.selectPage(.connect) }
        ])).flxPad(.horizontal, 16).flxFrame(height: 48)
    }

    private var liveConnectionsRow: AnyView {
        labeledRow(icon: "arrow.left.arrow.right", titleKey: "liveconn.open_entry", trailing: CraftBorderedButton(
            title: localeStore.ui("liveconn.open_entry"), height: 26, horizontalPadding: 10, palette: palette
        ) { viewModel.openLiveConnectionsSheet() }).flxPad(.horizontal, 16).flxFrame(height: 48)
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

    private var advancedCard: AnyView {
        let p = palette, dnsState = viewModel.status?.dnsHealth?.state
        let dnsDot = (dnsState == "fallback_bootstrap" || dnsState == "probing_recovery") ? p.statusAmber : p.statusGreen
        let dnsLbl = localeStore.ui(dnsState == "fallback_bootstrap" ? "settings.dns_health.fallback" : (dnsState == "probing_recovery" ? "settings.dns_health.recovering" : "settings.dns_health.healthy"))
        func advRow(_ key: String, _ right: AnyView) -> AnyView {
            flxHList(spacing: 8, [flxText(localeStore.ui(key), 12.5, .medium, p.textPrimary), flxSpacer(), right]).flxFrame(height: 42)
        }
        var rows: [AnyView] = [
            advRow("settings.sysproxy_state", flxHList(spacing: 6, [
                CraftStatusDot(color: viewModel.isSysProxyEnabled ? p.statusGreen : p.textTertiary, size: 6),
                flxText(localeStore.ui(viewModel.isSysProxyEnabled ? "settings.sysproxy_on" : "settings.sysproxy_off"), 12, .regular, p.textSecondary)
            ])),
            flxDivider(p.hairline),
            advRow("settings.local_proxy", flxText(viewModel.status?.mixedListen ?? "—", 12, .regular, p.textSecondary, .monospaced).ltrTechnicalField()),
            flxDivider(p.hairline),
            advRow("settings.dns_health", flxHList(spacing: 6, [CraftStatusDot(color: dnsDot, size: 6), flxText(dnsLbl, 12, .regular, p.textSecondary)]))
        ]
        if let healthy = viewModel.status?.healthyCount, let quarantined = viewModel.status?.quarantinedCount, (healthy + quarantined) > 0 {
            rows.append(flxDivider(p.hairline))
            rows.append(advRow("settings.node_health", flxText(localeStore.ui("settings.node_health_summary", params: ["healthy": "\(healthy)", "quarantined": "\(quarantined)"]), 12, .regular, p.textSecondary)))
        }
        rows.append(contentsOf: IcebergSettingsUI.advancedIcebergRows(viewModel: viewModel, localeStore: localeStore, palette: p))
        let l3Rows: [AnyView] = viewModel.icebergState.specs.filter { $0.tier == .L3 }.map { spec in
            let curVal = viewModel.icebergEffectiveValue(for: spec.key)
            let trailing: AnyView = spec.valueType == .bool
                ? CraftToggleSwitch(isOn: curVal.boolValue ?? false, activeColor: p.accent, palette: p, compact: true) { next in
                    flxTask { await viewModel.requestIcebergSet(key: spec.key, value: .bool(next), reason: "advanced toggle"); flashSavedBadge() }
                }
                : CraftBorderedButton(title: viewModel.formatIcebergValue(curVal, spec: spec), height: 24, horizontalPadding: 9, palette: p) {
                    viewModel.openCommandPalette()
                    viewModel.icebergState.paletteExpandedKey = spec.key
                    viewModel.icebergState.paletteEditBuffer = curVal.stringValue ?? (curVal.uint64Value.map(String.init) ?? "")
                    viewModel.icebergState.notifyChange()
                }
            return flxHList(spacing: 8, [
                flxVList(alignment: .leading, spacing: 2, [
                    flxText(localeStore.ui(spec.labelKey), 12.5, .medium, p.textPrimary).flxLineLimit(1),
                    flxText(localeStore.ui(spec.descKey), 11, .regular, p.textTertiary).flxLineLimit(1)
                ]), flxSpacer(8), trailing
            ]).flxPad(flxEdge(16, 10))
        }
        return flxVList(alignment: .leading, spacing: 16, [
            flxVList(spacing: 0, rows).flxPad(flxEdge(16, 6)).craftElevatedCard(palette: p, cornerRadius: 12),
            sectionCard(titleKey: "iceberg.adv.more_options", l3Rows)
        ])
    }

    private var languageChoices: [GlobalLocaleEntry] {
        var bundled = localeStore.entries.filter { $0.packFile != nil }
        let pref = localeStore.preference
        if pref.lowercased() != "system",
           !bundled.contains(where: { $0.code.caseInsensitiveCompare(pref) == .orderedSame }),
           let selectedEntry = localeStore.entry(for: pref) { bundled.insert(selectedEntry, at: 0) }
        func rank(_ code: String) -> Int {
            Self.priorityLanguageOrder.firstIndex { $0.caseInsensitiveCompare(code) == .orderedSame } ?? Int.max
        }
        return bundled.sorted { let (ra, rb) = (rank($0.code), rank($1.code)); return ra != rb ? ra < rb : $0.code < $1.code }
    }

    private func flashSavedBadge() {
        showSavedIndicator = true
        flxTask { try? await Task.sleep(nanoseconds: 1_800_000_000); await MainActor.run { showSavedIndicator = false } }
    }
}
