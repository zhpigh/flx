// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

enum ConnectInspectorTab: String, CaseIterable, Identifiable {
    case connections
    case heal

    var id: String { rawValue }
}

/// Focused 2-tab bottom card inside `ConnectView` (Rules promoted to its own left-rail pillar):
/// `Connections` (`connections.list` + 1-click Set Rule) | `Repair` (`network.recover` + `heal.run`).
struct ConnectInspectorTabsView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore
    var isCompactConnections: Bool = false

    @State private var activeTab: ConnectInspectorTab = .connections
    @State private var hoveredConnId: String?

    private var palette: FlxCraftPalette {
        FlxCraftPalette.resolve(themeController.resolvedTheme)
    }

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 16) {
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
                                    .font(flxFont(11.5, isSelected ? .medium : .regular))
                                Text(localeStore.ui(tabTitleKey(for: tab)))
                                    .font(flxFont(12, isSelected ? .medium : .regular))
                                    .lineLimit(1)
                                    .fixedSize(horizontal: true, vertical: false)
                            }
                            .foregroundColor(isSelected ? palette.textPrimary : palette.textSecondary)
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
                        flxIcon("arrow.clockwise", 11.5, .regular, palette.textSecondary)
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(.horizontal, 14)

            flxDivider(palette.hairline)

            Group {
                switch activeTab {
                case .connections:
                    connectionsTabBody
                case .heal:
                    healTabBody
                }
            }
            .padding(16)
        }
        .clipped()
        .craftElevatedCard(palette: palette, cornerRadius: 12)
        .onAppear {
            if let preferred = ConnectInspectorTab(rawValue: viewModel.preferredConnectInspectorTab) {
                activeTab = preferred
            }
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

    // MARK: - Tab 1: Live Connections + 1-Click Quick Rule

    private var connectionsTabBody: AnyView {
        AnyView(VStack(alignment: .leading, spacing: 8) {
            if let feedback = viewModel.ruleFeedbackMessage, !feedback.isEmpty {
                HStack(spacing: 6) {
                    CraftStatusDot(
                        color: viewModel.isRuleFeedbackError ? palette.statusRed : palette.statusGreen,
                        size: 5.5
                    )
                    flxText(feedback, 11.5, .medium, viewModel.isRuleFeedbackError ? palette.statusRed : palette.textPrimary)
                        .lineLimit(1)
                    Spacer()
                }
                .padding(.horizontal, 10)
                .frame(height: 26)
                .craftBg(palette.inputFill, radius: 7)
            }

            if viewModel.recentConnections.isEmpty {
                HStack(spacing: 8) {
                    flxIcon("arrow.left.arrow.right", 12, .regular, palette.textTertiary)
                    flxText(localeStore.ui("connect.connections_empty"), 12.5, .regular, palette.textSecondary)
                    Spacer()
                }
                .padding(.vertical, 12)
            } else {
                VStack(spacing: 0) {
                    ForEach(Array(viewModel.recentConnections.prefix(6).enumerated()), id: \.element.id) { idx, conn in
                        if idx > 0 {
                            flxDivider(palette.hairline)
                        }
                        LiveConnectionRow(
                            conn: conn,
                            isHovered: hoveredConnId == conn.id,
                            palette: palette,
                            localeStore: localeStore,
                            isCompactLayout: isCompactConnections,
                            onHoverChanged: { hovering in
                                hoveredConnId = hovering ? conn.id : (hoveredConnId == conn.id ? nil : hoveredConnId)
                            },
                            onQuickRule: { target, outbound in
                                Task { await viewModel.createQuickDomainRule(fromTarget: target, outbound: outbound) }
                            }
                        )
                    }
                }
            }
        })
    }

    // MARK: - Tab 2: Hot Network Recovery (`network.recover`) + Self-Heal (`heal.run`)

    private var healTabBody: AnyView {
        AnyView(VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 12) {
                VStack(alignment: .leading, spacing: 4) {
                    flxText(localeStore.ui("recover.title"), 13, .medium, palette.textPrimary)

                    if let statusMsg = viewModel.networkRecoverStatusMessage, !statusMsg.isEmpty {
                        flxText(statusMsg, 12, .regular, viewModel.isNetworkRecoverError ? palette.statusRed : palette.statusGreen)
                            .lineLimit(1)
                    } else {
                        flxText(localeStore.ui("recover.hint"), 12, .regular, palette.textSecondary)
                            .lineLimit(1)
                    }
                }

                Spacer(minLength: 8)

                CraftBorderedButton(
                    title: localeStore.ui(viewModel.isRecoveringNetwork ? "recover.running" : "recover.btn"),
                    systemImage: "arrow.triangle.2.circlepath",
                    palette: palette,
                    disabled: viewModel.isRecoveringNetwork
                ) {
                    Task { await viewModel.recoverNetwork(reason: .manual) }
                }
            }

            flxDivider(palette.hairline)

            HStack(spacing: 12) {
                VStack(alignment: .leading, spacing: 4) {
                    flxText(localeStore.ui("settings.heal_btn"), 13, .medium, palette.textPrimary)

                    if let report = viewModel.lastHealReport {
                        Text(
                            report.state.isVerifiedHealthy
                                ? localeStore.ui("settings.heal_ok", params: ["ms": "\(report.verifiedRttMs ?? 0)"])
                                : localeStore.ui("settings.heal_fail")
                        )
                        .font(flxFont(12))
                        .foregroundColor(report.state.isVerifiedHealthy ? palette.statusGreen : palette.statusAmber)
                    } else {
                        flxText(localeStore.ui("connect.rules_pin"), 12, .regular, palette.textSecondary)
                            .lineLimit(1)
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
        }
        .padding(.vertical, 4))
    }

    private func tabSymbol(for tab: ConnectInspectorTab) -> String {
        switch tab {
        case .connections: return "arrow.left.arrow.right"
        case .heal: return "stethoscope"
        }
    }

    private func tabTitleKey(for tab: ConnectInspectorTab) -> String {
        switch tab {
        case .connections: return "connect.tab_connections"
        case .heal: return "connect.tab_heal"
        }
    }
}

/// Shared live connection row with 1-click `Set Rule` menu used across Home and Nodes views.
struct LiveConnectionRow: View {
    let conn: TrafficConnectionRecord
    let isHovered: Bool
    let palette: FlxCraftPalette
    @ObservedObject var localeStore: GlobalLocaleStore
    var isCompactLayout: Bool = false
    let onHoverChanged: (Bool) -> Void
    let onQuickRule: (String, String) -> Void

    private var localizedOutbound: String {
        switch conn.outbound.lowercased() {
        case "direct":
            return localeStore.ui("mode.direct")
        case "reject":
            return localeStore.ui("rules.target.reject")
        default:
            return conn.outbound
        }
    }

    var body: some View {
        HStack(spacing: isCompactLayout ? 7 : 10) {
            CraftStatusDot(
                color: conn.active ? palette.statusGreen : palette.textTertiary,
                size: 5.5
            )

            VStack(alignment: .leading, spacing: 2) {
                flxText(conn.target, 12.5, .medium, palette.textPrimary)
                    .lineLimit(1)
                    .truncationMode(.tail)
                    .help(conn.target)
                    .ltrTechnicalField()

                flxText("\(localizedOutbound) · \(conn.protocolName.uppercased())", 11, .regular, palette.textSecondary)
                    .lineLimit(1)
                    .truncationMode(.tail)
            }
            .layoutPriority(1)

            Spacer(minLength: 4)

            Text(
                isCompactLayout
                    ? "↓ \(TrafficFormatter.formatBytes(conn.downBytes))"
                    : "↑ \(TrafficFormatter.formatBytes(conn.upBytes)) ↓ \(TrafficFormatter.formatBytes(conn.downBytes))"
            )
            .font(flxFont(11, .regular, .monospaced))
            .foregroundColor(palette.textSecondary)
            .lineLimit(1)
            .fixedSize(horizontal: true, vertical: false)
            .ltrTechnicalField()

            Menu {
                quickRuleOption("connections.quick_us", outbound: "auto:US")
                quickRuleOption("connections.quick_jp", outbound: "auto:JP")
                quickRuleOption("connections.quick_hk", outbound: "auto:HK")
                quickRuleOption("connections.quick_sg", outbound: "auto:SG")
                Divider()
                quickRuleOption("rules.target.direct", outbound: "direct")
                quickRuleOption("rules.target.reject", outbound: "reject")
            } label: {
                if isCompactLayout && !isHovered {
                    flxIcon("line.3.horizontal.decrease.circle", 11.5, .medium, palette.textSecondary)
                } else {
                    flxText(localeStore.ui("connections.set_rule"), 11, .medium, isHovered ? palette.textPrimary : palette.textSecondary)
                }
            }
            .menuStyle(.borderlessButton)
            .fixedSize()
            .padding(.horizontal, isCompactLayout && !isHovered ? 6 : 8)
            .frame(height: 22)
            .craftBoxSurface(fill: isHovered ? palette.rowSelectedFill : palette.badgeFill, border: palette.badgeBorder, radius: 6, lineWidth: 0.5)
            .help(localeStore.ui("connections.set_rule"))
        }
        .padding(flxEdge(4, 8))
        .craftBg(isHovered ? palette.rowHoverFill : .clear, radius: 6)
        .onHover(perform: onHoverChanged)
    }

    private func quickRuleOption(_ titleKey: String, outbound: String) -> some View {
        Button(localeStore.ui(titleKey)) {
            onQuickRule(conn.target, outbound)
        }
    }
}
