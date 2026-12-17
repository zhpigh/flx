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
/// Live Activities & Dynamic Island payload for active tunnel & AI lease visibility.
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
    case connect
    case nodes
    case rules
    case mesh
    public var id: String { rawValue }
}

/// Minimalist iOS root shell aligned 1:1 with macOS Wave 18B aesthetics:
/// - Pure 2-mode foreground switch (`Rule | Global`)
/// - Pinned `Auto Select (Fastest)` exit indicator
/// - >= 44pt touch targets, >= 16pt inputs, zero 2x2 grids, zero emoji, zero bare trash icons.
public struct FlxIosHomeView: View {
    @ObservedObject private var themeStore: FlxIosThemeStore
    @ObservedObject private var viewModel: FlxIosViewModel
    @ObservedObject private var wave3031Store: FlxIosWave3031Store
    @Environment(\.colorScheme) private var systemScheme

    @State private var selectedTab: FlxIosTab = .connect
    @State private var selectedLocale = "system"
    @State private var showLocaleSheet = false
    @State private var showFeedbackSheet = false
    @State private var localeQuery = ""

    public init(
        themeStore: FlxIosThemeStore = FlxIosThemeStore(),
        viewModel: FlxIosViewModel = FlxIosViewModel(),
        wave3031Store: FlxIosWave3031Store = FlxIosWave3031Store()
    ) {
        self.themeStore = themeStore
        self.viewModel = viewModel
        self.wave3031Store = wave3031Store
    }

    private var palette: FlxIosPalette {
        themeStore.palette(systemIsDark: systemScheme == .dark)
    }

    public var body: some View {
        TabView(selection: $selectedTab) {
            connectTab
                .tabItem { Label("Connect", systemImage: "dot.radiowaves.left.and.right") }
                .tag(FlxIosTab.connect)

            FlxIosNodesView(viewModel: viewModel, wave3031Store: wave3031Store, palette: palette)
                .tabItem { Label("Nodes", systemImage: "server.rack") }
                .tag(FlxIosTab.nodes)

            FlxIosRulesView(viewModel: viewModel, palette: palette)
                .tabItem { Label("Rules", systemImage: "line.3.horizontal.decrease.circle") }
                .tag(FlxIosTab.rules)

            FlxIosMeshView(viewModel: viewModel, wave3031Store: wave3031Store, palette: palette)
                .tabItem { Label("Mesh", systemImage: "point.3.connected.trianglepath.dotted") }
                .tag(FlxIosTab.mesh)
        }
        .sheet(isPresented: $showLocaleSheet) {
            localeSelectorSheet
        }
        .sheet(isPresented: $showFeedbackSheet) {
            FlxIosFeedbackSheetView(
                store: wave3031Store,
                knownHosts: viewModel.nodes.map(\.server),
                palette: palette
            )
        }
    }

