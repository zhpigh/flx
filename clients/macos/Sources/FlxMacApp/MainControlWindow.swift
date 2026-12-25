// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// V1 full-bleed macOS workbench (`900 × 600`, min `780 × 548`):
/// - Full-bleed left sidebar (`156 pt` expanded / `72 pt` collapsed) with 3 V1 primary nav items
///   (`首页`, `代理` [节点 | 规则], `组网`), plus bottom `反馈` (zero-tab modal) and `设置` (pushed full-window Settings)
/// - `0.5pt` Retina hairlines, zero card shadows, V1 scope cleanly hiding AI Assistant & Live Connections
struct MainControlWindow: View {
    @Environment(\.openWindow) private var openWindow
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore
    var autoStartPolling: Bool = true
    var attachWindowZeroFouc: Bool = true
    var initialDetailStripExpanded: Bool = false
    var initialInspectorPresented: Bool = false

    @State private var isRailCollapsed: Bool
    @State private var mainSidebarWidth: CGFloat
    @State private var middleColumnWidth: CGFloat = 256
    @State private var hoveredItem: String?

    init(
        viewModel: AppViewModel,
        themeController: ThemeController,
        localeStore: GlobalLocaleStore,
        autoStartPolling: Bool = true,
        attachWindowZeroFouc: Bool = true,
        initialDetailStripExpanded: Bool = false,
        initialInspectorPresented: Bool = false
    ) {
        self.viewModel = viewModel
        self.themeController = themeController
        self.localeStore = localeStore
        self.autoStartPolling = autoStartPolling
        self.attachWindowZeroFouc = attachWindowZeroFouc
        self.initialDetailStripExpanded = initialDetailStripExpanded
        self.initialInspectorPresented = initialInspectorPresented
        self._isRailCollapsed = State(initialValue: initialInspectorPresented || FlxSidebarLayoutStore.loadMainCollapsed())
        self._mainSidebarWidth = State(initialValue: FlxSidebarLayoutStore.loadMainWidth())
    }

    private var palette: FlxCraftPalette {
        FlxCraftPalette.resolve(themeController.resolvedTheme)
    }

    private var primaryPages: [AppPage] {
        viewModel.releaseScope == .v1 ? AppPage.sidebarPrimaryPages : AppPage.v2SidebarPrimaryPages
    }

