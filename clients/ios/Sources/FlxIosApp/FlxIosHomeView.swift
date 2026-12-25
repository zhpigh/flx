// SPDX-License-Identifier: Apache-2.0

import Foundation
import FlxIosCore
import FlxIosModels
#if canImport(SwiftUI)
import SwiftUI
#endif
#if canImport(ActivityKit) && os(iOS)
import ActivityKit
#endif

#if canImport(ActivityKit) && os(iOS)
/// Live Activities & Dynamic Island payload for active tunnel visibility.
public struct FlxTunnelLiveActivityAttributes: ActivityAttributes {
    public struct ContentState: Codable, Hashable {
        public let connected: Bool
        public let exitIso: String
        public let exitCity: String
        public let rttMs: Int
        public let activeAiLeases: Int
        public let mode: FlxRoutingMode
    }
    public let profileName: String
}
#endif

#if canImport(SwiftUI)
public enum FlxIosTab: String, CaseIterable, Identifiable {
    case home
    case proxy
    case mesh
    case feedback
    case settings
    public var id: String { rawValue }
}

/// Adaptive iOS / iPadOS V1 root shell:
/// - iPadOS regular width: full-bleed 3-nav sidebar (Home / Proxy / Mesh + footer Feedback / Settings)
///   + pushed full-window Settings (6 V1 tabs) + 4-column 3-line Home summary.
/// - iPhone compact width: 5 bottom tabs (Home / Proxy / Mesh / Feedback / Settings)
///   + 2x2 Home grid with all 4 cells showing 3 uniform lines.
/// - V1 scope defaults: `showBuiltinAi = false`, `showLiveConns = false`, hides desktop proxy/TUN toggle.
public struct FlxIosHomeView: View {
    @ObservedObject private var themeStore: FlxIosThemeStore
    @ObservedObject private var viewModel: FlxIosViewModel
    @ObservedObject private var wave3031Store: FlxIosWave3031Store
    @ObservedObject private var v1Store: FlxIosV1Store
    @Environment(\.colorScheme) private var systemScheme
    @Environment(\.displayScale) private var displayScale
    #if os(iOS)
    @Environment(\.horizontalSizeClass) private var horizontalSizeClass
    #endif

    @State private var selectedTab: FlxIosTab = .home
    @State private var proxySubTab: Int = 0
    @State private var isSidebarCollapsed: Bool = false
    @State private var settingsOpen: Bool = false
    @State private var settingsTab: FlxV1SettingsTab = .general
    @State private var showFeedbackModal: Bool = false
    @State private var showRuleDbSheet: Bool = false
    @State private var showMeshSelfSheet: Bool = false
    @State private var showPairSheet: Bool = false
    @State private var pairSheetShareTab: Bool = false

    public init(
        themeStore: FlxIosThemeStore = FlxIosThemeStore(),
        viewModel: FlxIosViewModel = FlxIosViewModel(),
        wave3031Store: FlxIosWave3031Store = FlxIosWave3031Store(),
        v1Store: FlxIosV1Store = FlxIosV1Store()
    ) {
        self.themeStore = themeStore
        self.viewModel = viewModel
        self.wave3031Store = wave3031Store
        self.v1Store = v1Store
    }

    private var palette: FlxIosPalette {
        themeStore.palette(systemIsDark: systemScheme == .dark)
    }

    private var hairlinePx: CGFloat {
        FlxMobileMetrics.physicalHairlinePt(displayScale: displayScale)
    }

    private var isIpadRegular: Bool {
        #if os(iOS)
        return horizontalSizeClass == .regular
        #else
        return true
        #endif
    }

