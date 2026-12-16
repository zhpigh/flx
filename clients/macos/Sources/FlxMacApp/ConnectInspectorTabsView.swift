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

    var body: AnyView {
        FlxVStack(spacing: 0) {
            FlxHStack(spacing: 16) {
                flxHList(spacing: 16, ConnectInspectorTab.allCases.map { tab in
                    let isSelected = activeTab == tab
                    let fg = isSelected ? palette.textPrimary : palette.textSecondary
                    return FlxBtn {
                        activeTab = tab
                        if tab == .connections {
                            Task { await viewModel.fetchConnections() }
                        }
                    } label: {
                        FlxVStack(spacing: 0) {
                            FlxHStack(spacing: 4) {
                                flxIcon(tabSymbol(for: tab), 11.5, isSelected ? .medium : .regular, fg)
                                flxText(localeStore.ui(tabTitleKey(for: tab)), 12, isSelected ? .medium : .regular, fg)
                                    .flxLineLimit(1)
                                    .flxFixed(horizontal: true, vertical: false)
                            }
                            .flxFrame(height: 38)

                            Rectangle()
                                .fill(isSelected ? palette.accent : .clear)
                                .flxFrame(height: 2)
                        }
                        .flxShapeRect()
                    }
                })

                Spacer(minLength: 4)

                if activeTab == .connections {
                    FlxBtn {
                        Task { await viewModel.fetchConnections() }
                    } label: {
                        flxIcon("arrow.clockwise", 11.5, .regular, palette.textSecondary)
                    }
                }
            }
            .flxPad(.horizontal, 14)

            flxDivider(palette.hairline)

            (activeTab == .connections ? connectionsTabBody : healTabBody)
                .flxPad(16)
        }
        .flxClip()
        .craftElevatedCard(palette: palette, cornerRadius: 12)
        .flxOnAppear {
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
        .flxAny()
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
        FlxVStack(alignment: .leading, spacing: 8) {
            if let feedback = viewModel.ruleFeedbackMessage, !feedback.isEmpty {
                FlxHStack(spacing: 6) {
                    CraftStatusDot(
                        color: viewModel.isRuleFeedbackError ? palette.statusRed : palette.statusGreen,
                        size: 5.5
                    )
                    flxText(feedback, 11.5, .medium, viewModel.isRuleFeedbackError ? palette.statusRed : palette.textPrimary)
                        .flxLineLimit(1)
                    Spacer()
                }
                .flxPad(.horizontal, 10)
                .flxFrame(height: 26)
                .craftBg(palette.inputFill, radius: 7)
            }

            if viewModel.recentConnections.isEmpty {
                FlxHStack(spacing: 8) {
                    flxIcon("arrow.left.arrow.right", 12, .regular, palette.textTertiary)
                    flxText(localeStore.ui("connect.connections_empty"), 12.5, .regular, palette.textSecondary)
                    Spacer()
                }
                .flxPad(.vertical, 12)
            } else {
                flxVList(spacing: 0, viewModel.recentConnections.prefix(6).enumerated().flatMap { idx, conn -> [AnyView] in
                    let row = AnyView(LiveConnectionRow(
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
                    ))
                    return idx > 0 ? [flxDivider(palette.hairline), row] : [row]
                })
            }
        }
    }

    // MARK: - Tab 2: Hot Network Recovery (`network.recover`) + Self-Heal (`heal.run`)

    private var healTabBody: AnyView {
        FlxVStack(alignment: .leading, spacing: 10) {
            FlxHStack(spacing: 12) {
                FlxVStack(alignment: .leading, spacing: 4) {
                    flxText(localeStore.ui("recover.title"), 13, .medium, palette.textPrimary)

                    if let statusMsg = viewModel.networkRecoverStatusMessage, !statusMsg.isEmpty {
                        flxText(statusMsg, 12, .regular, viewModel.isNetworkRecoverError ? palette.statusRed : palette.statusGreen)
                            .flxLineLimit(1)
                    } else {
                        flxText(localeStore.ui("recover.hint"), 12, .regular, palette.textSecondary)
                            .flxLineLimit(1)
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

            FlxHStack(spacing: 12) {
                FlxVStack(alignment: .leading, spacing: 4) {
                    flxText(localeStore.ui("settings.heal_btn"), 13, .medium, palette.textPrimary)

                    if let report = viewModel.lastHealReport {
                        Text(
                            report.state.isVerifiedHealthy
                                ? localeStore.ui("settings.heal_ok", params: ["ms": "\(report.verifiedRttMs ?? 0)"])
                                : localeStore.ui("settings.heal_fail")
                        )
                        .flxSetFont(flxFont(12))
                        .flxFg(report.state.isVerifiedHealthy ? palette.statusGreen : palette.statusAmber)
                    } else {
                        flxText(localeStore.ui("connect.rules_pin"), 12, .regular, palette.textSecondary)
                            .flxLineLimit(1)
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
        .flxPad(.vertical, 4)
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

    var body: AnyView {
        FlxHStack(spacing: isCompactLayout ? 7 : 10) {
            CraftStatusDot(
                color: conn.active ? palette.statusGreen : palette.textTertiary,
                size: 5.5
            )

            FlxVStack(alignment: .leading, spacing: 2) {
                flxText(conn.target, 12.5, .medium, palette.textPrimary)
                    .flxLineLimit(1, trunc: .middle)
                    .flxHelp(conn.target)
                    .ltrTechnicalField()

                flxText("\(localizedOutbound) · \(conn.protocolName.uppercased())", 11, .regular, palette.textSecondary)
                    .flxLineLimit(1, trunc: .tail)
            }
            .flxHelp(conn.target)
            .layoutPriority(1)

            Spacer(minLength: 4)

            Text(
                isCompactLayout
                    ? "↓ \(TrafficFormatter.formatBytes(conn.downBytes))"
                    : "↑ \(TrafficFormatter.formatBytes(conn.upBytes)) ↓ \(TrafficFormatter.formatBytes(conn.downBytes))"
            )
            .flxSetFont(flxFont(11, .regular, .monospaced))
            .flxFg(palette.textSecondary)
            .flxLineLimit(1)
            .flxFixed(horizontal: true, vertical: false)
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
            .flxBorderlessMenu()
            .fixedSize()
            .flxPad(.horizontal, isCompactLayout && !isHovered ? 6 : 8)
            .flxFrame(height: 22)
            .craftBoxSurface(fill: isHovered ? palette.rowSelectedFill : palette.badgeFill, border: palette.badgeBorder, radius: 6, lineWidth: 0.5)
            .flxHelp(localeStore.ui("connections.set_rule"))
        }
        .flxPad(flxEdge(4, 8))
        .craftBg(isHovered ? palette.rowHoverFill : .clear, radius: 6)
        .flxHover(onHoverChanged)
    }

    private func quickRuleOption(_ titleKey: String, outbound: String) -> some View {
        Button(localeStore.ui(titleKey)) {
            onQuickRule(conn.target, outbound)
        }
    }
}
