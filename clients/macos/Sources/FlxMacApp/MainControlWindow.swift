// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Family-aligned 3-column macOS workbench (`920 × 620`, min `780 × 520`):
/// - Collapsible left navigation rail (`152 pt` expanded / `68 pt` icon-only collapsed)
///   with 6 core pillars (`Home` / `Nodes` / `Rules` / `Mesh` / `AI` / `Logs`) and bottom Theme + `Settings`
/// - Resizable middle list column (`220...340 pt`) with `0.5 pt` hairline + `6 pt` drag hot-zone
/// - Clean right detail stage following exact `emo` / `mgo` / `Magpie` tokens and single emerald accent
struct MainControlWindow: View {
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
    @State private var isThemePopoverPresented: Bool = false
    @State private var hoveredThemeOption: ThemePreference?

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

    private let primaryPages: [AppPage] = [.home, .connect, .rules, .devices, .ai, .logs]

    var body: some View {
        let layoutDir: LayoutDirection = localeStore.direction == .rtl ? .rightToLeft : .leftToRight

        HStack(spacing: 0) {
            leftSlimRail
                .frame(width: isRailCollapsed ? 68 : 152)
                .frame(maxHeight: .infinity)
                .background(palette.rail)

            Rectangle()
                .fill(palette.hairline)
                .frame(width: 0.5)
                .frame(maxHeight: .infinity)

            detailContent
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(palette.stage)
                .overlay(alignment: .top) {
                    if let toast = viewModel.visibleToastForCurrentPage {
                        PageToastBannerView(toast: toast, palette: palette) {
                            viewModel.dismissToast()
                        }
                        .padding(.top, 12)
                        .padding(.horizontal, 20)
                        .transition(.move(edge: .top).combined(with: .opacity))
                    }
                }
                .animation(.easeInOut(duration: 0.18), value: viewModel.visibleToastForCurrentPage?.id)
        }
        .ignoresSafeArea(.container, edges: .top)
        .frame(minWidth: 780, minHeight: 520)
        .sheet(isPresented: $viewModel.isAddSheetPresented) {
            AddNodeSheetView(
                viewModel: viewModel,
                themeController: themeController,
                localeStore: localeStore
            )
        }
        .sheet(isPresented: $viewModel.isSubManagerSheetPresented) {
            SubscriptionManagerSheetView(
                viewModel: viewModel,
                themeController: themeController,
                localeStore: localeStore
            )
        }
        .sheet(isPresented: $viewModel.isAddRuleSheetPresented, onDismiss: {
            viewModel.pendingDroppedApp = nil
        }) {
            AddRuleSheetView(
                viewModel: viewModel,
                themeController: themeController,
                localeStore: localeStore
            )
        }
        .sheet(isPresented: $viewModel.isPairSheetPresented, onDismiss: {
            viewModel.clearPairingCode()
        }) {
            PairDeviceSheetView(
                viewModel: viewModel,
                themeController: themeController,
                localeStore: localeStore
            )
        }
        .background {
            if attachWindowZeroFouc {
                WindowZeroFoucHelper(themeController: themeController)
            }
        }
        .environment(\.layoutDirection, layoutDir)
        .preferredColorScheme(themeController.preference.preferredColorScheme)
        .onAppear {
            if autoStartPolling {
                viewModel.startPolling()
            }
        }
    }

    // MARK: - Collapsible Left Rail
    private var leftSlimRail: some View {
        VStack(alignment: isRailCollapsed ? .center : .leading, spacing: 0) {
            HStack(spacing: 6) {
                if !isRailCollapsed {
                    FlxBrandMark(size: 18)
                    Text(localeStore.ui("app.title"))
                        .font(.system(size: 13.5, weight: .semibold))
                        .tracking(-0.25)
                        .foregroundStyle(palette.textPrimary)
                    Spacer(minLength: 0)
                }
                Button {
                    withAnimation(.easeInOut(duration: 0.16)) { isRailCollapsed.toggle() }
                } label: {
                    Image(systemName: "sidebar.left")
                        .font(.system(size: 13, weight: .regular))
                        .foregroundStyle(hoveredItem == "rail_toggle" ? palette.textPrimary : palette.textSecondary)
                        .frame(width: 26, height: 26)
                        .background(
                            hoveredItem == "rail_toggle" ? palette.rowHoverFill : .clear,
                            in: RoundedRectangle(cornerRadius: 6, style: .continuous)
                        )
                }
                .buttonStyle(.plain)
                .onHover { hovering in
                    hoveredItem = hovering ? "rail_toggle" : (hoveredItem == "rail_toggle" ? nil : hoveredItem)
                }
            }
            .padding(.top, 38)
            .padding(.horizontal, isRailCollapsed ? 0 : 12)
            .padding(.bottom, 14)

            // Top 6 core pillars: Home / Nodes / Rules / Mesh / AI / Logs
            VStack(spacing: 4) {
                ForEach(primaryPages) { page in
                    railNavButton(
                        id: page.rawValue,
                        title: localeStore.ui(titleKey(for: page)),
                        symbol: iconName(for: page),
                        isSelected: viewModel.activePage == page,
                        badgeDot: page == .ai && viewModel.totalActiveAiGovernanceCount > 0
                            ? palette.statusAmber
                            : (page == .home && viewModel.isProtectedActive ? palette.statusGreen : nil)
                    ) {
                        viewModel.selectPage(page)
                    }
                }
            }
            .padding(.horizontal, isRailCollapsed ? 8 : 10)

            Spacer(minLength: 16)

            // Bottom fixed: Theme popover trigger directly above Settings (mgo / emo signature)
            VStack(spacing: 4) {
                railNavButton(
                    id: "quick_theme",
                    title: localeStore.ui("prefs.theme.\(themeController.preference.rawValue)"),
                    symbol: themeSymbol(for: themeController.preference),
                    isSelected: isThemePopoverPresented,
                    badgeDot: nil
                ) {
                    isThemePopoverPresented.toggle()
                }
                .popover(isPresented: $isThemePopoverPresented, arrowEdge: .trailing) {
                    themePopoverMenu
                }

                railNavButton(
                    id: AppPage.settings.rawValue,
                    title: localeStore.ui("nav.settings"),
                    symbol: "gearshape",
                    isSelected: viewModel.activePage == .settings,
                    badgeDot: nil
                ) {
                    viewModel.selectPage(.settings)
                }
            }
            .padding(.horizontal, isRailCollapsed ? 8 : 10)
            .padding(.bottom, 14)
        }
    }