    public var body: some View {
        Group {
            if isIpadRegular {
                ipadDesktopLayout
            } else {
                iphoneMobileLayout
            }
        }
        .background(palette.bgCanvas.color.ignoresSafeArea())
        .preferredColorScheme(themeStore.preferredColorScheme)
        .sheet(isPresented: $showFeedbackModal) {
            FlxIosZeroTabFeedbackModal(
                v1Store: v1Store,
                wave3031Store: wave3031Store,
                knownHosts: viewModel.nodes.map(\.server),
                palette: palette
            )
        }
        .sheet(isPresented: $showRuleDbSheet) {
            FlxIosRuleDbSheet(v1Store: v1Store, viewModel: viewModel, palette: palette)
        }
        .sheet(isPresented: $showMeshSelfSheet) {
            FlxIosMeshSelfSettingsSheet(v1Store: v1Store, palette: palette)
        }
        .sheet(isPresented: $showPairSheet) {
            FlxIosPairSheetView(
                viewModel: viewModel,
                wave3031Store: wave3031Store,
                palette: palette,
                initialShareTab: pairSheetShareTab
            )
        }
    }

    // MARK: - iPadOS Landscape Split Sidebar + Pushed Full-Window Settings

    private var ipadDesktopLayout: some View {
        VStack(spacing: 0) {
            FlxIosIpadTopStatusChrome(palette: palette)
            if settingsOpen {
                FlxIosPushedSettingsView(
                    themeStore: themeStore,
                    wave3031Store: wave3031Store,
                    v1Store: v1Store,
                    palette: palette,
                    selectedTab: $settingsTab,
                    onBack: { settingsOpen = false }
                )
            } else {
                HStack(spacing: 0) {
                    FlxIosIpadSidebar(
                        themeStore: themeStore,
                        palette: palette,
                        selectedTab: $selectedTab,
                        isCollapsed: $isSidebarCollapsed,
                        onFeedback: { showFeedbackModal = true },
                        onSettings: { settingsOpen = true }
                    )
                    Rectangle()
                        .fill(palette.borderHairline.color)
                        .frame(width: hairlinePx)
                    detailContent
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                        .background(palette.bgCanvas.color)
                }
            }
        }
    }

    // MARK: - iPhone Top Chrome + Canvas + Bottom 5-Tab Bar

