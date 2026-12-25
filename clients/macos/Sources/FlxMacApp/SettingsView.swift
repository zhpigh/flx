// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

#if !FLX_LEAN_RELEASE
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
            AnyView(SettingsView(viewModel: viewModel, themeController: themeController, localeStore: localeStore, openMainWindow: openMainWindow))
            .flxOverlay(alignment: .top, flxVList(spacing: 8, [
                IcebergSettingsUI.deadManBannerOverlay(viewModel: viewModel, localeStore: localeStore, palette: p),
                viewModel.activeToast.map { toast in
                    PageToastBannerView(toast: toast, palette: p) { viewModel.dismissToast() }.flxPad(.top, 12).flxPadH(20)
                } ?? AnyView(EmptyView())
            ]))
            .flxOverlay(alignment: .bottomTrailing, IcebergSettingsUI.undoToastOverlay(viewModel: viewModel, localeStore: localeStore, palette: p))
        ]
        if viewModel.icebergState.isCommandPalettePresented { layers.append(AnyView(IcebergCommandPaletteView(viewModel: viewModel, localeStore: localeStore, palette: p))) }
        if viewModel.icebergState.activeConfirmPrompt != nil { layers.append(IcebergSettingsUI.confirmModalOverlay(viewModel: viewModel, localeStore: localeStore, palette: p)) }
        if viewModel.permissionCenter.activePrePrompt != nil { layers.append(FlxPermissionsUI.prePromptSheet(viewModel: viewModel, palette: p, localeStore: localeStore)) }
        #if !FLX_LEAN_RELEASE
        if viewModel.brainState.isShareModalPresented { layers.append(FlxBrainShareUI.modalOverlay(viewModel: viewModel, localeStore: localeStore, palette: p)) }
        if viewModel.brainState.addModelExpanded || viewModel.brainState.editingEndpointId != nil { layers.append(FlxBrainSettingsUI.modalOverlays(viewModel: viewModel, localeStore: localeStore, palette: p)) }
        #endif
        layers.append(AnyView(Button("") { handleEscapeKey() }.keyboardShortcut(.escape, modifiers: []).opacity(0).frame(width: 0, height: 0)))

        return flxZList(alignment: .center, layers)
            .ignoresSafeArea(.container, edges: .top).flxFlexFrame(minWidth: 720, minHeight: 460).flxFillBg(p.stage)
            .background { if attachWindowZeroFouc { WindowZeroFoucHelper(themeController: themeController) } }
            .environment(\.layoutDirection, layoutDir).preferredColorScheme(themeController.preference.preferredColorScheme).tint(p.accent)
            .flxOnAppear { viewModel.icebergState.isSettingsWindowPresented = true; viewModel.icebergState.notifyChange() }
            .onDisappear { viewModel.closeSettingsWindow() }.flxAny()
    }

    private func handleEscapeKey() {
        if viewModel.icebergState.isCommandPalettePresented { viewModel.closeCommandPalette(); return }
        if viewModel.icebergState.activeConfirmPrompt != nil { viewModel.cancelIcebergModal(); return }
        #if !FLX_LEAN_RELEASE
        if viewModel.brainState.editingEndpointId != nil { viewModel.cancelEditingBrainEndpoint(); return }
        if viewModel.brainState.addModelExpanded { viewModel.brainState.addModelExpanded = false; viewModel.brainState.notifyChange(); return }
        if viewModel.brainState.isShareModalPresented { viewModel.dismissBrainShareModal(); return }
        #endif
        if viewModel.permissionCenter.activePrePrompt != nil { viewModel.permissionCenter.dismissPrePrompt(); return }
        viewModel.closeSettingsWindow(); dismissWindow(id: "settings")
    }
}
#endif

