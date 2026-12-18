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
        if viewModel.brainState.addModelExpanded || viewModel.brainState.editingEndpointId != nil {
            layers.append(FlxBrainSettingsUI.modalOverlays(viewModel: viewModel, localeStore: localeStore, palette: p))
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
        else if viewModel.brainState.editingEndpointId != nil { viewModel.cancelEditingBrainEndpoint() }
        else if viewModel.brainState.addModelExpanded { viewModel.brainState.addModelExpanded = false; viewModel.brainState.notifyChange() }
        else if viewModel.brainState.isShareModalPresented { viewModel.dismissBrainShareModal() }
        else if viewModel.permissionCenter.activePrePrompt != nil { viewModel.permissionCenter.dismissPrePrompt() }
        else { viewModel.closeSettingsWindow(); dismissWindow(id: "settings") }
    }
}

/// Single-level 8-section macOS Settings content view (`Strategy B` pure monochrome,
/// zero nested sidebars, zero duplicate Advanced panels, single listen-port truth source).
struct SettingsView: View {
    private static let sidebarWidth: CGFloat = 196
    private static let rtlSidebarWidth: CGFloat = 212

    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore
    var openMainWindow: (() -> Void)? = nil

    @State private var showSavedIndicator: Bool = false
    @State private var isLanguageMenuHovered: Bool = false
    @State private var hoveredSidebarId: String? = nil

    private var palette: FlxCraftPalette { FlxCraftPalette.resolve(themeController.resolvedTheme) }
    private var activeSection: SettingsSection { viewModel.activeSettingsSection }

