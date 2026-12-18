// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// Standard standalone macOS Settings window (`760 × 520`, `⌘,` open, `Esc` close).
/// Strictly inherits live light/dark appearance (zero dark-mode white popups) and mounts
/// Settings-scoped overlays (`⌘K`, R2/R3 confirm, Dead-Man banner, Undo toast, Pre-Prompt, Brain Share).
struct SettingsWindowContent: View {
    @Environment(\.dismissWindow) private var dismissWindow
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore
    var openMainWindow: (() -> Void)? = nil
    var attachWindowZeroFouc: Bool = true

    private var palette: FlxCraftPalette { FlxCraftPalette.resolve(themeController.resolvedTheme) }

    var body: AnyView {
        let p = palette
        let layoutDir: LayoutDirection = localeStore.direction == .rtl ? .rightToLeft : .leftToRight
        var layers: [AnyView] = [
            AnyView(SettingsView(
                viewModel: viewModel,
                themeController: themeController,
                localeStore: localeStore,
                openMainWindow: openMainWindow
            ))
            .overlay(alignment: .top) {
                flxVList(spacing: 8, [
                    IcebergSettingsUI.deadManBannerOverlay(viewModel: viewModel, localeStore: localeStore, palette: p),
                    viewModel.activeToast.map { toast in
                        PageToastBannerView(toast: toast, palette: p) { viewModel.dismissToast() }
                            .flxPad(.top, 12).flxPad(.horizontal, 20).flxAny()
                    } ?? AnyView(EmptyView())
                ])
            }
            .overlay(alignment: .bottomTrailing) {
                IcebergSettingsUI.undoToastOverlay(viewModel: viewModel, localeStore: localeStore, palette: p)
            }
            .flxAny()
        ]
        if viewModel.icebergState.isCommandPalettePresented {
            layers.append(AnyView(IcebergCommandPaletteView(viewModel: viewModel, localeStore: localeStore, palette: p)))
        }
        if viewModel.icebergState.activeConfirmPrompt != nil {
            layers.append(IcebergSettingsUI.confirmModalOverlay(viewModel: viewModel, localeStore: localeStore, palette: p))
        }
        if viewModel.permissionCenter.activePrePrompt != nil {
            layers.append(FlxPermissionsUI.prePromptSheet(viewModel: viewModel, palette: p, localeStore: localeStore))
        }
        if viewModel.brainState.isShareModalPresented {
            layers.append(FlxBrainShareUI.modalOverlay(viewModel: viewModel, localeStore: localeStore, palette: p))
        }
        let escCloser = AnyView(
            Button("") { handleEscapeKey() }
                .keyboardShortcut(.escape, modifiers: [])
                .opacity(0).frame(width: 0, height: 0)
        )
        layers.append(escCloser)

        return flxZList(alignment: .center, layers)
            .ignoresSafeArea(.container, edges: .top)
            .flxFlexFrame(minWidth: 720, minHeight: 460)
            .flxFillBg(p.stage)
            .background { if attachWindowZeroFouc { WindowZeroFoucHelper(themeController: themeController) } }
            .environment(\.layoutDirection, layoutDir)
            .preferredColorScheme(themeController.preference.preferredColorScheme)
            .tint(p.accent)
            .flxOnAppear {
                viewModel.icebergState.isSettingsWindowPresented = true
                viewModel.icebergState.notifyChange()
            }
            .onDisappear { viewModel.closeSettingsWindow() }
            .flxAny()
    }

    private func handleEscapeKey() {
        if viewModel.icebergState.isCommandPalettePresented { viewModel.closeCommandPalette() }
        else if viewModel.icebergState.activeConfirmPrompt != nil { viewModel.cancelIcebergModal() }
        else if viewModel.brainState.isShareModalPresented { viewModel.dismissBrainShareModal() }
        else if viewModel.permissionCenter.activePrePrompt != nil { viewModel.permissionCenter.dismissPrePrompt() }
        else { viewModel.closeSettingsWindow(); dismissWindow(id: "settings") }
    }
}