    private var iphoneMobileLayout: some View {
        VStack(spacing: 0) {
            FlxIosMobileTopChromeBar(
                title: selectedTab == .home ? "flx" : mobileTabTitle(selectedTab),
                showBrand: selectedTab == .home,
                palette: palette
            ) {
                if selectedTab == .home {
                    Button(viewModel.connected ? "Connected" : "Off") { viewModel.connected.toggle() }
                        .font(.system(size: 12, weight: .semibold))
                        .padding(.horizontal, 12)
                        .frame(minHeight: 30)
                        .background(viewModel.connected ? palette.accent.color : palette.bgTrack.color)
                        .foregroundColor(viewModel.connected ? palette.accentContrast.color : palette.textPrimary.color)
                        .clipShape(Capsule())
                }
            }

            Group {
                switch selectedTab {
                case .home: homeTab
                case .proxy: proxyTab
                case .mesh: meshTab
                case .feedback:
                    FlxIosZeroTabFeedbackModal(
                        v1Store: v1Store,
                        wave3031Store: wave3031Store,
                        knownHosts: viewModel.nodes.map(\.server),
                        palette: palette
                    )
                case .settings:
                    FlxIosSettingsMobileList(
                        themeStore: themeStore,
                        wave3031Store: wave3031Store,
                        v1Store: v1Store,
                        palette: palette,
                        selectedTab: $settingsTab
                    )
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(palette.bgCanvas.color)

            FlxIosMobileBottomTabBar(selectedTab: $selectedTab, palette: palette)
        }
    }

    @ViewBuilder
    private var detailContent: some View {
        switch selectedTab {
        case .home: homeTab
        case .proxy: proxyTab
        case .mesh: meshTab
        case .feedback:
            FlxIosZeroTabFeedbackModal(
                v1Store: v1Store,
                wave3031Store: wave3031Store,
                knownHosts: viewModel.nodes.map(\.server),
                palette: palette
            )
        case .settings:
            FlxIosPushedSettingsView(
                themeStore: themeStore,
                wave3031Store: wave3031Store,
                v1Store: v1Store,
                palette: palette,
                selectedTab: $settingsTab,
                onBack: { selectedTab = .home }
            )
        }
    }

    // MARK: - Home (4-column 3-line on iPadOS / 2x2 3-line uniform grid on iPhone)

    @ViewBuilder
    private var homeTab: some View {
        let cells = v1Store.buildHomeSummaryCells(viewModel: viewModel)
        let hasNodes = !viewModel.nodes.isEmpty
        let hasPeers = !viewModel.peers.isEmpty
        if !hasNodes && !hasPeers {
            FlxIosSceneZeroView(
                isIpadRegular: isIpadRegular, palette: palette, hairlinePx: hairlinePx,
                onAddProxy: { selectedTab = .proxy },
                onOpenPair: { share in pairSheetShareTab = share; showPairSheet = true }
            )
            .background(palette.bgCanvas.color)
        } else {
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    if !isIpadRegular {
                        FlxIosMobileProxyHeroCard(connected: $viewModel.connected, palette: palette, hairlinePx: hairlinePx)
                    } else {
                        HStack {
                            HStack(spacing: 8) {
                                FlxIosBrandMark(size: 22, isDark: palette.isDark)
                                Text("flx").font(.system(size: 18, weight: .semibold)).foregroundColor(palette.textPrimary.color)
                            }
                            Spacer()
                            Button(viewModel.connected ? "Connected" : "Off") { viewModel.connected.toggle() }
                                .font(.system(size: 13, weight: .semibold))
                                .padding(.horizontal, 14).frame(minHeight: 36)
                                .background(viewModel.connected ? palette.accent.color : palette.bgTrack.color)
                                .foregroundColor(viewModel.connected ? palette.accentContrast.color : palette.textPrimary.color)
                                .clipShape(Capsule()).buttonStyle(FlxIosPressFeedbackStyle())
                        }
                    }

                    summaryGrid(cells)

                    if !hasNodes {
                        FlxIosProxyEmptyCard(palette: palette, hairlinePx: hairlinePx) { selectedTab = .proxy }
                    }
                    if !hasPeers {
                        FlxIosMeshEmptyCard(palette: palette, hairlinePx: hairlinePx) { share in
                            pairSheetShareTab = share; showPairSheet = true
                        }
                    }
                    FlxIosActiveExitsCapsule(summary: wave3031Store.activeExitSummary, palette: palette)
                }
                .padding(FlxMobileMetrics.stagePaddingPt)
            }
            .background(palette.bgCanvas.color)
        }
    }

