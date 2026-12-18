// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// Family-aligned 3-column macOS workbench (`920 × 620`, min `780 × 520`):
/// - Collapsible left navigation rail (`152 pt` expanded / `68 pt` icon-only collapsed)
///   with 4 focused core pillars (`Home` / `Nodes` / `Rules` / `Mesh`) and bottom `Live Connections` + `Settings`
/// - Resizable middle list column (`220...340 pt`) with `0.5 pt` hairline + `6 pt` drag hot-zone
/// - Clean right detail stage following exact `lux-ui-design` obsidian charcoal tokens and Strategy B monochrome accent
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
        self._isRailCollapsed = State(initialValue: initialInspectorPresented)
    }

    private var palette: FlxCraftPalette {
        FlxCraftPalette.resolve(themeController.resolvedTheme)
    }

    private let primaryPages: [AppPage] = AppPage.sidebarPrimaryPages

    private var liveConnectionsPresented: Binding<Bool> {
        Binding(
            get: { viewModel.liveConnState.isSheetPresented },
            set: { next in
                if next { viewModel.openLiveConnectionsSheet() } else { viewModel.closeLiveConnectionsSheet() }
            }
        )
    }

    var body: AnyView {
        let layoutDir: LayoutDirection = localeStore.direction == .rtl ? .rightToLeft : .leftToRight
        var stageZ: [AnyView] = [
            flxVList(spacing: 0, [
                Wave30CrashBanner.view(viewModel: viewModel, palette: palette, localeStore: localeStore),
                onDemandAiBanner,
                detailContent.flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity)
            ])
            .flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity).flxFillBg(palette.stage)
            .overlay(alignment: .top) {
                flxVList(spacing: 8, [
                    IcebergSettingsUI.deadManBannerOverlay(viewModel: viewModel, localeStore: localeStore, palette: palette),
                    viewModel.visibleToastForCurrentPage.map { toast in
                        PageToastBannerView(toast: toast, palette: palette) { viewModel.dismissToast() }
                            .flxPad(.top, 12).flxPad(.horizontal, 20).transition(.move(edge: .top).combined(with: .opacity))
                            .flxAny()
                    } ?? AnyView(EmptyView())
                ])
            }
            .overlay(alignment: .bottomTrailing) {
                IcebergSettingsUI.undoToastOverlay(viewModel: viewModel, localeStore: localeStore, palette: palette)
            }
            .animation(.easeInOut(duration: 0.18), value: viewModel.visibleToastForCurrentPage?.id).flxAny()
        ]
        if viewModel.icebergState.isCommandPalettePresented {
            stageZ.append(AnyView(IcebergCommandPaletteView(viewModel: viewModel, localeStore: localeStore, palette: palette)))
        }
        if viewModel.icebergState.activeConfirmPrompt != nil {
            stageZ.append(IcebergSettingsUI.confirmModalOverlay(viewModel: viewModel, localeStore: localeStore, palette: palette))
        }
        if viewModel.permissionCenter.activePrePrompt != nil {
            stageZ.append(FlxPermissionsUI.prePromptSheet(viewModel: viewModel, palette: palette, localeStore: localeStore))
        }
        if viewModel.brainState.isShareModalPresented {
            stageZ.append(FlxBrainShareUI.modalOverlay(viewModel: viewModel, localeStore: localeStore, palette: palette))
        }

        return flxHList(spacing: 0, [
            leftSlimRail.flxFrame(width: isRailCollapsed ? 68 : 152).flxFlexFrame(maxHeight: .infinity).flxFillBg(palette.rail),
            Rectangle().fill(palette.hairline).flxFrame(width: 0.5).flxFlexFrame(maxHeight: .infinity),
            flxZList(alignment: .center, stageZ).flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity)
        ])
        .ignoresSafeArea(.container, edges: .top)
        .flxFlexFrame(minWidth: 780, minHeight: 520)
        .sheet(isPresented: $viewModel.isAddSheetPresented) { AddNodeSheetView(viewModel: viewModel, themeController: themeController, localeStore: localeStore) }
        .sheet(isPresented: $viewModel.isSubManagerSheetPresented) { SubscriptionManagerSheetView(viewModel: viewModel, themeController: themeController, localeStore: localeStore) }
        .sheet(isPresented: $viewModel.isAddRuleSheetPresented, onDismiss: { viewModel.pendingDroppedApp = nil; viewModel.editingRule = nil }) {
            AddRuleSheetView(viewModel: viewModel, themeController: themeController, localeStore: localeStore)
        }
        .sheet(isPresented: $viewModel.isPairSheetPresented, onDismiss: { viewModel.clearPairingCode() }) {
            PairDeviceSheetView(viewModel: viewModel, themeController: themeController, localeStore: localeStore)
        }
        .sheet(isPresented: $viewModel.wave3031.isFeedbackSheetPresented) { FeedbackSheetView(viewModel: viewModel, themeController: themeController, localeStore: localeStore) }
        .sheet(isPresented: $viewModel.wave3031.isGroupSheetPresented) { OutboundGroupSheetView(viewModel: viewModel, themeController: themeController, localeStore: localeStore) }
        .sheet(isPresented: $viewModel.wave3031.isNewCircleSheetPresented) { NewCircleSheetView(viewModel: viewModel, themeController: themeController, localeStore: localeStore) }
        .sheet(isPresented: liveConnectionsPresented, onDismiss: { viewModel.closeLiveConnectionsSheet() }) {
            LiveConnectionsSheetView(viewModel: viewModel, themeController: themeController, localeStore: localeStore)
        }
        .background { if attachWindowZeroFouc { WindowZeroFoucHelper(themeController: themeController) } }
        .environment(\.layoutDirection, layoutDir)
        .preferredColorScheme(themeController.preference.preferredColorScheme)
        .tint(palette.accent)
        .flxOnAppear {
            viewModel.icebergState.onOpenSettingsWindow = {
                openWindow(id: "settings")
                NSApp.activate(ignoringOtherApps: true)
            }
            localeStore.prewarmArchiveInBackground()
            if autoStartPolling { viewModel.startPolling(); flxTask { await viewModel.fetchPendingCrash() } }
        }
    }

    // MARK: - Collapsible Left Rail
    private var leftSlimRail: AnyView {
        let brandHdr: AnyView = isRailCollapsed
            ? FlxBrandMark(size: 24, isDark: palette.isDark).flxPad(.top, 38).flxPad(.bottom, 14)
            : flxHList(spacing: 7, [
                FlxBrandMark(size: 24, isDark: palette.isDark).flxAny(),
                flxText(localeStore.ui("app.title"), 13.5, .semibold, palette.textPrimary).flxTrack(-0.25),
                flxSpacer(0), railToggleButton
            ]).flxPad(.top, 38).flxPad(.horizontal, 12).flxPad(.bottom, 14)
        let activeConnCount = max(
            viewModel.liveConnState.stats?.activeCount ?? viewModel.liveConnState.activeCount,
            max(Int(viewModel.trafficStats.activeConnections), viewModel.recentConnections.filter(\.active).count)
        )
        var bottomItems: [AnyView] = []
        if isRailCollapsed { bottomItems.append(railToggleButton.flxFrame(height: 32)) }
        bottomItems.append(railNavButton(
            id: "live_connections",
            title: localeStore.ui("liveconn.open_entry"),
            symbol: "arrow.left.arrow.right",
            isSelected: viewModel.liveConnState.isSheetPresented,
            badgeDot: activeConnCount > 0 ? palette.statusGreen : nil
        ) {
            viewModel.openLiveConnectionsSheet()
        })
        bottomItems.append(railNavButton(
            id: AppPage.settings.rawValue,
            title: localeStore.ui("nav.settings"),
            symbol: "gearshape",
            isSelected: viewModel.icebergState.isSettingsWindowPresented,
            badgeDot: viewModel.totalActiveAiGovernanceCount > 0 ? palette.statusAmber : nil
        ) {
            viewModel.openSettings(section: viewModel.activeSettingsSection)
        })
        return flxVList(alignment: isRailCollapsed ? .center : .leading, spacing: 0, [
            brandHdr,
            flxVList(spacing: 4, primaryPages.map { page in
                railNavButton(
                    id: page.rawValue, title: localeStore.ui(titleKey(for: page)), symbol: iconName(for: page),
                    isSelected: viewModel.activePage == page,
                    badgeDot: page == .home && viewModel.isProtectedActive ? palette.statusGreen : nil
                ) { viewModel.selectPage(page) }
            }).flxPad(.horizontal, isRailCollapsed ? 8 : 10),
            flxSpacer(16),
            flxVList(spacing: 4, bottomItems).flxPad(.horizontal, isRailCollapsed ? 8 : 10).flxPad(.bottom, 14)
        ])
    }

    private var railToggleButton: AnyView {
        _flxPlainBtn(
            flxIcon("sidebar.left", 13, .regular, hoveredItem == "rail_toggle" ? palette.textPrimary : palette.textSecondary)
                .flxFrame(width: 26, height: 26).craftBg(hoveredItem == "rail_toggle" ? palette.rowHoverFill : .clear, radius: 6)
        ) { withAnimation(.easeInOut(duration: 0.16)) { isRailCollapsed.toggle() } }
        .flxHover { hoveredItem = $0 ? "rail_toggle" : (hoveredItem == "rail_toggle" ? nil : hoveredItem) }
    }

    private func railNavButton(id: String, title: String, symbol: String, isSelected: Bool, badgeDot: Color?, action: @escaping () -> Void) -> AnyView {
        let isHovered = hoveredItem == id
        var items: [AnyView] = [flxIcon(symbol, 13.5, isSelected ? .medium : .regular, isSelected ? palette.textPrimary : palette.textSecondary).flxFrame(width: 18, alignment: .center)]
        if !isRailCollapsed {
            items.append(flxText(title, 13, isSelected ? .semibold : .regular, isSelected ? palette.textPrimary : palette.textSecondary).flxLineLimit(1))
            items.append(flxSpacer(4))
            if let badgeDot { items.append(CraftStatusDot(color: badgeDot, size: 6)) }
        }
        return _flxPlainBtn(
            flxHList(spacing: 9, items)
                .flxFlexFrame(maxWidth: .infinity, alignment: isRailCollapsed ? .center : .leading)
                .flxPad(.horizontal, isRailCollapsed ? 0 : 10).flxFrame(height: 32)
                .craftBg(isSelected ? palette.rowSelectedFill : (isHovered ? palette.rowHoverFill : .clear), radius: 8).flxShapeRR(8),
            action: action
        ).flxHelp(title).flxHover { hoveredItem = $0 ? id : (hoveredItem == id ? nil : hoveredItem) }
    }

    private var detailContent: AnyView {
        switch viewModel.activePage {
        case .home:
            return AnyView(HomeOverviewView(viewModel: viewModel, themeController: themeController, localeStore: localeStore))
        case .connect:
            return AnyView(ConnectView(
                viewModel: viewModel,
                themeController: themeController,
                localeStore: localeStore,
                middleColumnWidth: $middleColumnWidth,
                isRailCollapsed: $isRailCollapsed,
                initialDetailStripExpanded: initialDetailStripExpanded,
                initialInspectorPresented: initialInspectorPresented
            ))
        case .rules:
            return AnyView(RulesPageView(viewModel: viewModel, themeController: themeController, localeStore: localeStore))
        case .devices:
            return AnyView(DevicesView(viewModel: viewModel, themeController: themeController, localeStore: localeStore, middleColumnWidth: $middleColumnWidth))
        case .ai:
            return AnyView(AiGovernanceView(viewModel: viewModel, themeController: themeController, localeStore: localeStore))
        case .logs:
            return AnyView(LogsView(viewModel: viewModel, themeController: themeController, localeStore: localeStore))
        case .settings:
            return AnyView(HomeOverviewView(viewModel: viewModel, themeController: themeController, localeStore: localeStore))
        }
    }

    private var onDemandAiBanner: AnyView {
        guard viewModel.brainState.aiRequiredNoticeVisible else { return AnyView(EmptyView()) }
        return flxHList(spacing: 8, [
            flxIcon("sparkles", 12, .medium, palette.textSecondary),
            flxText(localeStore.ui("brain.ondemand.notice"), 12, .medium, palette.textPrimary).flxLineLimit(1, trunc: .tail),
            flxSpacer(6),
            CraftPrimaryButton(title: localeStore.ui("brain.ondemand.go_config"), height: 24, horizontalPadding: 10, fontSize: 11.5, palette: palette) {
                viewModel.dismissOnDemandAiNotice()
                viewModel.openSettings(section: .aiModels)
            },
            _flxPlainBtn(flxIcon("xmark", 10, .medium, palette.textSecondary).flxFrame(width: 22, height: 22)) {
                viewModel.dismissOnDemandAiNotice()
            }
        ])
        .flxPad(.horizontal, 14).flxFrame(height: 36)
        .craftElevatedCard(palette: palette, cornerRadius: 10)
        .flxPad(.top, 10).flxPad(.horizontal, 20)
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