    var body: AnyView {
        let layoutDir: LayoutDirection = localeStore.direction == .rtl ? .rightToLeft : .leftToRight
        let toastBanner: AnyView = viewModel.visibleToastForCurrentPage.map { toast in
            PageToastBannerView(toast: toast, palette: palette) { viewModel.dismissToast() }
                .flxPad(.bottom, 16).flxPadH(20)
                .transition(.move(edge: .bottom).combined(with: .opacity)).flxAny()
        } ?? AnyView(EmptyView())
        #if !FLX_LEAN_RELEASE
        let aiBannerView: AnyView = viewModel.releaseScope.showsBuiltinAi ? onDemandAiBanner : AnyView(EmptyView())
        #else
        let aiBannerView: AnyView = AnyView(EmptyView())
        #endif
        var stageZ: [AnyView] = [
            flxVC3(0, Wave30CrashBanner.view(viewModel: viewModel, palette: palette, localeStore: localeStore), aiBannerView, detailContent.flxFill())
            .flxFill().flxFillBg(palette.stage)
            .flxOverlay(alignment: .top, IcebergSettingsUI.deadManBannerOverlay(viewModel: viewModel, localeStore: localeStore, palette: palette))
            .flxOverlay(alignment: .bottomTrailing, flxVC2(8, toastBanner, IcebergSettingsUI.undoToastOverlay(viewModel: viewModel, localeStore: localeStore, palette: palette)))
            .animation(.easeInOut(duration: 0.18), value: viewModel.visibleToastForCurrentPage?.id).flxAny()
        ]
        #if !FLX_LEAN_RELEASE
        if viewModel.releaseScope.showsLiveConnections && viewModel.liveConnState.isSheetPresented {
            stageZ.append(AnyView(LiveConnectionsSheetView(viewModel: viewModel, themeController: themeController, localeStore: localeStore)))
        }
        #endif
        if viewModel.icebergState.isCommandPalettePresented {
            stageZ.append(AnyView(IcebergCommandPaletteView(viewModel: viewModel, localeStore: localeStore, palette: palette)))
        }
        if viewModel.icebergState.activeConfirmPrompt != nil {
            stageZ.append(IcebergSettingsUI.confirmModalOverlay(viewModel: viewModel, localeStore: localeStore, palette: palette))
        }
        if viewModel.permissionCenter.activePrePrompt != nil {
            stageZ.append(FlxPermissionsUI.prePromptSheet(viewModel: viewModel, palette: palette, localeStore: localeStore))
        }
        #if !FLX_LEAN_RELEASE
        if viewModel.releaseScope.showsBuiltinAi && viewModel.brainState.isShareModalPresented {
            stageZ.append(FlxBrainShareUI.modalOverlay(viewModel: viewModel, localeStore: localeStore, palette: palette))
        }
        #endif

        let vm = viewModel, tc = themeController, loc = localeStore
        var rootLayers: [AnyView] = []
        if viewModel.v1State.isSettingsPushed {
            rootLayers.append(
                AnyView(SettingsView(
                    viewModel: vm,
                    themeController: tc,
                    localeStore: loc,
                    onBack: { vm.closePushedSettings() }
                ))
                .flxOverlay(alignment: .top, IcebergSettingsUI.deadManBannerOverlay(viewModel: vm, localeStore: loc, palette: palette))
                .flxOverlay(alignment: .bottomTrailing, flxVC2(8, toastBanner, IcebergSettingsUI.undoToastOverlay(viewModel: vm, localeStore: loc, palette: palette)))
                .animation(.easeInOut(duration: 0.18), value: viewModel.visibleToastForCurrentPage?.id).flxAny()
            )
            if viewModel.icebergState.isCommandPalettePresented {
                rootLayers.append(AnyView(IcebergCommandPaletteView(viewModel: vm, localeStore: loc, palette: palette)))
            }
            if viewModel.icebergState.activeConfirmPrompt != nil {
                rootLayers.append(IcebergSettingsUI.confirmModalOverlay(viewModel: vm, localeStore: loc, palette: palette))
            }
            if viewModel.permissionCenter.activePrePrompt != nil {
                rootLayers.append(FlxPermissionsUI.prePromptSheet(viewModel: vm, palette: palette, localeStore: loc))
            }
        }
        let renderedSidebarW = isRailCollapsed ? FlxSidebarLayoutStore.collapsedWidth : mainSidebarWidth
        let mainResizer = flxMainSidebarResizer(palette: palette, localeStore: localeStore, width: $mainSidebarWidth, collapsed: $isRailCollapsed)
        let escHiddenBtn = AnyView(Button("") { flxHandleMainEscapeKey(viewModel) }.keyboardShortcut(.escape, modifiers: []).opacity(0).frame(width: 0, height: 0))
        let mainSplit: AnyView = viewModel.v1State.isSettingsPushed
            ? flxZList(alignment: .center, rootLayers + [escHiddenBtn])
            : flxZList(alignment: .center, [
                flxH3(0, leftSlimRail.flxFrame(width: renderedSidebarW).flxFlexFrame(maxHeight: .infinity).flxFillBg(palette.rail), mainResizer, flxZList(alignment: .center, stageZ).flxFill()),
                escHiddenBtn
            ])

        return mainSplit
        .ignoresSafeArea(.container, edges: .top).flxAny()
        .flxFlexFrame(minWidth: 780, minHeight: 548)
        .flxSheet($viewModel.isAddSheetPresented) { AnyView(AddNodeSheetView(viewModel: vm, themeController: tc, localeStore: loc)) }
        .flxSheet($viewModel.isSubManagerSheetPresented) { AnyView(SubscriptionManagerSheetView(viewModel: vm, themeController: tc, localeStore: loc)) }
        .flxSheet($viewModel.isAddRuleSheetPresented, onDismiss: { vm.pendingDroppedApp = nil; vm.editingRule = nil }) {
            AnyView(AddRuleSheetView(viewModel: vm, themeController: tc, localeStore: loc))
        }
        .flxSheet($viewModel.isPairSheetPresented, onDismiss: { vm.clearPairingCode() }) {
            AnyView(PairDeviceSheetView(viewModel: vm, themeController: tc, localeStore: loc))
        }
        .flxSheet(Binding(get: { vm.wave3031.isFeedbackSheetPresented }, set: { vm.wave3031.isFeedbackSheetPresented = $0 })) { AnyView(FeedbackSheetView(viewModel: vm, themeController: tc, localeStore: loc)) }
        .flxSheet(Binding(get: { vm.wave3031.isGroupSheetPresented }, set: { vm.wave3031.isGroupSheetPresented = $0 })) { AnyView(OutboundGroupSheetView(viewModel: vm, themeController: tc, localeStore: loc)) }
        .flxSheet(Binding(get: { vm.wave3031.isNewCircleSheetPresented }, set: { vm.wave3031.isNewCircleSheetPresented = $0 })) { AnyView(NewCircleSheetView(viewModel: vm, themeController: tc, localeStore: loc)) }
        .flxSheet(Binding(get: { vm.v1State.isRuleDbSheetPresented }, set: { vm.v1State.isRuleDbSheetPresented = $0 })) { V1RuleDbModalView(viewModel: vm, themeController: tc, localeStore: loc) }
        .flxSheet(Binding(get: { vm.v1State.isNodeModalPresented }, set: { vm.v1State.isNodeModalPresented = $0 })) { V1NodeEditModalView(viewModel: vm, themeController: tc, localeStore: loc) }
        .flxSheet(Binding(get: { vm.v1State.isSubModalPresented }, set: { vm.v1State.isSubModalPresented = $0 })) { V1SubEditModalView(viewModel: vm, themeController: tc, localeStore: loc) }
        .flxSheet(Binding(get: { vm.v1State.isDeviceEditSheetPresented }, set: { vm.v1State.isDeviceEditSheetPresented = $0 })) { V1DeviceEditModalView(viewModel: vm, themeController: tc, localeStore: loc) }
        .flxSheet(Binding(get: { vm.v1State.wave2b.isRuleGroupSheetPresented }, set: { vm.v1State.wave2b.isRuleGroupSheetPresented = $0 })) { V1RuleGroupModalView(viewModel: vm, themeController: tc, localeStore: loc) }
        .flxSheet(Binding(get: { vm.v1State.wave2b.isFallbackSheetPresented }, set: { vm.v1State.wave2b.isFallbackSheetPresented = $0 })) { V1FallbackRuleModalView(viewModel: vm, themeController: tc, localeStore: loc) }
        .background { if attachWindowZeroFouc { WindowZeroFoucHelper(themeController: tc) } }
        .environment(\.layoutDirection, layoutDir)
        .preferredColorScheme(themeController.preference.preferredColorScheme)
        .tint(palette.accent)
        .onChange(of: viewModel.v1State.sidebarToggleNonce) { _, _ in
            guard !viewModel.v1State.isSettingsPushed else { return }
            withAnimation(.easeInOut(duration: 0.16)) {
                isRailCollapsed.toggle()
                FlxSidebarLayoutStore.saveMainCollapsed(isRailCollapsed)
            }
        }
        .flxOnAppear {
            viewModel.icebergState.onOpenSettingsWindow = {
                #if FLX_LEAN_RELEASE
                vm.openSettings(section: vm.activeSettingsSection)
                #else
                openWindow(id: "settings")
                #endif
                NSApp.activate(ignoringOtherApps: true)
            }
            localeStore.prewarmArchiveInBackground()
            if autoStartPolling { viewModel.startPolling(); flxTask { await viewModel.fetchPendingCrash() } }
        }
    }