    private var themePopoverMenu: some View {
        VStack(spacing: 2) {
            ForEach(ThemePreference.allCases) { pref in
                let isSelected = themeController.preference == pref
                let isHovered = hoveredThemeOption == pref
                Button {
                    isThemePopoverPresented = false
                    Task { await viewModel.setThemePreference(pref) }
                } label: {
                    HStack(spacing: 9) {
                        Image(systemName: themeSymbol(for: pref))
                            .font(.system(size: 13, weight: .regular))
                            .foregroundStyle(isSelected ? palette.textPrimary : palette.textSecondary)
                            .frame(width: 16, alignment: .center)

                        Text(localeStore.ui("prefs.theme.\(pref.rawValue)"))
                            .font(.system(size: 12.5, weight: isSelected ? .medium : .regular))
                            .foregroundStyle(palette.textPrimary)

                        Spacer(minLength: 16)

                        if isSelected {
                            Image(systemName: "checkmark")
                                .font(.system(size: 11, weight: .semibold))
                                .foregroundStyle(palette.textPrimary)
                        }
                    }
                    .padding(.horizontal, 10)
                    .frame(height: 30)
                    .background {
                        if isSelected {
                            RoundedRectangle(cornerRadius: 6, style: .continuous)
                                .fill(palette.rowSelectedFill)
                        } else if isHovered {
                            RoundedRectangle(cornerRadius: 6, style: .continuous)
                                .fill(palette.rowHoverFill)
                        }
                    }
                    .contentShape(RoundedRectangle(cornerRadius: 6, style: .continuous))
                }
                .buttonStyle(.plain)
                .onHover { hovering in
                    hoveredThemeOption = hovering ? pref : (hoveredThemeOption == pref ? nil : hoveredThemeOption)
                }
            }
        }
        .padding(6)
        .frame(width: 146)
        .background(palette.cardSurface)
    }

    private func themeSymbol(for pref: ThemePreference) -> String {
        switch pref {
        case .system: return "circle.lefthalf.filled"
        case .light: return "sun.max"
        case .dark: return "moon"
        }
    }

    private func railNavButton(
        id: String,
        title: String,
        symbol: String,
        isSelected: Bool,
        badgeDot: Color?,
        action: @escaping () -> Void
    ) -> some View {
        let isHovered = hoveredItem == id
        return Button(action: action) {
            HStack(spacing: 9) {
                Image(systemName: symbol)
                    .font(.system(size: 13.5, weight: isSelected ? .medium : .regular))
                    .foregroundStyle(isSelected ? palette.textPrimary : palette.textSecondary)
                    .frame(width: 18, alignment: .center)

                if !isRailCollapsed {
                    Text(title)
                        .font(.system(size: 13, weight: isSelected ? .semibold : .regular))
                        .foregroundStyle(isSelected ? palette.textPrimary : palette.textSecondary)
                        .lineLimit(1)

                    Spacer(minLength: 4)

                    if let badgeDot {
                        CraftStatusDot(color: badgeDot, size: 6)
                    }
                }
            }
            .frame(maxWidth: .infinity, alignment: isRailCollapsed ? .center : .leading)
            .padding(.horizontal, isRailCollapsed ? 0 : 10)
            .frame(height: 32)
            .background {
                if isSelected {
                    RoundedRectangle(cornerRadius: 8, style: .continuous)
                        .fill(palette.rowSelectedFill)
                } else if isHovered {
                    RoundedRectangle(cornerRadius: 8, style: .continuous)
                        .fill(palette.rowHoverFill)
                }
            }
            .contentShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
        }
        .buttonStyle(.plain)
        .help(title)
        .onHover { hovering in
            hoveredItem = hovering ? id : (hoveredItem == id ? nil : hoveredItem)
        }
    }

    @ViewBuilder
    private var detailContent: some View {
        switch viewModel.activePage {
        case .home:
            HomeOverviewView(viewModel: viewModel, themeController: themeController, localeStore: localeStore)
        case .connect:
            ConnectView(
                viewModel: viewModel,
                themeController: themeController,
                localeStore: localeStore,
                middleColumnWidth: $middleColumnWidth,
                isRailCollapsed: $isRailCollapsed,
                initialDetailStripExpanded: initialDetailStripExpanded,
                initialInspectorPresented: initialInspectorPresented
            )
        case .rules:
            RulesPageView(viewModel: viewModel, themeController: themeController, localeStore: localeStore)
        case .devices:
            DevicesView(viewModel: viewModel, themeController: themeController, localeStore: localeStore, middleColumnWidth: $middleColumnWidth)
        case .ai:
            AiGovernanceView(viewModel: viewModel, themeController: themeController, localeStore: localeStore)
        case .logs:
            LogsView(viewModel: viewModel, themeController: themeController, localeStore: localeStore)
        case .settings:
            SettingsView(viewModel: viewModel, themeController: themeController, localeStore: localeStore)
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