    private var connectTab: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 22) {
                headerBar
                primaryControlStage
                FlxIosActiveExitsCapsule(summary: wave3031Store.activeExitSummary, palette: palette)
                secondaryHairlineRows
            }
            .padding(.horizontal, FlxMobileMetrics.stagePaddingPt)
            .padding(.vertical, 20)
        }
        .background(palette.bgCanvas.color.ignoresSafeArea())
    }

    private var headerBar: some View {
        HStack {
            HStack(spacing: 8) {
                FlxIosBrandMark(size: 24, isDark: palette.themeId != .light && palette.themeId != .warmPaper)
                Text("flx")
                    .font(.system(size: 18, weight: .semibold))
                    .foregroundColor(palette.textPrimary.color)
            }
            Spacer()
            Menu {
                ForEach(FlxThemeId.allCases) { id in
                    Button(id.rawValue) { themeStore.select(id) }
                }
            } label: {
                Text(themeStore.preference.rawValue)
                    .font(.system(size: 13, weight: .medium))
                    .foregroundColor(palette.textSecondary.color)
                    .padding(.horizontal, 12)
                    .frame(minHeight: FlxMobileMetrics.minTouchTargetPt)
                    .background(palette.bgSubtle.color)
                    .clipShape(Capsule())
            }
            Button {
                showLocaleSheet = true
            } label: {
                Text(selectedLocale)
                    .font(.system(size: 13, weight: .medium))
                    .foregroundColor(palette.textSecondary.color)
                    .padding(.horizontal, 12)
                    .frame(minHeight: FlxMobileMetrics.minTouchTargetPt)
                    .background(palette.bgSubtle.color)
                    .clipShape(Capsule())
            }
        }
    }

    private var primaryControlStage: some View {
        let activeNode = viewModel.isAutoSelectActive
            ? viewModel.fastestEligibleNode
            : viewModel.nodes.first(where: { $0.name == viewModel.selectedOutbound })
        let iso = activeNode?.regionIso ?? "AUTO"
        let title = viewModel.isAutoSelectActive
            ? "Auto Select · \(activeNode?.name ?? "Fastest")"
            : (activeNode?.name ?? viewModel.selectedOutbound)
        let rttText = activeNode?.lastRttMs.map { "\($0) ms" } ?? "-- ms"

        return VStack(alignment: .leading, spacing: 18) {
            HStack(spacing: 10) {
                Text(iso)
                    .font(.system(size: 13, weight: .semibold, design: .monospaced))
                    .foregroundColor(palette.textPrimary.color)
                    .padding(.horizontal, 8)
                    .padding(.vertical, 4)
                    .background(palette.bgSubtle.color)
                    .clipShape(RoundedRectangle(cornerRadius: 6))
                Text(title)
                    .font(.system(size: 22, weight: .semibold))
                    .foregroundColor(palette.textPrimary.color)
                    .lineLimit(1)
            }

            Text(viewModel.connected ? "\(rttText)  \(activeNode?.proto ?? "VLESS")  198.18.0.1" : "Disconnected")
                .font(.system(size: 14, design: .monospaced))
                .monospacedDigit()
                .foregroundColor(palette.textSecondary.color)

            Button {
                viewModel.connected.toggle()
            } label: {
                Text(viewModel.connected ? "Disconnect" : "Connect")
                    .font(.system(size: 16, weight: .semibold))
                    .foregroundColor(palette.accentContrast.color)
                    .frame(maxWidth: .infinity, minHeight: 50)
                    .background(palette.accent.color)
                    .clipShape(RoundedRectangle(cornerRadius: 12))
            }

            // Pure 2-mode foreground switch: Rule | Global
            HStack(spacing: 6) {
                ForEach(FlxRoutingMode.uiModes) { item in
                    Button {
                        viewModel.switchMode(item)
                    } label: {
                        Text(item == .rule ? "Rule" : "Global")
                            .font(.system(size: 14, weight: .medium))
                            .foregroundColor(viewModel.mode == item ? palette.textPrimary.color : palette.textSecondary.color)
                            .frame(maxWidth: .infinity, minHeight: FlxMobileMetrics.minTouchTargetPt)
                            .background(viewModel.mode == item ? palette.bgRaised.color : Color.clear)
                            .clipShape(RoundedRectangle(cornerRadius: 8))
                    }
                }
            }
            .padding(4)
            .background(palette.bgSubtle.color)
            .clipShape(RoundedRectangle(cornerRadius: 10))
        }
        .padding(.vertical, 12)
    }

    private var secondaryHairlineRows: some View {
        VStack(spacing: 0) {
            Divider().overlay(palette.borderHairline.color)
            HStack {
                Text("AI Temporary Leases")
                    .font(.system(size: FlxMobileMetrics.bodyFontPt))
                    .foregroundColor(palette.textPrimary.color)
                Spacer()
                if viewModel.activeAiLeases == 0 {
                    Text("None active")
                        .font(.system(size: 13))
                        .foregroundColor(palette.textSecondary.color)
                } else {
                    Button("Preempt & Rollback") { viewModel.activeAiLeases = 0 }
                        .font(.system(size: 13, weight: .semibold))
                        .foregroundColor(palette.statusAmber.color)
                        .frame(minHeight: FlxMobileMetrics.minTouchTargetPt)
                }
            }
            .frame(minHeight: FlxMobileMetrics.minTouchTargetPt)
            Divider().overlay(palette.borderHairline.color)
            HStack {
                Text("Sovereign Feedback")
                    .font(.system(size: FlxMobileMetrics.bodyFontPt))
                    .foregroundColor(palette.textPrimary.color)
                Spacer()
                Button("Preview & Submit") { showFeedbackSheet = true }
                    .font(.system(size: 13, weight: .medium))
                    .foregroundColor(palette.textSecondary.color)
                    .frame(minHeight: FlxMobileMetrics.minTouchTargetPt)
            }
            .frame(minHeight: FlxMobileMetrics.minTouchTargetPt)
            Divider().overlay(palette.borderHairline.color)
        }
    }

    private var localeSelectorSheet: some View {
        let filtered = FlxLocaleEntry.starterCatalog.filter { entry in
            localeQuery.isEmpty
                || entry.endonym.localizedCaseInsensitiveContains(localeQuery)
                || entry.englishName.localizedCaseInsensitiveContains(localeQuery)
                || entry.code.localizedCaseInsensitiveContains(localeQuery)
        }
        return VStack(spacing: 12) {
            TextField("Search language or BCP-47", text: $localeQuery)
                .font(.system(size: FlxMobileMetrics.minInputFontPt))
                .padding(12)
                .background(palette.bgSubtle.color)
                .clipShape(RoundedRectangle(cornerRadius: 10))
                .padding(.horizontal, 16)
                .padding(.top, 16)
            List {
                Button("Follow System (system)") {
                    selectedLocale = "system"
                    showLocaleSheet = false
                }
                .frame(minHeight: FlxMobileMetrics.minTouchTargetPt)
                ForEach(filtered) { item in
                    Button {
                        selectedLocale = item.code
                        showLocaleSheet = false
                    } label: {
                        HStack {
                            Text(item.endonym)
                                .foregroundColor(palette.textPrimary.color)
                            Spacer()
                            Text(item.code)
                                .font(.system(size: 12, design: .monospaced))
                                .foregroundColor(palette.textSecondary.color)
                        }
                        .frame(minHeight: FlxMobileMetrics.minTouchTargetPt)
                    }
                }
            }
        }
    }
}
#endif