    // MARK: - Collapsible Left Rail
    private var leftSlimRail: AnyView {
        let brandHdr: AnyView = isRailCollapsed
            ? railToggleButton
                .flxFlexFrame(maxWidth: .infinity, alignment: .center)
                .flxPad(.top, 40).flxPad(.bottom, 14)
            : flxH4(
                7,
                FlxBrandMark(size: 24, isDark: palette.isDark).flxAny(),
                flxText(localeStore.ui("app.title"), 13.5, .semibold, palette.textPrimary).flxTrack(-0.25),
                flxSpacer(0),
                railToggleButton
            )
            .flxFillWLead()
            .flxPad(.top, 40).flxPad(.leading, 12).flxPad(.trailing, 8).flxPad(.bottom, 14)
        let themeFooterItem: AnyView = {
            let cur = themeController.preference
            if isRailCollapsed {
                let tip = flxThemeTooltip(cur, localeStore: localeStore)
                let isHov = hoveredItem == "theme_cycle"
                return _flxPlainBtn(
                    flxThemeModeIcon(cur, size: 17, strokeWidth: 1.30, color: isHov ? palette.textPrimary : palette.textSecondary)
                        .flxFlexFrame(maxWidth: .infinity, alignment: .center)
                        .flxFrame(height: 36)
                        .craftBg(isHov ? palette.rowHoverFill : .clear, radius: 7)
                        .flxShapeRR(7)
                ) {
                    let next = flxNextThemePreference(themeController.preference)
                    flxTask { await viewModel.setThemePreference(next) }
                }
                .flxA11yLabel(tip).flxHelp(tip)
                .flxHover { hoveredItem = $0 ? "theme_cycle" : (hoveredItem == "theme_cycle" ? nil : hoveredItem) }
            }
            return flxThemeSegmentedPill(
                selected: cur,
                palette: palette,
                localeStore: localeStore,
                buttonHeight: 24
            ) { pref in
                flxTask { await viewModel.setThemePreference(pref) }
            }.flxPad(.top, 6)
        }()
        let bottomItems: [AnyView] = [
            railNavButton(
                id: "feedback",
                title: V1Copy.t(localeStore, "反馈"),
                icon: .navFeedback,
                fallbackSymbol: nil,
                isSelected: viewModel.wave3031.isFeedbackSheetPresented,
                badgeDot: nil
            ) {
                viewModel.openFeedbackSheet(fromPendingCrash: false)
            },
            railNavButton(
                id: AppPage.settings.rawValue,
                title: V1Copy.t(localeStore, "设置"),
                icon: .navSettings,
                fallbackSymbol: nil,
                isSelected: viewModel.v1State.isSettingsPushed || viewModel.icebergState.isSettingsWindowPresented,
                badgeDot: (viewModel.releaseScope.showsBuiltinAi && viewModel.totalActiveAiGovernanceCount > 0) ? palette.statusAmber : nil
            ) {
                viewModel.openSettings(section: viewModel.activeSettingsSection)
            },
            themeFooterItem
        ]
        return flxVList(alignment: isRailCollapsed ? .center : .leading, spacing: 0, [
            brandHdr,
            flxVC(2, primaryPages.map { page in
                let isSelected = !viewModel.liveConnState.isSheetPresented
                    && (viewModel.activePage == page || (viewModel.releaseScope == .v1 && page == .connect && viewModel.activePage == .rules))
                return railNavButton(
                    id: page.rawValue,
                    title: pageTitle(for: page),
                    icon: designIcon(for: page),
                    fallbackSymbol: iconName(for: page),
                    isSelected: isSelected,
                    badgeDot: nil
                ) { viewModel.selectPage(page) }
            }).flxPadH(8),
            flxSpacer(16),
            flxVC(2, bottomItems).flxPadH(8).flxPad(.bottom, 8)
        ])
    }

