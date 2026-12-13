// SPDX-License-Identifier: Apache-2.0

import Foundation
import FlxIosCore
#if canImport(SwiftUI)
import SwiftUI
#endif
#if canImport(ActivityKit)
import ActivityKit
#endif

#if canImport(ActivityKit)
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
/// Minimalist single-hand iOS control stage obeying the 3:1 primary-to-secondary ratio,
/// >= 44pt touch targets, >= 16pt search input, zero 2x2 grids, and zero emoji.
public struct FlxIosHomeView: View {
    @ObservedObject private var themeStore: FlxIosThemeStore
    @Environment(\.colorScheme) private var systemScheme

    @State private var connected = false
    @State private var mode: FlxRoutingMode = .rule
    @State private var exitIso = "JP"
    @State private var exitCity = "Tokyo"
    @State private var rttMs = 38
    @State private var activeLeaseCount = 0
    @State private var selectedLocale = "system"
    @State private var showLocaleSheet = false
    @State private var localeQuery = ""

    public init(themeStore: FlxIosThemeStore = FlxIosThemeStore()) {
        self.themeStore = themeStore
    }

    private var palette: FlxIosPalette {
        themeStore.palette(systemIsDark: systemScheme == .dark)
    }

    public var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 24) {
                headerBar
                primaryControlStage
                secondaryHairlineRows
            }
            .padding(.horizontal, FlxMobileMetrics.stagePaddingPt)
            .padding(.vertical, 20)
        }
        .background(palette.bgCanvas.color.ignoresSafeArea())
        .sheet(isPresented: $showLocaleSheet) {
            localeSelectorSheet
        }
    }

    private var headerBar: some View {
        HStack {
            Text("flx")
                .font(.system(size: 18, weight: .semibold))
                .foregroundColor(palette.textPrimary.color)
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
        VStack(alignment: .leading, spacing: 18) {
            HStack(spacing: 10) {
                Text(exitIso)
                    .font(.system(size: 13, weight: .semibold, design: .monospaced))
                    .foregroundColor(palette.textPrimary.color)
                    .padding(.horizontal, 8)
                    .padding(.vertical, 4)
                    .background(palette.bgSubtle.color)
                    .clipShape(RoundedRectangle(cornerRadius: 6))
                Text(exitCity)
                    .font(.system(size: FlxMobileMetrics.headingFontPt, weight: .semibold))
                    .foregroundColor(palette.textPrimary.color)
            }

            Text(connected ? "\(rttMs) ms  VLESS  198.18.0.1" : "Disconnected")
                .font(.system(size: 14, design: .monospaced))
                .monospacedDigit()
                .foregroundColor(palette.textSecondary.color)

            Button {
                connected.toggle()
            } label: {
                Text(connected ? "Disconnect" : "Connect")
                    .font(.system(size: 16, weight: .semibold))
                    .foregroundColor(palette.accentContrast.color)
                    .frame(maxWidth: .infinity, minHeight: 50)
                    .background(palette.accent.color)
                    .clipShape(RoundedRectangle(cornerRadius: 12))
            }

            HStack(spacing: 6) {
                ForEach(FlxRoutingMode.allCases) { item in
                    Button {
                        mode = item
                    } label: {
                        Text(item.rawValue.capitalized)
                            .font(.system(size: 14, weight: .medium))
                            .foregroundColor(mode == item ? palette.textPrimary.color : palette.textSecondary.color)
                            .frame(maxWidth: .infinity, minHeight: FlxMobileMetrics.minTouchTargetPt)
                            .background(mode == item ? palette.bgRaised.color : Color.clear)
                            .clipShape(RoundedRectangle(cornerRadius: 8))
                    }
                }
            }
            .padding(4)
            .background(palette.bgSubtle.color)
            .clipShape(RoundedRectangle(cornerRadius: 10))
        }
        .padding(.vertical, 16)
    }

    private var secondaryHairlineRows: some View {
        VStack(spacing: 0) {
            Divider().overlay(palette.borderHairline.color)
            HStack {
                Text("AI Temporary Leases")
                    .font(.system(size: FlxMobileMetrics.bodyFontPt))
                    .foregroundColor(palette.textPrimary.color)
                Spacer()
                if activeLeaseCount == 0 {
                    Text("None active")
                        .font(.system(size: 13))
                        .foregroundColor(palette.textSecondary.color)
                } else {
                    Button("Preempt & Rollback") { activeLeaseCount = 0 }
                        .font(.system(size: 13, weight: .semibold))
                        .foregroundColor(palette.statusAmber.color)
                        .frame(minHeight: FlxMobileMetrics.minTouchTargetPt)
                }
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
