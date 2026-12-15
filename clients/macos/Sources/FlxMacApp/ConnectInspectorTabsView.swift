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
                    Text(feedback)
                        .font(.system(size: 11.5, weight: .medium))
                        .foregroundStyle(viewModel.isRuleFeedbackError ? palette.statusRed : palette.textPrimary)
                        .lineLimit(1)
                    Spacer()
                }
                .padding(.horizontal, 10)
                .frame(height: 26)
                .background(palette.inputFill, in: RoundedRectangle(cornerRadius: 7, style: .continuous))
            }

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
                    Text(localeStore.ui("recover.title"))
                        .font(.system(size: 13, weight: .medium))
                        .foregroundStyle(palette.textPrimary)

                    if let statusMsg = viewModel.networkRecoverStatusMessage, !statusMsg.isEmpty {
                        Text(statusMsg)
                            .font(.system(size: 12))
                            .foregroundStyle(viewModel.isNetworkRecoverError ? palette.statusRed : palette.statusGreen)
                            .lineLimit(1)
                    } else {
                        Text(localeStore.ui("recover.hint"))
                            .font(.system(size: 12))
                            .foregroundStyle(palette.textSecondary)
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

            Rectangle()
                .fill(palette.hairline)
                .frame(height: 0.5)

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
                Text(conn.target)
                    .font(.system(size: 12.5, weight: .medium))
                    .foregroundStyle(palette.textPrimary)
                    .lineLimit(1)
                    .truncationMode(.tail)
                    .help(conn.target)
                    .ltrTechnicalField()

                Text("\(localizedOutbound) · \(conn.protocolName.uppercased())")
                    .font(.system(size: 11))
                    .foregroundStyle(palette.textSecondary)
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
            .font(.system(size: 11, design: .monospaced))
            .foregroundStyle(palette.textSecondary)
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
                    Image(systemName: "line.3.horizontal.decrease.circle")
                        .font(.system(size: 11.5, weight: .medium))
                        .foregroundStyle(palette.textSecondary)
                } else {
                    Text(localeStore.ui("connections.set_rule"))
                        .font(.system(size: 11, weight: .medium))
                        .foregroundStyle(isHovered ? palette.textPrimary : palette.textSecondary)
                }
            }
            .menuStyle(.borderlessButton)
            .fixedSize()
            .padding(.horizontal, isCompactLayout && !isHovered ? 6 : 8)
            .frame(height: 22)
            .background(
                isHovered ? palette.rowSelectedFill : palette.badgeFill,
                in: RoundedRectangle(cornerRadius: 6, style: .continuous)
            )
            .overlay {
                RoundedRectangle(cornerRadius: 6, style: .continuous)
                    .strokeBorder(palette.badgeBorder, lineWidth: 0.5)
            }
            .help(localeStore.ui("connections.set_rule"))
        }
        .padding(.vertical, 8)
        .padding(.horizontal, 4)
        .background(
            isHovered ? palette.rowHoverFill : .clear,
            in: RoundedRectangle(cornerRadius: 6, style: .continuous)
        )
        .onHover(perform: onHoverChanged)
    }

    private func quickRuleOption(_ titleKey: String, outbound: String) -> some View {
        Button(localeStore.ui(titleKey)) {
            onQuickRule(conn.target, outbound)
        }
    }
}