/// Full-window pushed Settings view (`← 返回` + 6 V1 tabs: `通用`, `开放接入`, `系统权限`, `操作日志`, `高级`, `关于`).
struct SettingsView: View {
    private static let sidebarWidth: CGFloat = 156
    private static let rtlSidebarWidth: CGFloat = 212

    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore
    var openMainWindow: (() -> Void)? = nil
    var onBack: (() -> Void)? = nil

    @State private var showSavedIndicator: Bool = false
    @State private var isLanguageMenuHovered: Bool = false
    @State private var hoveredSidebarId: String? = nil
    @State private var settingsSidebarWidth: CGFloat = FlxSidebarLayoutStore.loadSettingsWidth(isRTL: false)

    private var palette: FlxCraftPalette { FlxCraftPalette.resolve(themeController.resolvedTheme) }
    private var activeSection: SettingsSection { viewModel.activeSettingsSection }

    private func selectLocale(_ next: String) {
        let nextCanon = SovereignLanguages.normalizeStandardCode(next)
        guard localeStore.canonicalLanguageCode != nextCanon || localeStore.loadingLanguageCode != nil else { return }
        viewModel.applyLocalePreferenceImmediately(nextCanon)
        flashSavedBadge()
        flxTask { await viewModel.syncLocalePreferenceToDaemon() }
    }

    var body: AnyView {
        let p = palette
        let isRTL = localeStore.direction == .rtl
        return flxHList(spacing: 0, [
            settingsSidebar(p),
            flxSettingsSidebarResizer(palette: p, localeStore: localeStore, width: $settingsSidebarWidth),
            rightContentStage(p)
        ])
        .flxFill().flxFillBg(p.stage)
        .flxOnAppear {
            settingsSidebarWidth = FlxSidebarLayoutStore.loadSettingsWidth(isRTL: isRTL)
            localeStore.ensureFullArchiveLoaded()
            viewModel.refreshPermissions()
            flxTask { await viewModel.refreshIcebergConfig() }
            if activeSection == .activityLog { flxTask { await viewModel.refreshIcebergAudit() } }
        }
    }

    // MARK: - Right Independent Scrollable Content Stage

    private func sectionTitle(_ section: SettingsSection) -> String {
        if viewModel.releaseScope == .v1 {
            return V1Copy.t(localeStore, section.fallbackLabel)
        }
        let key = section.titleKey
        if UiCopyCatalog.hasDirectTranslation(key: key, locale: "en") {
            return localeStore.ui(key)
        }
        return V1Copy.t(localeStore, section.fallbackLabel)
    }

    private func rightContentStage(_ p: FlxCraftPalette) -> AnyView {
        var hdr: [AnyView] = [flxText(sectionTitle(activeSection), 20, .semibold, p.textPrimary).flxTrack(-0.3), flxSpacer()]
        if showSavedIndicator {
            hdr.append(flxHList(spacing: 5, [
                flxIcon("checkmark", 9.5, .medium, p.textSecondary),
                flxUi(localeStore, "iceberg.status.applied", 11.5, .medium, p.textSecondary)
            ]).flxPadH(10).flxFrame(height: 24).craftCapsuleSurface(fill: p.cardSurface, border: p.cardBorder, lineWidth: 0.5))
        }
        let scrollBody = flxScroll(.vertical, indicators: false,
            flxV2(18, flxHL(8, hdr), activeSectionContent(p))
                .flxFlexFrame(maxWidth: 820, alignment: .leading)
                .flxPad(EdgeInsets(top: 36, leading: 24, bottom: 28, trailing: 24))
                .flxFlexFrame(maxWidth: .infinity, alignment: .center)
        ).flxFill()
        return flxV2(0,
            scrollBody,
            settingsFootHint(p)
        ).flxFill().flxFillBg(p.stage)
    }