    private func selectLocale(_ next: String) {
        let nextCanon = SovereignLanguages.normalizeStandardCode(next)
        guard localeStore.canonicalLanguageCode != nextCanon else { return }
        flxTask { await viewModel.setLocalePreference(nextCanon); flashSavedBadge() }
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
                .flxFlexFrame(maxWidth: 620, alignment: .leading)
                .flxPad(EdgeInsets(top: 36, leading: 24, bottom: 36, trailing: 24))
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
        let effectiveWidth = localeStore.direction == .rtl ? Self.rtlSidebarWidth : Self.sidebarWidth
        let sidebarFill = p.isDark ? Color(hex: 0x0F0F0F) : p.listColumn
        return flxVList(alignment: .leading, spacing: 0, [
            flxText(localeStore.ui("settings.title"), 14, .semibold, p.textPrimary).flxTrack(-0.2)
                .flxPad(EdgeInsets(top: 44, leading: 16, bottom: 10, trailing: 16)),
            flxScroll(.vertical, indicators: false, flxVList(alignment: .leading, spacing: 2, navRows).flxPad(.horizontal, 8))
                .flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity),
            flxDivider(p.hairline).flxPad(.horizontal, 14),
            IcebergSettingsUI.cmdKFooter(viewModel: viewModel, localeStore: localeStore, palette: p)
                .flxPad(EdgeInsets(top: 6, leading: 8, bottom: 10, trailing: 8))
        ]).flxFrame(width: effectiveWidth).flxFlexFrame(maxHeight: .infinity).flxFillBg(sidebarFill)
    }

    private func sidebarItemButton(_ section: SettingsSection, palette p: FlxCraftPalette) -> AnyView {
        let isSelected = activeSection == section
        let isHovered = hoveredSidebarId == section.rawValue
        let title = localeStore.ui(section.titleKey)
        let fg: Color = isSelected ? p.sidebarSelectedText : (isHovered ? p.textPrimary : p.textSecondary)
        let row: [AnyView] = [
            flxIcon(section.symbolName, 13, isSelected ? .semibold : .regular, fg).flxFrame(width: 17, alignment: .center),
            flxText(title, 12.5, isSelected ? .semibold : .medium, fg).flxLineLimit(1),
            flxSpacer(0)
        ]
        return _flxPlainBtn(
            flxHList(spacing: 8, row).flxFlexFrame(maxWidth: .infinity, alignment: .leading)
                .flxPad(.horizontal, 9).flxFrame(height: 32)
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
        let options = localeStore.canonicalSelectorOptions
        let selectedCode = localeStore.canonicalLanguageCode
        let selectedLabel = localeStore.selectedLanguageDisplayLabel
        let a11yTitle = localeStore.ui("prefs.language")
        let picker = flxHList(spacing: 8, [
            flxText(selectedLabel, 12.5, .medium, p.textPrimary).flxLineLimit(1, trunc: .tail),
            flxIcon("chevron.up.chevron.down", 10, .medium, p.textSecondary)
        ]).flxPad(.horizontal, 12).flxFrame(height: 28)
        .craftBoxSurface(fill: isLanguageMenuHovered ? p.rowHoverFill : p.inputFill, border: p.cardBorder, radius: 8, lineWidth: 0.5)
        .accessibilityHidden(true)
        .overlay {
            SilentLanguagePopUpButton(
                options: options,
                selectedCode: selectedCode,
                accessibilityTitle: a11yTitle,
                onSelect: selectLocale
            )
            .flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .flxShapeRR(8)
        .flxHover { isLanguageMenuHovered = $0 }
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

    /// Ultra-clean human Advanced page (Wave 78): strictly high-value human items only
    /// (`Kill Switch`, `Live Connections`, `Config File · Show in Finder`, `Default Settings · Restore Defaults`).
    /// Low-level engineer knobs remain 100% controllable via daemon, AI, `⌘K`, CLI, and MCP.
    private var advancedCard: AnyView {
        let p = palette
        let killOn = viewModel.icebergEffectiveValue(for: "safety.kill_switch").boolValue ?? true
        var rows: [AnyView] = [
            labeledRow(
                icon: "lock.shield",
                titleKey: "flx.cfg.safety.kill_switch.label",
                hintKey: "flx.cfg.safety.kill_switch.desc",
                trailing: CraftToggleSwitch(
                    isOn: killOn,
                    activeColor: p.accent,
                    palette: p,
                    compact: true,
                    accessibilityLabel: localeStore.ui("flx.cfg.safety.kill_switch.label")
                ) { next in
                    flxTask {
                        await viewModel.requestIcebergSet(key: "safety.kill_switch", value: .bool(next), reason: "advanced kill switch")
                        flashSavedBadge()
                    }
                }
            ).flxPad(flxEdge(16, 12)),
            labeledRow(
                icon: "arrow.left.arrow.right",
                titleKey: "liveconn.open_entry",
                trailing: CraftBorderedButton(
                    title: localeStore.ui("liveconn.view_btn"),
                    height: 28,
                    horizontalPadding: 12,
                    palette: p
                ) {
                    viewModel.openLiveConnectionsSheet()
                    openMainWindow?()
                }
            ).flxPad(.horizontal, 16).flxFrame(height: 50)
        ]
        rows.append(contentsOf: IcebergSettingsUI.advancedIcebergRows(viewModel: viewModel, localeStore: localeStore, palette: p))
        return sectionCard(rows)
    }

    private func flashSavedBadge() {
        showSavedIndicator = true
        flxTask { try? await Task.sleep(nanoseconds: 1_800_000_000); await MainActor.run { showSavedIndicator = false } }
    }
}

/// Native AppKit `NSPopUpButton` overlay that exposes standard `AXPopUpButton` + `AXValue`
/// and real `NSMenu` selection while drawing zero AppKit Aqua chrome (100% Strategy B monochrome).
final class SilentPopUpButton: NSPopUpButton {
    var customAccessibilityLabel: String = ""
    override var focusRingType: NSFocusRingType { get { .none } set {} }
    override func draw(_ dirtyRect: NSRect) {}
    override func accessibilityLabel() -> String? { customAccessibilityLabel }
    override func accessibilityValue() -> Any? { selectedItem?.title }
}

private struct SilentLanguagePopUpButton: NSViewRepresentable {
    let options: [SovereignLanguageOption]
    let selectedCode: String
    let accessibilityTitle: String
    let onSelect: (String) -> Void

    final class Coordinator: NSObject {
        var onSelect: (String) -> Void
        init(onSelect: @escaping (String) -> Void) { self.onSelect = onSelect }
        @objc func selectionChanged(_ sender: NSPopUpButton) {
            if let code = sender.selectedItem?.representedObject as? String { onSelect(code) }
        }
    }

    func makeCoordinator() -> Coordinator { Coordinator(onSelect: onSelect) }

    func makeNSView(context: Context) -> SilentPopUpButton {
        let btn = SilentPopUpButton(frame: .zero, pullsDown: false)
        btn.isBordered = false
        btn.target = context.coordinator
        btn.action = #selector(Coordinator.selectionChanged(_:))
        makeNSViewMenu(btn)
        return btn
    }

    func updateNSView(_ btn: SilentPopUpButton, context: Context) {
        context.coordinator.onSelect = onSelect
        makeNSViewMenu(btn)
    }

    private func makeNSViewMenu(_ btn: SilentPopUpButton) {
        btn.customAccessibilityLabel = accessibilityTitle
        btn.setAccessibilityTitle(accessibilityTitle)
        let menu = NSMenu()
        for (idx, opt) in options.enumerated() {
            let item = NSMenuItem(title: opt.label, action: nil, keyEquivalent: "")
            item.representedObject = opt.code
            menu.addItem(item)
            if idx == 0 && options.count > 1 { menu.addItem(.separator()) }
        }
        btn.menu = menu
        if let match = menu.items.first(where: { ($0.representedObject as? String) == selectedCode }) { btn.select(match) }
        btn.setAccessibilityValue(btn.selectedItem?.title)
    }
}
