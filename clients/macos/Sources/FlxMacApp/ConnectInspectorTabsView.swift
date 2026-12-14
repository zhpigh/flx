// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

enum ConnectInspectorTab: String, CaseIterable, Identifiable {
    case connections
    case rules
    case heal

    var id: String { rawValue }
}

/// mgo-style bottom 3-tab inspector card inside `ConnectView`:
/// `Connections` (`connections.list`) | `Rules` (routing summary) | `Repair` (`heal.run`).
struct ConnectInspectorTabsView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore

    @State private var activeTab: ConnectInspectorTab = .connections

    private var palette: FlxCraftPalette {
        FlxCraftPalette.resolve(themeController.resolvedTheme)
    }

    var body: some View {
        VStack(spacing: 0) {
            // Single-line underline tab bar matching mgo's bottom card
            HStack(spacing: 14) {
                ForEach(ConnectInspectorTab.allCases) { tab in
                    let isSelected = activeTab == tab
                    Button {
                        activeTab = tab
                        if tab == .connections {
                            Task { await viewModel.fetchConnections() }
                        }
                    } label: {
                        VStack(spacing: 0) {
                            HStack(spacing: 4) {
                                Image(systemName: tabSymbol(for: tab))
                                    .font(.system(size: 11.5, weight: isSelected ? .medium : .regular))
                                Text(localeStore.ui(tabTitleKey(for: tab)))
                                    .font(.system(size: 12, weight: isSelected ? .medium : .regular))
                                    .lineLimit(1)
                                    .fixedSize(horizontal: true, vertical: false)
                            }
                            .foregroundStyle(isSelected ? palette.textPrimary : palette.textSecondary)
                            .frame(height: 38)

                            Rectangle()
                                .fill(isSelected ? palette.accent : .clear)
                                .frame(height: 2)
                        }
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                }

                Spacer(minLength: 4)

                if activeTab == .connections {
                    Button {
                        Task { await viewModel.fetchConnections() }
                    } label: {
                        Image(systemName: "arrow.clockwise")
                            .font(.system(size: 11.5))
                            .foregroundStyle(palette.textSecondary)
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(.horizontal, 14)

            Rectangle()
                .fill(palette.hairline)
                .frame(height: 0.5)

            // Active tab body
            Group {
                switch activeTab {
                case .connections:
                    connectionsTabBody
                case .rules:
                    rulesTabBody
                case .heal:
                    healTabBody
                }
            }
            .padding(16)
        }
        .clipped()
        .craftElevatedCard(palette: palette, cornerRadius: 12)
        .onAppear {
            triggerConnectionsRefreshIfNeeded()
        }
        .onChange(of: viewModel.connectionPhase) { _, _ in
            triggerConnectionsRefreshIfNeeded()
        }
        .onChange(of: viewModel.isSysProxyEnabled) { _, _ in
            triggerConnectionsRefreshIfNeeded()
        }
    }

    private func triggerConnectionsRefreshIfNeeded() {
        guard activeTab == .connections,
              viewModel.connectionPhase == .connected,
              viewModel.isSysProxyEnabled else {
            return
        }
        Task { await viewModel.fetchConnections() }
    }

    // MARK: - Tab 1: Live Connections

    private var connectionsTabBody: some View {
        Group {
            if viewModel.recentConnections.isEmpty {
                HStack(spacing: 8) {
                    Image(systemName: "arrow.left.arrow.right")
                        .font(.system(size: 12))
                        .foregroundStyle(palette.textTertiary)
                    Text(localeStore.ui("connect.connections_empty"))
                        .font(.system(size: 12.5))
                        .foregroundStyle(palette.textSecondary)
                    Spacer()
                }
                .padding(.vertical, 12)
            } else {
                VStack(spacing: 0) {
                    ForEach(Array(viewModel.recentConnections.prefix(6).enumerated()), id: \.element.id) { idx, conn in
                        if idx > 0 {
                            Rectangle()
                                .fill(palette.hairline)
                                .frame(height: 0.5)
                        }
                        HStack(spacing: 10) {
                            CraftStatusDot(
                                color: conn.active ? palette.statusGreen : palette.textTertiary,
                                size: 5.5
                            )

                            VStack(alignment: .leading, spacing: 2) {
                                Text(conn.target)
                                    .font(.system(size: 12.5, weight: .medium))
                                    .foregroundStyle(palette.textPrimary)
                                    .lineLimit(1)
                                    .ltrTechnicalField()

                                Text("\(conn.outbound) · \(conn.protocolName.uppercased())")
                                    .font(.system(size: 11))
                                    .foregroundStyle(palette.textSecondary)
                                    .lineLimit(1)
                            }

                            Spacer(minLength: 8)

                            Text(
                                "↑ \(TrafficFormatter.formatBytes(conn.upBytes))  ↓ \(TrafficFormatter.formatBytes(conn.downBytes))"
                            )
                            .font(.system(size: 11.5, design: .monospaced))
                            .foregroundStyle(palette.textSecondary)
                            .ltrTechnicalField()
                        }
                        .padding(.vertical, 8)
                    }
                }
            }
        }
    }

    // MARK: - Tab 2: Routing Rules Summary

    private var rulesTabBody: some View {
        let mode = viewModel.status?.mode ?? .rule
        let descKey: String
        switch mode {
        case .rule: descKey = "connect.rules_smart"
        case .global: descKey = "connect.rules_global"
        case .direct: descKey = "connect.rules_direct"
        }

        return VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                CraftStatusDot(color: palette.accent, size: 6)
                Text(localeStore.ui("mode.summary.\(mode.rawValue)"))
                    .font(.system(size: 12.5, weight: .medium))
                    .foregroundStyle(palette.textPrimary)
                Spacer()
            }

            Text(localeStore.ui(descKey))
                .font(.system(size: 12))
                .foregroundStyle(palette.textSecondary)

            Rectangle()
                .fill(palette.hairline)
                .frame(height: 0.5)

            HStack(spacing: 8) {
                Image(systemName: "checkmark.shield")
                    .font(.system(size: 12))
                    .foregroundStyle(palette.statusGreen)
                Text(localeStore.ui("connect.rules_pin"))
                    .font(.system(size: 12))
                    .foregroundStyle(palette.textSecondary)
            }
        }
    }

    // MARK: - Tab 3: One-Click Network Repair (`heal.run`)

    private var healTabBody: some View {
        HStack(spacing: 12) {
            VStack(alignment: .leading, spacing: 4) {
                Text(localeStore.ui("settings.heal_btn"))
                    .font(.system(size: 13, weight: .medium))
                    .foregroundStyle(palette.textPrimary)

                if let report = viewModel.lastHealReport {
                    Text(
                        report.state.isVerifiedHealthy
                            ? localeStore.ui("settings.heal_ok", params: ["ms": "\(report.verifiedRttMs ?? 0)"])
                            : localeStore.ui("settings.heal_fail")
                    )
                    .font(.system(size: 12))
                    .foregroundStyle(report.state.isVerifiedHealthy ? palette.statusGreen : palette.statusAmber)
                } else {
                    Text(localeStore.ui("connect.rules_pin"))
                        .font(.system(size: 12))
                        .foregroundStyle(palette.textSecondary)
                }
            }

            Spacer(minLength: 8)

            CraftBorderedButton(
                title: localeStore.ui(viewModel.isHealing ? "settings.healing" : "settings.heal_btn"),
                systemImage: "wrench.and.screwdriver",
                palette: palette,
                disabled: viewModel.isHealing
            ) {
                Task { await viewModel.runSelfHeal() }
            }
        }
        .padding(.vertical, 4)
    }

    private func tabSymbol(for tab: ConnectInspectorTab) -> String {
        switch tab {
        case .connections: return "arrow.left.arrow.right"
        case .rules: return "line.3.horizontal.decrease.circle"
        case .heal: return "stethoscope"
        }
    }

    private func tabTitleKey(for tab: ConnectInspectorTab) -> String {
        switch tab {
        case .connections: return "connect.tab_connections"
        case .rules: return "connect.tab_rules"
        case .heal: return "connect.tab_heal"
        }
    }
}