    /// Clean V1/V2 settings section dispatch.
    private func activeSectionContent(_ p: FlxCraftPalette) -> AnyView {
        switch activeSection {
        case .general:
            #if FLX_LEAN_RELEASE
            return V1AdvancedAndAboutViews.generalSection(viewModel: viewModel, themeController: themeController, localeStore: localeStore, palette: p, languagePicker: languagePickerControl, onSaved: flashSavedBadge)
            #else
            if viewModel.releaseScope == .v1 { return V1AdvancedAndAboutViews.generalSection(viewModel: viewModel, themeController: themeController, localeStore: localeStore, palette: p, languagePicker: languagePickerControl, onSaved: flashSavedBadge) }
            return generalCard
            #endif
        case .openAccess: return V1OpenAccessSettingsView.view(viewModel: viewModel, localeStore: localeStore, palette: p, onSaved: flashSavedBadge)
        case .proxyRouting:
            #if FLX_LEAN_RELEASE
            return AnyView(EmptyView())
            #else
            return SettingsExtraSectionsUI.proxyRoutingSection(viewModel: viewModel, localeStore: localeStore, palette: p, openMainWindow: openMainWindow, onSaved: flashSavedBadge)
            #endif
        case .mesh:
            #if FLX_LEAN_RELEASE
            return AnyView(EmptyView())
            #else
            return SettingsExtraSectionsUI.meshSection(viewModel: viewModel, localeStore: localeStore, palette: p, openMainWindow: openMainWindow, onSaved: flashSavedBadge)
            #endif
        case .aiModels:
            #if FLX_LEAN_RELEASE
            return AnyView(EmptyView())
            #else
            return aiModelsCard
            #endif
        case .permissions: return FlxPermissionsUI.settingsSection(viewModel: viewModel, localeStore: localeStore, palette: p)
        case .activityLog: return IcebergSettingsUI.auditLogPanel(viewModel: viewModel, localeStore: localeStore, palette: p)
        case .feedback:
            #if FLX_LEAN_RELEASE
            return AnyView(EmptyView())
            #else
            return feedbackCard
            #endif
        case .advanced:
            #if FLX_LEAN_RELEASE
            return V1AdvancedAndAboutViews.advancedSection(viewModel: viewModel, localeStore: localeStore, palette: p, onSaved: flashSavedBadge)
            #else
            if viewModel.releaseScope == .v1 { return V1AdvancedAndAboutViews.advancedSection(viewModel: viewModel, localeStore: localeStore, palette: p, onSaved: flashSavedBadge) }
            return advancedCard
            #endif
        case .about: return V1AdvancedAndAboutViews.aboutSection(viewModel: viewModel, localeStore: localeStore, palette: p)
        }
    }

    // MARK: - Pushed Settings Sidebar (`← 返回` + 6 V1 Tabs)

    private func settingsSidebar(_ p: FlxCraftPalette) -> AnyView {
        let navRows = viewModel.visibleSettingsSections.map { sidebarItemButton($0, palette: p) }
        let effectiveWidth = settingsSidebarWidth
        let headerView: AnyView
        if let onBack {
            headerView = _flxPlainBtn(
                flxH2(6, flxIcon("chevron.left", 13, .medium, p.textPrimary), flxText(V1Copy.t(localeStore, "返回"), 13, .medium, p.textPrimary))
                    .flxPadH(10).flxFrame(height: 30)
                    .craftBg(hoveredSidebarId == "__back" ? p.rowHoverFill : .clear, radius: 7)
                    .flxShapeRR(7),
                action: onBack
            )
            .flxHover { hoveredSidebarId = $0 ? "__back" : (hoveredSidebarId == "__back" ? nil : hoveredSidebarId) }
            .flxFillWLead()
            .flxPad(EdgeInsets(top: 38, leading: 8, bottom: 10, trailing: 8))
        } else {
            headerView = flxUi(localeStore, "settings.title", 14, .semibold, p.textPrimary).flxTrack(-0.2)
                .flxPad(EdgeInsets(top: 44, leading: 16, bottom: 10, trailing: 16))
        }
        return flxV2(0,
            headerView,
            flxScroll(.vertical, indicators: false, flxVL(2, navRows).flxPadH(8)).flxFill()
        ).flxFrame(width: effectiveWidth).flxFlexFrame(maxHeight: .infinity).flxFillBg(p.rail)
    }

