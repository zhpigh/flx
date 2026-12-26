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
    case home, proxy, mesh, feedback, settings
    public var id: String { rawValue }
}

/// Adaptive iOS / iPadOS V1 root shell (100% `flx-design.html` parity):
/// - iPhone: 4 bottom tabs (`首页/代理/组网/设置`) + draggable monochrome 40pt Feedback bubble + top-right `[ + ]` menu.
/// - iPadOS: full-bleed 3-nav sidebar + pushed 6-tab Settings + `[总览 | 拓扑]` + 4-column interactive summary bar.
/// - Root enforces `.environment(\.layoutDirection, localeStore.isRtl ? .rightToLeft : .leftToRight)` + logo-free `FlxIosToastView`.
public struct FlxIosHomeView: View {
    @ObservedObject private var themeStore: FlxIosThemeStore
    @ObservedObject private var localeStore: FlxIosLocaleStore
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
    @State private var showAddUniversalSheet: Bool = false
    @State private var showQrScannerSheet: Bool = false
    @State private var showPairSheet: Bool = false
    @State private var pairSheetShareTab: Bool = false
    @State private var editingDeviceId: String? = nil
    @State private var toastMessage: String? = nil

    @MainActor public init(
        themeStore: FlxIosThemeStore = FlxIosThemeStore(),
        localeStore: FlxIosLocaleStore? = nil,
        viewModel: FlxIosViewModel = FlxIosViewModel(),
        wave3031Store: FlxIosWave3031Store = FlxIosWave3031Store(),
        v1Store: FlxIosV1Store = FlxIosV1Store()
    ) {
        self.themeStore = themeStore
        self.localeStore = localeStore ?? FlxIosLocaleStore()
        self.viewModel = viewModel
        self.wave3031Store = wave3031Store
        self.v1Store = v1Store
    }

    private var palette: FlxIosPalette { themeStore.palette(systemIsDark: systemScheme == .dark) }
    private var hairlinePx: CGFloat { FlxMobileMetrics.physicalHairlinePt(displayScale: displayScale) }
    private var fallbackWidthPt: CGFloat {
        #if os(iOS)
        return horizontalSizeClass == .regular ? 768 : 390
        #else
        return 1024
        #endif
    }