    private func summaryGrid(_ cells: [FlxHomeSummaryCell]) -> some View {
        let twoCol = LazyVGrid(columns: [GridItem(.flexible(), spacing: 0), GridItem(.flexible(), spacing: 0)], spacing: 0) {
            ForEach(Array(cells.enumerated()), id: \.element.id) { idx, cell in
                summaryCellView(cell, leadingDivider: idx % 2 == 1, topDivider: idx >= 2)
            }
        }
        return Group {
            if isIpadRegular {
                ViewThatFits(in: .horizontal) {
                    HStack(spacing: 0) {
                        ForEach(Array(cells.enumerated()), id: \.element.id) { idx, cell in
                            summaryCellView(cell, leadingDivider: idx > 0, topDivider: false)
                        }
                    }.frame(minWidth: 680)
                    twoCol
                }
            } else {
                twoCol
            }
        }
        .background(palette.bgElevated.color)
        .clipShape(RoundedRectangle(cornerRadius: 10))
        .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(palette.borderHairline.color, lineWidth: hairlinePx))
    }

    private func summaryCellView(_ cell: FlxHomeSummaryCell, leadingDivider: Bool, topDivider: Bool) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(cell.line1Label).font(.system(size: 10.5)).foregroundColor(palette.textMuted.color).lineLimit(1).minimumScaleFactor(0.85)
            Text(cell.line2Value).font(.system(size: 13, weight: .semibold)).foregroundColor(palette.textPrimary.color).lineLimit(1).minimumScaleFactor(0.85)
            Text(cell.line3Detail).font(.system(size: 10.5, design: .monospaced)).foregroundColor(palette.textSecondary.color).lineLimit(1).minimumScaleFactor(0.85)
        }
        .frame(maxWidth: .infinity, alignment: .leading).padding(12)
        .overlay(alignment: .leading) { if leadingDivider { Rectangle().fill(palette.borderHairline.color).frame(width: hairlinePx) } }
        .overlay(alignment: .top) { if topDivider { Rectangle().fill(palette.borderHairline.color).frame(height: hairlinePx) } }
    }

    // MARK: - Proxy (Subs+Nodes & Rules; Live Conns hidden in V1)

    private var proxyTab: some View {
        VStack(spacing: 0) {
            HStack(spacing: 6) {
                segButton("Nodes & Subs", active: proxySubTab == 0) { proxySubTab = 0 }
                segButton("Rules", active: proxySubTab == 1) { proxySubTab = 1 }
                Spacer()
                Button("Rule DB") { showRuleDbSheet = true }
                    .font(.system(size: 12, weight: .medium))
                    .foregroundColor(palette.textPrimary.color)
                    .padding(.horizontal, 10)
                    .frame(minHeight: 32)
                    .background(palette.bgElevated.color)
                    .overlay(RoundedRectangle(cornerRadius: 7).strokeBorder(palette.borderHairline.color, lineWidth: hairlinePx))
                    .clipShape(RoundedRectangle(cornerRadius: 7))
            }
            .padding(.horizontal, FlxMobileMetrics.stagePaddingPt)
            .padding(.vertical, 10)

            if proxySubTab == 0 {
                FlxIosNodesView(viewModel: viewModel, wave3031Store: wave3031Store, palette: palette)
            } else {
                FlxIosRulesView(viewModel: viewModel, palette: palette)
            }
        }
        .background(palette.bgCanvas.color)
    }

    private var meshTab: some View {
        VStack(spacing: 0) {
            HStack {
                Text(v1Store.meshSelf.shieldsUp ? "Stealth Mode On" : "Self Device Visible")
                    .font(.system(size: 12, weight: .medium))
                    .foregroundColor(palette.textSecondary.color)
                Spacer()
                Button("Self Device Settings") { showMeshSelfSheet = true }
                    .font(.system(size: 12, weight: .medium))
                    .foregroundColor(palette.textPrimary.color)
                    .padding(.horizontal, 10)
                    .frame(minHeight: 32)
                    .background(palette.bgElevated.color)
                    .overlay(RoundedRectangle(cornerRadius: 7).strokeBorder(palette.borderHairline.color, lineWidth: hairlinePx))
                    .clipShape(RoundedRectangle(cornerRadius: 7))
            }
            .padding(.horizontal, FlxMobileMetrics.stagePaddingPt)
            .padding(.top, 10)
            FlxIosMeshView(viewModel: viewModel, wave3031Store: wave3031Store, palette: palette)
        }
        .background(palette.bgCanvas.color)
    }

    private func segButton(_ title: String, active: Bool, action: @escaping () -> Void) -> some View {
        Button(title, action: action)
            .font(.system(size: 12, weight: active ? .semibold : .regular))
            .foregroundColor(active ? palette.textPrimary.color : palette.textSecondary.color)
            .padding(.horizontal, 12)
            .frame(minHeight: 30)
            .background(active ? palette.bgSegActive.color : Color.clear)
            .clipShape(RoundedRectangle(cornerRadius: 6))
    }

    private func mobileTabTitle(_ tab: FlxIosTab) -> String {
        switch tab {
        case .home: return "flx"
        case .proxy: return "Proxy"
        case .mesh: return "Mesh"
        case .feedback: return "Feedback"
        case .settings: return "Settings"
        }
    }
}
#endif