    private var railToggleButton: AnyView {
        _flxPlainBtn(
            flxDesignIcon(.sidebarToggle, size: 19, color: hoveredItem == "rail_toggle" ? palette.textPrimary : palette.textSecondary)
                .flxFrame(width: 26, height: 26).craftBg(hoveredItem == "rail_toggle" ? palette.rowHoverFill : .clear, radius: 6)
        ) {
            withAnimation(.easeInOut(duration: 0.16)) {
                isRailCollapsed.toggle()
                FlxSidebarLayoutStore.saveMainCollapsed(isRailCollapsed)
            }
        }
        .flxA11yLabel(localeStore.ui(isRailCollapsed ? "sidebar.expand" : "sidebar.collapse"))
        .flxHelp(localeStore.ui(isRailCollapsed ? "sidebar.expand" : "sidebar.collapse"))
        .flxHover { hoveredItem = $0 ? "rail_toggle" : (hoveredItem == "rail_toggle" ? nil : hoveredItem) }
    }

    private func railNavButton(id: String, title: String, icon: FlxDesignIconKind?, fallbackSymbol: String?, isSelected: Bool, badgeDot: Color?, action: @escaping () -> Void) -> AnyView {
        let isHovered = hoveredItem == id
        let fg: Color = isSelected ? palette.textPrimary : (isHovered ? palette.textPrimary : palette.textSecondary)
        let iconView: AnyView = icon.map { flxDesignIcon($0, size: 19, color: fg) }
            ?? flxIcon(fallbackSymbol ?? "circle", 13.5, isSelected ? .medium : .regular, fg)
        var items: [AnyView] = [iconView.flxFrame(width: 19, alignment: .center)]
        if !isRailCollapsed {
            items.append(flxFitText(title, size: 13, weight: isSelected ? .semibold : .regular, color: fg, minScale: 0.9))
            items.append(flxSpacer(4))
            if let badgeDot { items.append(CraftStatusDot(color: badgeDot)) }
        }
        return _flxPlainBtn(
            flxHL(9, items)
                .flxFlexFrame(maxWidth: .infinity, alignment: isRailCollapsed ? .center : .leading)
                .flxPadH(isRailCollapsed ? 0 : 10).flxFrame(height: 36)
                .craftBg(isSelected ? palette.sidebarSelectedFill : (isHovered ? palette.rowHoverFill : .clear), radius: 7).flxShapeRR(7),
            action: action
        ).flxA11yLabel(title).flxHelp(title).flxHover { hoveredItem = $0 ? id : (hoveredItem == id ? nil : hoveredItem) }
    }