    public var body: some View {
        GeometryReader { proxy in
            let liveW = proxy.size.width > 0 ? proxy.size.width : fallbackWidthPt
            let tier = FlxIosLayoutTier.resolve(widthPt: liveW)
            ZStack(alignment: .bottom) {
                Group {
                    if tier.usesSidebar { ipadDesktopLayout(tier: tier) } else { iphoneMobileLayout(tier: tier) }
                }
                if let msg = toastMessage {
                    FlxIosToastView(message: msg, palette: palette)
                        .padding(.bottom, tier.usesSidebar ? 22 : 76)
                        .allowsHitTesting(false)
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .background(palette.bgCanvas.color.ignoresSafeArea())
        .preferredColorScheme(themeStore.preferredColorScheme)
        .environment(\.layoutDirection, localeStore.isRtl ? .rightToLeft : .leftToRight)
        .sheet(isPresented: $showFeedbackModal) {
            FlxIosZeroTabFeedbackModal(v1Store: v1Store, wave3031Store: wave3031Store, localeStore: localeStore, knownHosts: viewModel.nodes.map(\.server), palette: palette, onToast: showToast)
        }
        .sheet(isPresented: $showRuleDbSheet) {
            FlxIosRuleDbSheet(v1Store: v1Store, viewModel: viewModel, localeStore: localeStore, palette: palette, onToast: showToast)
        }
        .sheet(isPresented: $showAddUniversalSheet) {
            FlxIosAddUniversalSheet(viewModel: viewModel, v1Store: v1Store, localeStore: localeStore, palette: palette, onOpenScanner: { showQrScannerSheet = true }, onToast: showToast)
        }
        .sheet(isPresented: $showQrScannerSheet) {
            FlxIosQrScannerView(viewModel: viewModel, v1Store: v1Store, localeStore: localeStore, palette: palette, onDetectedPair: { _ in pairSheetShareTab = false; showPairSheet = true }, onToast: showToast)
        }
        .sheet(isPresented: $showPairSheet) {
            FlxIosPairSheetView(viewModel: viewModel, wave3031Store: wave3031Store, palette: palette, initialShareTab: pairSheetShareTab) {
                v1Store.openSubnetEditFromHelp()
                editingDeviceId = "self"
            }
        }
        .sheet(isPresented: Binding(get: { editingDeviceId != nil }, set: { if !$0 { editingDeviceId = nil } })) {
            if let did = editingDeviceId {
                FlxIosDeviceEditSheet(deviceId: did, viewModel: viewModel, v1Store: v1Store, wave3031Store: wave3031Store, localeStore: localeStore, palette: palette, onToast: showToast)
            }
        }
    }

    private func ipadDesktopLayout(tier: FlxIosLayoutTier) -> some View {
        VStack(spacing: 0) {
            FlxIosIpadTopStatusChrome(palette: palette)
            if settingsOpen {
                FlxIosPushedSettingsView(themeStore: themeStore, localeStore: localeStore, wave3031Store: wave3031Store, v1Store: v1Store, palette: palette, selectedTab: $settingsTab, onBack: { settingsOpen = false }, onToast: showToast)
            } else {
                HStack(spacing: 0) {
                    FlxIosIpadSidebar(themeStore: themeStore, localeStore: localeStore, palette: palette, selectedTab: $selectedTab, isCollapsed: $isSidebarCollapsed, onFeedback: { showFeedbackModal = true }, onSettings: { settingsOpen = true })
                    Rectangle().fill(palette.borderHairline.color).frame(width: hairlinePx)
                    detailContent(tier: tier).frame(maxWidth: .infinity, maxHeight: .infinity).background(palette.bgCanvas.color)
                }
            }
        }
    }

    private func iphoneMobileLayout(tier: FlxIosLayoutTier) -> some View {
        ZStack(alignment: .bottomTrailing) {
            VStack(spacing: 0) {
                FlxIosMobileTopChromeBar(title: selectedTab == .home ? "flx" : mobileTabTitle(selectedTab), showBrand: selectedTab == .home, palette: palette) {
                    if selectedTab == .home {
                        Menu {
                            Button(localeStore.t("扫一扫", en: "Scan QR Code")) { showQrScannerSheet = true }
                            Button(localeStore.t("添加订阅或节点", en: "Add Subscription or Node")) { showAddUniversalSheet = true }
                            Button(localeStore.t("添加设备", en: "Add Device")) { pairSheetShareTab = false; showPairSheet = true }
                        } label: {
                            Image(systemName: "plus")
                                .font(.system(size: 14, weight: .semibold)).foregroundColor(palette.textPrimary.color)
                                .frame(width: 30, height: 30)
                                .background(palette.bgSubtle.color, in: RoundedRectangle(cornerRadius: 8))
                        }
                    }
                }
                detailContent(tier: tier).frame(maxWidth: .infinity, maxHeight: .infinity).background(palette.bgCanvas.color)
                FlxIosMobileBottomTabBar(selectedTab: $selectedTab, palette: palette, localeStore: localeStore)
            }
            FlxIosFeedbackBubble(palette: palette, accessibilityTitle: localeStore.t("反馈", en: "Feedback")) { showFeedbackModal = true }
                .padding(.trailing, 14).padding(.bottom, 74)
        }
    }

    @ViewBuilder
    private func detailContent(tier: FlxIosLayoutTier) -> some View {
        switch selectedTab {
        case .home: homeTab(tier: tier)
        case .proxy: proxyTab
        case .mesh:
            FlxIosMeshView(viewModel: viewModel, wave3031Store: wave3031Store, v1Store: v1Store, localeStore: localeStore, palette: palette, onOpenPair: { share in pairSheetShareTab = share; showPairSheet = true }, onOpenScanner: { showQrScannerSheet = true }, onEditDevice: { did in editingDeviceId = did }, onToast: showToast)
        case .feedback:
            FlxIosZeroTabFeedbackModal(v1Store: v1Store, wave3031Store: wave3031Store, localeStore: localeStore, knownHosts: viewModel.nodes.map(\.server), palette: palette, onToast: showToast)
        case .settings:
            if tier.usesSidebar {
                FlxIosPushedSettingsView(themeStore: themeStore, localeStore: localeStore, wave3031Store: wave3031Store, v1Store: v1Store, palette: palette, selectedTab: $settingsTab, onBack: { selectedTab = .home }, onToast: showToast)
            } else {
                FlxIosSettingsMobileList(themeStore: themeStore, localeStore: localeStore, wave3031Store: wave3031Store, v1Store: v1Store, palette: palette, selectedTab: $settingsTab, onToast: showToast)
            }
        }
    }

    @ViewBuilder
    private func homeTab(tier: FlxIosLayoutTier) -> some View {
        let cells = v1Store.buildHomeSummaryCells(viewModel: viewModel) { zh, en in localeStore.t(zh, en: en) }
        let hasNodes = !viewModel.nodes.isEmpty
        let hasPeers = !viewModel.peers.isEmpty
        if !hasNodes && !hasPeers {
            FlxIosSceneZeroView(isIpadRegular: tier.usesSidebar, palette: palette, hairlinePx: hairlinePx, localeStore: localeStore, onAddProxy: { showAddUniversalSheet = true }, onOpenPair: { share in pairSheetShareTab = share; showPairSheet = true })
                .background(palette.bgCanvas.color)
        } else {
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    if tier.usesSidebar {
                        HStack {
                            HStack(spacing: 4) {
                                segButton(localeStore.t("总览", en: "Overview"), active: v1Store.homeViewMode == "overview") { v1Store.homeViewMode = "overview" }
                                segButton(localeStore.t("拓扑", en: "Topology"), active: v1Store.homeViewMode == "topology") { v1Store.homeViewMode = "topology" }
                            }
                            .padding(2).background(palette.bgTrack.color, in: RoundedRectangle(cornerRadius: 8))
                            Spacer()
                        }
                    }

                    if v1Store.degradedVpnBannerVisible {
                        HStack(spacing: 8) {
                            Text(localeStore.t("VPN 权限需要重新授权", en: "VPN authorization required"))
                                .font(.system(size: 12.5)).foregroundColor(palette.textPrimary.color)
                            Spacer()
                            Button(localeStore.t("一键授权", en: "Authorize")) {
                                v1Store.degradedVpnBannerVisible = false
                                showToast(localeStore.t("已授权 VPN 配置", en: "VPN authorized"))
                            }
                            .font(.system(size: 12, weight: .semibold)).padding(.horizontal, 10).frame(height: 28)
                            .background(palette.accent.color, in: RoundedRectangle(cornerRadius: 7))
                            .foregroundColor(palette.accentContrast.color)
                        }
                        .padding(12).background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 10))
                        .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(palette.borderHairline.color, lineWidth: hairlinePx))
                    }

                    if tier.usesSidebar && v1Store.homeViewMode == "topology" {
                        FlxIosTopologyCard(
                            selfIp: v1Store.meshSelf.lanIps["personal"] ?? "100.64.1.2",
                            modeLabel: viewModel.mode.rawValue,
                            exitLabel: viewModel.selectedOutbound,
                            palette: palette, hairlinePx: hairlinePx, localeStore: localeStore
                        )
                    } else {
                        if hasNodes {
                            FlxIosMobileProxyHeroCard(connected: $viewModel.connected, routingMode: viewModel.mode, palette: palette, hairlinePx: hairlinePx, localeStore: localeStore)
                            interactiveSummaryGrid(cells, isWide: tier.usesSidebar)
                        } else {
                            FlxIosProxyEmptyCard(palette: palette, hairlinePx: hairlinePx, localeStore: localeStore) { showAddUniversalSheet = true }
                        }

                        if !hasPeers {
                            FlxIosMeshEmptyCard(palette: palette, hairlinePx: hairlinePx, localeStore: localeStore) { share in pairSheetShareTab = share; showPairSheet = true }
                        } else {
                            homeMeshCard
                        }
                    }
                }
                .padding(tier.stagePaddingPt)
                .frame(maxWidth: tier.stageMaxWidthPt ?? .infinity, alignment: .leading)
                .frame(maxWidth: .infinity)
            }
            .background(palette.bgCanvas.color)
        }
    }

    private var homeMeshCard: some View {
        let lan = wave3031Store.selectedCircle
        return VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text(localeStore.t("组网", en: "Mesh")).font(.system(size: 13.5, weight: .semibold)).foregroundColor(palette.textPrimary.color)
                Text(lan.subnetCidr).font(.system(size: 11, design: .monospaced)).foregroundColor(palette.textMuted.color)
                Spacer()
                Button(localeStore.t("管理组网", en: "Manage") + " ›") { selectedTab = .mesh }
                    .font(.system(size: 12)).foregroundColor(palette.textSecondary.color)
            }
            ForEach(viewModel.peers) { peer in
                HStack(spacing: 8) {
                    Image(systemName: "laptopcomputer").frame(width: 32, height: 32).background(palette.bgSubtle.color, in: RoundedRectangle(cornerRadius: 8))
                    VStack(alignment: .leading, spacing: 1) {
                        Text(peer.displayName).font(.system(size: 13, weight: .medium)).foregroundColor(palette.textPrimary.color)
                        Button(peer.virtualIp) { showToast(localeStore.tf("已复制 IP：{0}", en: "Copied IP: {0}", peer.virtualIp)) }
                            .font(.system(size: 11, design: .monospaced)).foregroundColor(palette.textMuted.color)
                    }
                    Spacer()
                }
            }
        }
        .padding(12).background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 10))
        .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(palette.borderHairline.color, lineWidth: hairlinePx))
    }

    private func interactiveSummaryGrid(_ cells: [FlxHomeSummaryCell], isWide: Bool) -> some View {
        let twoCol = LazyVGrid(columns: [GridItem(.flexible(), spacing: 0), GridItem(.flexible(), spacing: 0)], spacing: 0) {
            ForEach(Array(cells.enumerated()), id: \.element.id) { idx, cell in
                interactiveCell(cell, leadingDivider: idx % 2 == 1, topDivider: idx >= 2)
            }
        }
        return Group {
            if isWide {
                HStack(spacing: 0) {
                    ForEach(Array(cells.enumerated()), id: \.element.id) { idx, cell in
                        interactiveCell(cell, leadingDivider: idx > 0, topDivider: false)
                    }
                }
            } else {
                twoCol
            }
        }
        .background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 10))
        .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(palette.borderHairline.color, lineWidth: hairlinePx))
    }

    @ViewBuilder
    private func interactiveCell(_ cell: FlxHomeSummaryCell, leadingDivider: Bool, topDivider: Bool) -> some View {
        let body = VStack(alignment: .leading, spacing: 3) {
            HStack(spacing: 4) {
                Text(cell.line1Label).font(.system(size: 10.5)).foregroundColor(palette.textMuted.color).lineLimit(1)
                Spacer()
                Image(systemName: cell.id == "exit" ? "chevron.right" : "chevron.down").font(.system(size: 9)).foregroundColor(palette.textMuted.color)
            }
            Text(cell.line2Value).font(.system(size: 13, weight: .semibold)).foregroundColor(palette.textPrimary.color).lineLimit(1)
            Text(cell.line3Detail).font(.system(size: 10.5, design: .monospaced)).foregroundColor(palette.textSecondary.color).lineLimit(1)
        }
        .frame(maxWidth: .infinity, alignment: .leading).padding(12)
        .overlay(alignment: .leading) { if leadingDivider { Rectangle().fill(palette.borderHairline.color).frame(width: hairlinePx) } }
        .overlay(alignment: .top) { if topDivider { Rectangle().fill(palette.borderHairline.color).frame(height: hairlinePx) } }

        switch cell.id {
        case "mode":
            Menu {
                Button(localeStore.t("规则", en: "Rule")) { viewModel.switchMode(.rule) }
                Button(localeStore.t("全局", en: "Global")) { viewModel.switchMode(.global) }
                Button(localeStore.t("直连", en: "Direct")) { viewModel.switchMode(.direct) }
                Divider()
                ForEach(v1Store.ruleGroups) { grp in
                    Button(grp.name) { v1Store.activeRuleGroupId = grp.id }
                }
            } label: { body }
        case "scope":
            Menu {
                Button(localeStore.t("全部节点", en: "All Nodes")) { v1Store.exitScopeKind = "all"; v1Store.exitScopeValue = "" }
                Button(localeStore.t("按订阅", en: "Subscriptions")) { v1Store.exitScopeKind = "sub"; v1Store.exitScopeValue = localeStore.t("订阅", en: "Subs") }
                Button(localeStore.t("按地区", en: "Region")) { v1Store.exitScopeKind = "region"; v1Store.exitScopeValue = localeStore.t("地区", en: "Region") }
                Button(localeStore.t("按协议", en: "Protocol")) { v1Store.exitScopeKind = "protocol"; v1Store.exitScopeValue = localeStore.t("协议", en: "Protocol") }
            } label: { body }
        case "strategy":
            Menu {
                Button(localeStore.t("速度优先", en: "Fastest")) { v1Store.nodeStrategy = .fastest }
                Button(localeStore.t("故障转移", en: "Failover")) { v1Store.nodeStrategy = .failover }
                Button(localeStore.t("随机均衡", en: "Load Balance")) { v1Store.nodeStrategy = .random }
            } label: { body }
        default:
            Button(action: { selectedTab = .proxy }) { body }.buttonStyle(FlxIosPressFeedbackStyle())
        }
    }

    private var proxyTab: some View {
        VStack(spacing: 0) {
            HStack(spacing: 6) {
                segButton(localeStore.t("节点", en: "Nodes"), active: proxySubTab == 0) { proxySubTab = 0 }
                segButton(localeStore.t("规则", en: "Rules"), active: proxySubTab == 1) { proxySubTab = 1 }
                Spacer()
                Button(localeStore.t("规则库", en: "Rule DB")) { showRuleDbSheet = true }
                    .font(.system(size: 12, weight: .medium)).foregroundColor(palette.textPrimary.color)
                    .padding(.horizontal, 10).frame(minHeight: 32)
                    .background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 7))
            }
            .padding(.horizontal, FlxMobileMetrics.stagePaddingPt).padding(.vertical, 10)
            if proxySubTab == 0 {
                FlxIosNodesView(viewModel: viewModel, wave3031Store: wave3031Store, v1Store: v1Store, localeStore: localeStore, palette: palette, onOpenAddUniversal: { showAddUniversalSheet = true }, onToast: showToast)
            } else {
                FlxIosRulesView(viewModel: viewModel, v1Store: v1Store, localeStore: localeStore, palette: palette, onOpenRuleDb: { showRuleDbSheet = true }, onToast: showToast)
            }
        }
        .background(palette.bgCanvas.color)
    }

    private func segButton(_ title: String, active: Bool, action: @escaping () -> Void) -> some View {
        Button(title, action: action)
            .font(.system(size: 12, weight: active ? .semibold : .regular))
            .foregroundColor(active ? palette.textPrimary.color : palette.textSecondary.color)
            .padding(.horizontal, 12).frame(minHeight: 30)
            .background(active ? palette.bgSegActive.color : Color.clear, in: RoundedRectangle(cornerRadius: 6))
            .buttonStyle(FlxIosPressFeedbackStyle())
    }

    private func mobileTabTitle(_ tab: FlxIosTab) -> String {
        switch tab {
        case .home: return "flx"
        case .proxy: return localeStore.t("代理", en: "Proxy")
        case .mesh: return localeStore.t("组网", en: "Mesh")
        case .feedback: return localeStore.t("反馈", en: "Feedback")
        case .settings: return localeStore.t("设置", en: "Settings")
        }
    }

    private func showToast(_ text: String) {
        toastMessage = text
        DispatchQueue.main.asyncAfter(deadline: .now() + 2.0) {
            if toastMessage == text { toastMessage = nil }
        }
    }
}
#endif