    private func settingsFootHint(_ p: FlxCraftPalette) -> AnyView {
        IcebergSettingsUI.cmdKFooter(viewModel: viewModel, localeStore: localeStore, palette: p)
    }

    private func sidebarItemButton(_ section: SettingsSection, palette p: FlxCraftPalette) -> AnyView {
        let isSelected = activeSection == section
        let isHovered = hoveredSidebarId == section.rawValue
        let title = sectionTitle(section)
        let fg: Color = isSelected ? p.sidebarSelectedText : (isHovered ? p.textPrimary : p.textSecondary)
        let row: [AnyView] = [
            flxDesignIcon(FlxDesignIconKind.forSettingsSection(section), size: 16, color: fg).flxFrame(width: 17, alignment: .center),
            flxFitText(title, size: 12.5, weight: isSelected ? .semibold : .medium, color: fg, minScale: 0.9),
            flxSpacer(0)
        ]
        return _flxPlainBtn(
            flxHList(spacing: 8, row).flxFillWLead()
                .flxPadH(9).flxFrame(height: 32)
                .craftBg(isSelected ? p.sidebarSelectedFill : (isHovered ? p.rowHoverFill : .clear), radius: 8).flxShapeRR(8)
        ) {
            viewModel.selectSettingsSection(section)
        }
        .flxA11yLabel(title)
        .flxHover { hoveredSidebarId = $0 ? section.rawValue : (hoveredSidebarId == section.rawValue ? nil : hoveredSidebarId) }
    }

    // MARK: - Section Cards

    #if !FLX_LEAN_RELEASE
    @inline(never)
    private func sectionCard(titleKey: String? = nil, _ rows: [AnyView]) -> AnyView {
        let p = palette
        var stacked: [AnyView] = []
        for idx in 0..<rows.count {
            if idx > 0 { stacked.append(flxDivider(p.hairline).flxPadH(16)) }
            stacked.append(rows[idx])
        }
        let card = flxVList(spacing: 0, stacked).craftElevatedCard(palette: p)
        guard let titleKey else { return card }
        return flxV2(8, flxUi(localeStore, titleKey, 11.5, .medium, p.textSecondary).flxPad(.leading, 4), card)
    }

    /// General strictly contains 3 items in V2: Appearance, Language, Launch at Login (`Sync to Other Apps` lives in `⌘K`).
    private var generalCard: AnyView { sectionCard([themeRow, languageRow, launchAtLoginRow]) }
    private var aiModelsCard: AnyView { FlxBrainSettingsUI.settingsSection(viewModel: viewModel, localeStore: localeStore, palette: palette) }
    private var feedbackCard: AnyView {
        AnyView(FeedbackFormView(viewModel: viewModel, themeController: themeController, localeStore: localeStore, embeddedInSettings: true))
    }

    @inline(never)
    private func labeledRow(icon: String, titleKey: String, hintKey: String? = nil, trailing: AnyView) -> AnyView {
        let p = palette
        let textPart: AnyView = hintKey.map { hk in
            flxV2(2, flxUi(localeStore, titleKey, 13, .medium, p.textPrimary), flxUi(localeStore, hk, 11, .regular, p.textTertiary).flxLineLimit(1))
        } ?? flxUi(localeStore, titleKey, 13, .medium, p.textPrimary)
        return flxH3(12, flxHList(spacing: 8, [flxIcon(icon, 13.5, .regular, p.textSecondary).flxFrame(width: 18), textPart]), flxSpacer(12), trailing)
    }