    private var detailContent: AnyView {
        switch viewModel.activePage {
        case .home:
            return AnyView(HomeOverviewView(viewModel: viewModel, themeController: themeController, localeStore: localeStore))
        case .connect:
            #if !FLX_LEAN_RELEASE
            if viewModel.releaseScope != .v1 {
                return AnyView(ConnectView(viewModel: viewModel, themeController: themeController, localeStore: localeStore, middleColumnWidth: $middleColumnWidth, isRailCollapsed: $isRailCollapsed, initialDetailStripExpanded: initialDetailStripExpanded, initialInspectorPresented: initialInspectorPresented))
            }
            #endif
            return ProxyWorkspaceView(viewModel: viewModel, themeController: themeController, localeStore: localeStore, middleColumnWidth: $middleColumnWidth, isRailCollapsed: $isRailCollapsed, initialDetailStripExpanded: initialDetailStripExpanded, initialInspectorPresented: initialInspectorPresented)
        case .rules:
            #if !FLX_LEAN_RELEASE
            if viewModel.releaseScope != .v1 {
                return AnyView(RulesPageView(viewModel: viewModel, themeController: themeController, localeStore: localeStore))
            }
            #endif
            return ProxyWorkspaceView(viewModel: viewModel, themeController: themeController, localeStore: localeStore, middleColumnWidth: $middleColumnWidth, isRailCollapsed: $isRailCollapsed, initialDetailStripExpanded: initialDetailStripExpanded, initialInspectorPresented: initialInspectorPresented, forceSubTab: .rules)
        case .devices:
            #if !FLX_LEAN_RELEASE
            if viewModel.releaseScope != .v1 {
                return AnyView(DevicesView(viewModel: viewModel, themeController: themeController, localeStore: localeStore, middleColumnWidth: $middleColumnWidth))
            }
            #endif
            return V1MeshView(viewModel: viewModel, themeController: themeController, localeStore: localeStore)
        #if !FLX_LEAN_RELEASE
        case .ai:
            return AnyView(AiGovernanceView(viewModel: viewModel, themeController: themeController, localeStore: localeStore))
        case .logs:
            return AnyView(LogsView(viewModel: viewModel, themeController: themeController, localeStore: localeStore))
        #else
        case .ai, .logs:
            return AnyView(HomeOverviewView(viewModel: viewModel, themeController: themeController, localeStore: localeStore))
        #endif
        case .settings:
            return AnyView(HomeOverviewView(viewModel: viewModel, themeController: themeController, localeStore: localeStore))
        }
    }