/// Single-level 8-section macOS Settings content view (`Strategy B` pure monochrome,
/// zero nested sidebars, zero duplicate Advanced panels, single listen-port truth source).
struct SettingsView: View {
    private static let priorityLanguageOrder: [String] = ["zh-Hans", "zh-Hant", "en", "ja", "ko", "de", "fr", "es"]
    private static let sidebarWidth: CGFloat = 196

    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore
    var openMainWindow: (() -> Void)? = nil

    @State private var showSavedIndicator: Bool = false
    @State private var isLanguageMenuHovered: Bool = false
    @State private var hoveredSidebarId: String? = nil

    private var palette: FlxCraftPalette { FlxCraftPalette.resolve(themeController.resolvedTheme) }
    private var activeSection: SettingsSection { viewModel.activeSettingsSection }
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
            Rectangle().fill(p.hairline).flxFrame(width: 0.5).flxFlexFrame(maxHeight: .infinity),
            rightContentStage(p)
        ])
        .flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity).flxFillBg(p.stage)
        .flxOnAppear {
            localeStore.ensureFullArchiveLoaded()
            viewModel.refreshPermissions()
            flxTask { await viewModel.refreshIcebergConfig() }
            if activeSection == .activityLog { flxTask { await viewModel.refreshIcebergAudit() } }
        }
    }

    // MARK: - Right Independent Scrollable Content Stage

    private func rightContentStage(_ p: FlxCraftPalette) -> AnyView {
        var hdr: [AnyView] = [flxText(localeStore.ui(activeSection.titleKey), 20, .semibold, p.textPrimary).flxTrack(-0.3), flxSpacer()]
        if showSavedIndicator {
            hdr.append(flxHList(spacing: 5, [
                flxIcon("checkmark", 9.5, .semibold, p.textSecondary),
                flxText(localeStore.ui("iceberg.status.applied"), 11.5, .medium, p.textSecondary)
            ]).flxPad(.horizontal, 10).flxFrame(height: 24).craftCapsuleSurface(fill: p.cardSurface, border: p.cardBorder, lineWidth: 0.5))
        }
        return flxScroll(.vertical, indicators: false,
            flxVList(alignment: .leading, spacing: 18, [flxHList(alignment: .center, spacing: 8, hdr), activeSectionContent(p)])
                .flxFlexFrame(maxWidth: 580, alignment: .leading)
                .flxPad(EdgeInsets(top: 38, leading: 28, bottom: 28, trailing: 28))
                .flxFlexFrame(maxWidth: .infinity, alignment: .center)
        ).flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity).flxFillBg(p.stage)
    }

    /// Clean 8-section natural business dispatch.
    private func activeSectionContent(_ p: FlxCraftPalette) -> AnyView {
        switch activeSection {
        case .general: return generalCard
        case .proxyRouting:
            return SettingsExtraSectionsUI.proxyRoutingSection(
                viewModel: viewModel, localeStore: localeStore, palette: p, openMainWindow: openMainWindow, onSaved: flashSavedBadge
            )
        case .mesh:
            return SettingsExtraSectionsUI.meshSection(
                viewModel: viewModel, localeStore: localeStore, palette: p, openMainWindow: openMainWindow, onSaved: flashSavedBadge
            )
        case .aiModels: return aiModelsCard
        case .permissions: return FlxPermissionsUI.settingsSection(viewModel: viewModel, localeStore: localeStore, palette: p)
        case .activityLog: return IcebergSettingsUI.auditLogPanel(viewModel: viewModel, localeStore: localeStore, palette: p)
        case .feedback: return feedbackCard
        case .advanced: return advancedCard
        }
    }

    // MARK: - Single-Level 8-Section Sidebar (Strategy B Pure Monochrome)

    private func settingsSidebar(_ p: FlxCraftPalette) -> AnyView {
        let navRows = viewModel.visibleSettingsSections.map { sidebarItemButton($0, palette: p) }
        return flxVList(alignment: .leading, spacing: 0, [
            flxText(localeStore.ui("settings.title"), 14, .semibold, p.textPrimary).flxTrack(-0.2)
                .flxPad(EdgeInsets(top: 34, leading: 16, bottom: 10, trailing: 16)),
            flxScroll(.vertical, indicators: false, flxVList(alignment: .leading, spacing: 2, navRows).flxPad(.horizontal, 10))
                .flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity),
            flxDivider(p.hairline).flxPad(.horizontal, 14),
            IcebergSettingsUI.cmdKFooter(viewModel: viewModel, localeStore: localeStore, palette: p)
                .flxPad(EdgeInsets(top: 6, leading: 8, bottom: 10, trailing: 8))
        ]).flxFrame(width: Self.sidebarWidth).flxFlexFrame(maxHeight: .infinity).flxFillBg(p.listColumn)
    }

    private func sidebarItemButton(_ section: SettingsSection, palette p: FlxCraftPalette) -> AnyView {
        let isSelected = activeSection == section
        let isHovered = hoveredSidebarId == section.rawValue
        let title = localeStore.ui(section.titleKey)
        let fg: Color = isSelected ? p.sidebarSelectedText : (isHovered ? p.textPrimary : p.textSecondary)
        let row: [AnyView] = [
            flxIcon(section.symbolName, 13, isSelected ? .semibold : .regular, fg).flxFrame(width: 17, alignment: .center),
            flxText(title, 12.5, isSelected ? .semibold : .medium, fg).flxLineLimit(1),
            flxSpacer(4)
        ]
        return _flxPlainBtn(
            flxHList(spacing: 8, row).flxFlexFrame(maxWidth: .infinity, alignment: .leading)
                .flxPad(.horizontal, 10).flxFrame(height: 32)
                .craftBg(isSelected ? p.sidebarSelectedFill : (isHovered ? p.rowHoverFill : .clear), radius: 8).flxShapeRR(8)
        ) {
            viewModel.selectSettingsSection(section)
        }
        .flxA11yLabel(title)
        .flxHover { hoveredSidebarId = $0 ? section.rawValue : (hoveredSidebarId == section.rawValue ? nil : hoveredSidebarId) }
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

    /// General strictly contains 3 items: Appearance, Language, Launch at Login (`Sync to Other Apps` lives in `⌘K`).
    private var generalCard: AnyView { sectionCard([themeRow, languageRow, launchAtLoginRow]) }
    private var aiModelsCard: AnyView { FlxBrainSettingsUI.settingsSection(viewModel: viewModel, localeStore: localeStore, palette: palette) }
    private var feedbackCard: AnyView {
        AnyView(FeedbackFormView(viewModel: viewModel, themeController: themeController, localeStore: localeStore, embeddedInSettings: true))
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
        ]).flxPad(.horizontal, 12).flxFrame(height: 28)
        .craftBoxSurface(fill: isLanguageMenuHovered ? p.rowHoverFill : p.inputFill, border: p.cardBorder, radius: 8, lineWidth: 0.5)
        .overlay {
            Menu {
                langMenuItem(followSystemLabel, code: "system")
                Divider()
                ForEach(languageChoices) { entry in langMenuItem(entry.endonym, code: entry.code) }
            } label: { Color.clear }
            .menuStyle(.borderlessButton).menuIndicator(.hidden).flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity)
        }.flxShapeRR(8).flxA11yLabel(localeStore.ui("prefs.language")).flxHover { isLanguageMenuHovered = $0 }
        return labeledRow(icon: "globe", titleKey: "prefs.language", trailing: picker).flxPad(.horizontal, 16).flxFrame(height: 52)
    }

    private var launchAtLoginRow: AnyView {
        let p = palette
        var items: [AnyView] = [labeledRow(
            icon: "power.circle", titleKey: "settings.launch_at_login", hintKey: "settings.launch_at_login_hint",
            trailing: CraftToggleSwitch(isOn: viewModel.launchAtLoginEnabled, activeColor: p.accent, palette: p, accessibilityLabel: localeStore.ui("settings.launch_at_login")) { next in
                viewModel.requestLaunchAtLoginFromUI(next)
                if viewModel.launchAtLoginStatusMessage == nil && viewModel.permissionCenter.activePrePrompt == nil { flashSavedBadge() }
            }
        )]
        if let statusMsg = viewModel.launchAtLoginStatusMessage, !statusMsg.isEmpty {
            items.append(flxText(statusMsg, 11, .regular, p.statusAmber).flxPad(.leading, 26).flxFixed(horizontal: false, vertical: true))
        }
        return flxVList(alignment: .leading, spacing: 4, items).flxPad(flxEdge(16, 12))
    }

    /// Low-frequency Advanced page: zero left/right duplication, zero conflicting ports, zero L2 Customized concept.
    private var advancedCard: AnyView {
        let p = palette, dnsState = viewModel.status?.dnsHealth?.state
        let dnsDot = (dnsState == "fallback_bootstrap" || dnsState == "probing_recovery") ? p.statusAmber : p.statusGreen
        let dnsLbl = localeStore.ui(dnsState == "fallback_bootstrap" ? "settings.dns_health.fallback" : (dnsState == "probing_recovery" ? "settings.dns_health.recovering" : "settings.dns_health.healthy"))
        func advRow(_ key: String, _ right: AnyView) -> AnyView {
            flxHList(spacing: 8, [flxText(localeStore.ui(key), 12.5, .medium, p.textPrimary), flxSpacer(), right]).flxFrame(height: 44)
        }
        var blocks: [AnyView] = []
        var diagRows: [AnyView] = [
            advRow("settings.dns_health", flxHList(spacing: 6, [CraftStatusDot(color: dnsDot, size: 6), flxText(dnsLbl, 12, .regular, p.textSecondary)]))
        ]
        if let healthy = viewModel.status?.healthyCount, let quarantined = viewModel.status?.quarantinedCount, (healthy + quarantined) > 0 {
            diagRows.append(flxDivider(p.hairline))
            diagRows.append(advRow("settings.node_health", flxText(localeStore.ui("settings.node_health_summary", params: ["healthy": "\(healthy)", "quarantined": "\(quarantined)"]), 12, .regular, p.textSecondary).flxMonospacedDigit()))
        }
        diagRows.append(contentsOf: IcebergSettingsUI.advancedIcebergRows(viewModel: viewModel, localeStore: localeStore, palette: p))
        blocks.append(flxVList(spacing: 0, diagRows).flxPad(flxEdge(16, 6)).craftElevatedCard(palette: p, cornerRadius: 12))

        let l3Rows: [AnyView] = viewModel.advancedOnlyL3Specs.map { spec in
            let curVal = viewModel.icebergEffectiveValue(for: spec.key)
            let isOverridden = viewModel.icebergState.overrides[spec.key] != nil
            var trailingItems: [AnyView] = []
            if isOverridden {
                trailingItems.append(CraftBorderedButton(title: localeStore.ui("iceberg.l2.reset_one"), height: 28, horizontalPadding: 12, palette: p) {
                    flxTask { await viewModel.requestIcebergReset(key: spec.key); flashSavedBadge() }
                })
            }
            trailingItems.append(spec.valueType == .bool
                ? CraftToggleSwitch(isOn: curVal.boolValue ?? false, activeColor: p.accent, palette: p, compact: true, accessibilityLabel: localeStore.ui(spec.labelKey)) { next in
                    flxTask { await viewModel.requestIcebergSet(key: spec.key, value: .bool(next), reason: "advanced toggle"); flashSavedBadge() }
                }
                : CraftBorderedButton(title: viewModel.formatIcebergValue(curVal, spec: spec), height: 28, horizontalPadding: 12, palette: p) {
                    viewModel.openCommandPalette()
                    viewModel.icebergState.paletteExpandedKey = spec.key
                    viewModel.icebergState.paletteEditBuffer = curVal.stringValue ?? (curVal.uint64Value.map(String.init) ?? "")
                    viewModel.icebergState.notifyChange()
                })
            return flxHList(spacing: 8, [
                flxVList(alignment: .leading, spacing: 2, [
                    flxText(localeStore.ui(spec.labelKey), 12.5, .medium, p.textPrimary).flxLineLimit(1),
                    flxText(localeStore.ui(spec.descKey), 11, .regular, p.textTertiary).flxLineLimit(1)
                ]), flxSpacer(8), flxHList(spacing: 6, trailingItems)
            ]).flxPad(flxEdge(16, 10))
        }
        if !l3Rows.isEmpty {
            blocks.append(sectionCard(titleKey: "iceberg.adv.more_options", l3Rows))
        }
        return flxVList(alignment: .leading, spacing: 16, blocks)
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