    private var themeRow: AnyView {
        let all = ThemePreference.allCases
        return labeledRow(
            icon: "circle.lefthalf.filled", titleKey: "prefs.theme",
            trailing: flxSegmented(labels: all.map { localeStore.ui("prefs.theme.\($0.rawValue)") }, selected: all.firstIndex(of: themeController.preference) ?? 0, palette: palette) { sel in
                flxTask { await viewModel.setThemePreference(all[sel]); flashSavedBadge() }
            }
        ).flxPadH(16).flxFrame(height: 52)
    }
    #endif

    private var languagePickerControl: AnyView {
        let p = palette
        let options = localeStore.canonicalSelectorOptions
        let selectedCode = localeStore.canonicalLanguageCode
        let loadingCode = localeStore.loadingLanguageCode
        let displayLabel = loadingCode.map { SovereignLanguages.nativeSelfName(for: $0) } ?? localeStore.selectedLanguageDisplayLabel
        let a11yTitle = localeStore.ui(_Uk.prefs_language)
        let pickerFill: Color = isLanguageMenuHovered ? p.btnHover : (p.isDark ? p.inputFill : Color(hex: 0xF5F5F7))
        let trailingIcon: AnyView = loadingCode != nil
            ? V1SharedUI.monochromeSpinner(size: 12, lineWidth: 1.4, color: p.textSecondary)
            : flxIcon("chevron.up.chevron.down", 10, .medium, p.textSecondary)
        return flxHList(spacing: 8, [
            flxText(displayLabel, 12.5, .medium, p.textPrimary).flxLineLimit(1, trunc: .tail),
            trailingIcon
        ]).flxPadH(12).flxFrame(height: 28)
        .craftBoxSurface(fill: pickerFill, border: p.borderStrong, radius: 7)
        .flxOpacity(loadingCode != nil ? 0.78 : 1.0)
        .accessibilityHidden(true)
        .overlay {
            SilentLanguagePopUpButton(options: options, selectedCode: selectedCode, accessibilityTitle: a11yTitle, onHover: { isLanguageMenuHovered = $0 }, onSelect: selectLocale).flxFill()
        }
        .flxShapeRR(8)
    }

    #if !FLX_LEAN_RELEASE
    private var languageRow: AnyView {
        labeledRow(icon: "globe", titleKey: "prefs.language", trailing: languagePickerControl).flxPadH(16).flxFrame(height: 52)
    }

    private var launchAtLoginRow: AnyView {
        let p = palette
        var items: [AnyView] = [labeledRow(
            icon: "power.circle", titleKey: "settings.launch_at_login", hintKey: "settings.launch_at_login_hint",
            trailing: CraftToggleSwitch(isOn: viewModel.launchAtLoginEnabled, activeColor: p.accent, palette: p, accessibilityLabel: localeStore.ui(_Uk.settings_launch_at_login)) { next in
                viewModel.requestLaunchAtLoginFromUI(next)
                if viewModel.launchAtLoginStatusMessage == nil && viewModel.permissionCenter.activePrePrompt == nil { flashSavedBadge() }
            }
        )]
        if let statusMsg = viewModel.launchAtLoginStatusMessage, !statusMsg.isEmpty {
            items.append(flxText(statusMsg, 11, .regular, p.statusAmber).flxPad(.leading, 26).flxWrap())
        }
        return flxVL(4, items).flxPad(16, 12)
    }