    #if !FLX_LEAN_RELEASE
    private var onDemandAiBanner: AnyView {
        guard viewModel.brainState.aiRequiredNoticeVisible else { return AnyView(EmptyView()) }
        return flxHL(8, [
            palette.ic("sparkles", _fs(24, 1, 22)),
            palette.u(localeStore, _Uk.brain_ondemand_notice, _fs(24, 1, 21)).flxLineLimit(1, trunc: .tail),
            flxSpacer(6),
            palette.upb(localeStore, _Uk.brain_ondemand_go_config, nil, _bf(24, 10, 23, false, false)) {
                viewModel.dismissOnDemandAiNotice()
                viewModel.openSettings(section: .aiModels)
            },
            _flxPlainBtn(palette.ic("xmark", _fs(20, 1, 22)).flxFrame(width: 22, height: 22)) {
                viewModel.dismissOnDemandAiNotice()
            }
        ])
        .flxPadH(14).flxFrame(height: 36)
        .craftElevatedCard(palette: palette, cornerRadius: 10)
        .flxPad(.top, 10).flxPadH(20)
    }
    #endif

    private func designIcon(for page: AppPage) -> FlxDesignIconKind? {
        switch page {
        case .home: return .navHome
        case .connect: return .navProxy
        case .devices: return .navMesh
        case .settings: return .navSettings
        case .rules, .ai, .logs: return nil
        }
    }

    private func iconName(for page: AppPage) -> String {
        switch page {
        case .home: return "house"
        case .connect: return "globe"
        case .rules: return "line.3.horizontal.decrease.circle"
        case .devices: return "laptopcomputer.and.iphone"
        case .ai: return "sparkles"
        case .logs: return "waveform.path.ecg"
        case .settings: return "gearshape"
        }
    }

    private func pageTitle(for page: AppPage) -> String {
        if viewModel.releaseScope == .v1 {
            if page == .home { return V1Copy.t(localeStore, "首页") }
            if page == .connect { return V1Copy.t(localeStore, "代理") }
            if page == .devices { return V1Copy.t(localeStore, "组网") }
        }
        return localeStore.ui(titleKey(for: page))
    }

    private func titleKey(for page: AppPage) -> String {
        switch page {
        case .home: return "nav.home"
        case .connect: return "nav.nodes"
        case .rules: return "nav.rules"
        case .devices: return "nav.mesh"
        case .ai: return "nav.ai"
        case .logs: return "nav.logs"
        case .settings: return "nav.settings"
        }
    }
}