    /// Ultra-clean human Advanced page (Wave 78): strictly high-value human items only
    /// (`Kill Switch`, `Live Connections`, `Config File · Show in Finder`, `Default Settings · Restore Defaults`).
    /// Low-level engineer knobs remain 100% controllable via daemon, AI, `⌘K`, CLI, and MCP.
    private var advancedCard: AnyView {
        let p = palette
        let killOn = viewModel.icebergEffectiveValue(for: "safety.kill_switch").boolValue ?? true
        var rows: [AnyView] = [
            labeledRow(icon: "lock.shield", titleKey: "flx.cfg.safety.kill_switch.label", hintKey: "flx.cfg.safety.kill_switch.desc",
                trailing: CraftToggleSwitch(isOn: killOn, activeColor: p.accent, palette: p, compact: true, accessibilityLabel: localeStore.ui("flx.cfg.safety.kill_switch.label")) { next in
                    flxTask { await viewModel.requestIcebergSet(key: "safety.kill_switch", value: .bool(next), reason: "advanced kill switch"); flashSavedBadge() }
                }).flxPad(16, 12),
            labeledRow(icon: "arrow.left.arrow.right", titleKey: "liveconn.open_entry",
                trailing: CraftBorderedButton(title: localeStore.ui("liveconn.view_btn"), height: 28, horizontalPadding: 12, palette: p) {
                    viewModel.openLiveConnectionsSheet(); openMainWindow?()
                }).flxPadH(16).flxFrame(height: 50)
        ]
        rows.append(contentsOf: IcebergSettingsUI.advancedIcebergRows(viewModel: viewModel, localeStore: localeStore, palette: p))
        return sectionCard(rows)
    }
    #endif

    private func flashSavedBadge() {
        showSavedIndicator = true
        flxTask { try? await Task.sleep(nanoseconds: 1_800_000_000); await MainActor.run { showSavedIndicator = false } }
    }
}

/// Native AppKit `NSPopUpButton` overlay that exposes standard `AXPopUpButton` + `AXValue`
/// and real `NSMenu` selection while drawing zero AppKit Aqua chrome (100% Strategy B monochrome).
final class SilentPopUpButton: NSPopUpButton {
    var customAccessibilityLabel: String = ""
    var onHoverChange: ((Bool) -> Void)?
    var onAccessibilitySelect: ((String) -> Void)?
    private var trackingAreaRef: NSTrackingArea?

    override var focusRingType: NSFocusRingType { get { .none } set {} }
    override func draw(_ dirtyRect: NSRect) {}

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let existing = trackingAreaRef { removeTrackingArea(existing); trackingAreaRef = nil }
        let area = NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .mouseMoved, .cursorUpdate, .activeAlways, .inVisibleRect], owner: self, userInfo: nil)
        addTrackingArea(area); trackingAreaRef = area
    }

    override func resetCursorRects() { discardCursorRects(); addCursorRect(bounds, cursor: .pointingHand) }
    override func mouseEntered(with event: NSEvent) { MainActor.assumeIsolated { _FlxCursorRegistry.claim(self, cursor: .pointingHand) }; onHoverChange?(true) }
    override func mouseMoved(with event: NSEvent) { MainActor.assumeIsolated { _FlxCursorRegistry.claim(self, cursor: .pointingHand) } }
    override func cursorUpdate(with event: NSEvent) { MainActor.assumeIsolated { _FlxCursorRegistry.claim(self, cursor: .pointingHand) } }
    override func mouseExited(with event: NSEvent) { MainActor.assumeIsolated { _FlxCursorRegistry.release(self) }; onHoverChange?(false) }
    override func viewWillMove(toWindow newWindow: NSWindow?) { if newWindow == nil { MainActor.assumeIsolated { _FlxCursorRegistry.release(self) } }; super.viewWillMove(toWindow: newWindow) }
    override func accessibilityLabel() -> String? { customAccessibilityLabel }
    override func accessibilityValue() -> Any? { selectedItem?.title }
    override func isAccessibilitySelectorAllowed(_ selector: Selector) -> Bool {
        if selector == #selector(NSAccessibilityProtocol.setAccessibilityValue(_:)) { return true }
        return super.isAccessibilitySelectorAllowed(selector)
    }
    override func setAccessibilityValue(_ value: Any?) {
        if let raw = value as? String,
           let match = menu?.items.first(where: { $0.title == raw || ($0.representedObject as? String) == raw }),
           let code = match.representedObject as? String {
            select(match)
            super.setAccessibilityValue(match.title)
            onAccessibilitySelect?(code)
            return
        }
        super.setAccessibilityValue(value)
    }
}
