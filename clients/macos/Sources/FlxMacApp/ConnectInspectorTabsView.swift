// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

enum ConnectInspectorTab: String, CaseIterable, Identifiable {
    case connections, heal
    var id: String { rawValue }
}

/// Focused 2-tab bottom card inside `ConnectView`.
struct ConnectInspectorTabsView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore
    var isCompactConnections: Bool = false

    @State private var activeTab: ConnectInspectorTab = .connections
    @State private var hoveredConnId: String?

    private var palette: FlxCraftPalette { FlxCraftPalette.resolve(themeController.resolvedTheme) }

    var body: AnyView {
        var hdrItems: [AnyView] = [
            flxHList(spacing: 16, ConnectInspectorTab.allCases.map { tab in
                let isSelected = activeTab == tab
                let fg = isSelected ? palette.textPrimary : palette.textSecondary
                return _flxPlainBtn(flxVList(spacing: 0, [
                    flxHList(spacing: 4, [
                        flxIcon(tab == .connections ? "arrow.left.arrow.right" : "stethoscope", 11.5, isSelected ? .medium : .regular, fg),
                        flxText(localeStore.ui(tab == .connections ? "connect.tab_connections" : "connect.tab_heal"), 12, isSelected ? .medium : .regular, fg).flxLineLimit(1).flxFixed(horizontal: true, vertical: false)
                    ]).flxFrame(height: 38),
                    Rectangle().fill(isSelected ? palette.accent : .clear).flxFrame(height: 2)
                ]).flxShapeRect()) {
                    activeTab = tab
                    if tab == .connections { flxTask { await viewModel.fetchConnections() } }
                }
            }),
            flxSpacer(4)
        ]
        if activeTab == .connections {
            hdrItems.append(CraftBorderedButton(
                title: localeStore.ui("liveconn.open_entry"),
                height: 22, horizontalPadding: 8, palette: palette
            ) { viewModel.openLiveConnectionsSheet() })
            hdrItems.append(_flxPlainBtn(flxIcon("arrow.clockwise", 11.5, .regular, palette.textSecondary)) {
                flxTask { await viewModel.fetchConnections() }
            })
        }
        return flxVList(spacing: 0, [
            flxHList(spacing: 16, hdrItems).flxPad(.horizontal, 14),
            flxDivider(palette.hairline),
            (activeTab == .connections ? connectionsTabBody : healTabBody).flxPad(16)
        ])
        .flxClip().craftElevatedCard(palette: palette, cornerRadius: 12)
        .flxOnAppear {
            if let preferred = ConnectInspectorTab(rawValue: viewModel.preferredConnectInspectorTab) { activeTab = preferred }
            triggerConnectionsRefreshIfNeeded()
        }
        .onChange(of: viewModel.connectionPhase) { _, _ in triggerConnectionsRefreshIfNeeded() }
        .onChange(of: viewModel.isSysProxyEnabled) { _, _ in triggerConnectionsRefreshIfNeeded() }
        .flxAny()
    }

    private func triggerConnectionsRefreshIfNeeded() {
        guard activeTab == .connections, viewModel.connectionPhase == .connected, viewModel.isSysProxyEnabled else { return }
        flxTask { await viewModel.fetchConnections() }
    }

    private var connectionsTabBody: AnyView {
        var rows: [AnyView] = []
        if let feedback = viewModel.ruleFeedbackMessage, !feedback.isEmpty {
            rows.append(flxHList(spacing: 6, [
                CraftStatusDot(color: viewModel.isRuleFeedbackError ? palette.statusRed : palette.statusGreen, size: 5.5),
                flxText(feedback, 11.5, .medium, viewModel.isRuleFeedbackError ? palette.statusRed : palette.textPrimary).flxLineLimit(1),
                flxSpacer()
            ]).flxPad(.horizontal, 10).flxFrame(height: 26).craftBg(palette.inputFill, radius: 7))
        }
        if viewModel.recentConnections.isEmpty {
            rows.append(flxHList(spacing: 8, [
                flxIcon("arrow.left.arrow.right", 12, .regular, palette.textTertiary),
                flxText(localeStore.ui("connect.connections_empty"), 12.5, .regular, palette.textSecondary),
                flxSpacer()
            ]).flxPad(.vertical, 12))
        } else {
            var cRows: [AnyView] = []
            for (idx, conn) in viewModel.recentConnections.prefix(6).enumerated() {
                if idx > 0 { cRows.append(flxDivider(palette.hairline)) }
                cRows.append(LiveConnectionRow(conn: conn, isHovered: hoveredConnId == conn.id, palette: palette, localeStore: localeStore, isCompactLayout: isCompactConnections, onHoverChanged: {
                    hoveredConnId = $0 ? conn.id : (hoveredConnId == conn.id ? nil : hoveredConnId)
                }, onQuickRule: { target, outbound in flxTask { await viewModel.createQuickDomainRule(fromTarget: target, outbound: outbound) } }))
            }
            rows.append(flxVList(spacing: 0, cRows))
        }
        return flxVList(alignment: .leading, spacing: 8, rows)
    }

    private var healTabBody: AnyView {
        let recSub: AnyView
        if let msg = viewModel.networkRecoverStatusMessage, !msg.isEmpty {
            recSub = flxText(msg, 12, .regular, viewModel.isNetworkRecoverError ? palette.statusRed : palette.statusGreen).flxLineLimit(1)
        } else {
            recSub = flxText(localeStore.ui("recover.hint"), 12, .regular, palette.textSecondary).flxLineLimit(1)
        }
        let healSub: AnyView
        if let report = viewModel.lastHealReport {
            let txt = report.state.isVerifiedHealthy ? localeStore.ui("settings.heal_ok", params: ["ms": "\(report.verifiedRttMs ?? 0)"]) : localeStore.ui("settings.heal_fail")
            healSub = flxText(txt, 12, .regular, report.state.isVerifiedHealthy ? palette.statusGreen : palette.statusAmber)
        } else {
            healSub = flxText(localeStore.ui("connect.rules_pin"), 12, .regular, palette.textSecondary).flxLineLimit(1)
        }
        return flxVList(alignment: .leading, spacing: 10, [
            flxHList(spacing: 12, [
                flxVList(alignment: .leading, spacing: 4, [flxText(localeStore.ui("recover.title"), 13, .medium, palette.textPrimary), recSub]),
                flxSpacer(8),
                CraftBorderedButton(title: localeStore.ui(viewModel.isRecoveringNetwork ? "recover.running" : "recover.btn"), systemImage: "arrow.triangle.2.circlepath", palette: palette, disabled: viewModel.isRecoveringNetwork) {
                    flxTask { await viewModel.recoverNetwork(reason: .manual) }
                }
            ]),
            flxDivider(palette.hairline),
            flxHList(spacing: 12, [
                flxVList(alignment: .leading, spacing: 4, [flxText(localeStore.ui("settings.heal_btn"), 13, .medium, palette.textPrimary), healSub]),
                flxSpacer(8),
                CraftBorderedButton(title: localeStore.ui(viewModel.isHealing ? "settings.healing" : "settings.heal_btn"), systemImage: "wrench.and.screwdriver", palette: palette, disabled: viewModel.isHealing) {
                    flxTask { await viewModel.runSelfHeal() }
                }
            ])
        ]).flxPad(.vertical, 4)
    }
}

/// Shared live connection row with 1-click `Set Rule` menu used across Home and Nodes views.
@MainActor @inline(never)
func LiveConnectionRow(
    conn: TrafficConnectionRecord, isHovered: Bool, palette: FlxCraftPalette, localeStore: GlobalLocaleStore,
    isCompactLayout: Bool = false, onHoverChanged: @escaping (Bool) -> Void, onQuickRule: @escaping (String, String) -> Void
) -> AnyView {
    let low = conn.outbound.lowercased()
    let locOut = low == "direct" ? localeStore.ui("mode.direct") : (low == "reject" ? localeStore.ui("rules.target.reject") : conn.outbound)
    return flxHList(spacing: isCompactLayout ? 7 : 10, [
        CraftStatusDot(color: conn.active ? palette.statusGreen : palette.textTertiary, size: 5.5),
        AnyView(flxVList(alignment: .leading, spacing: 2, [
            flxText(conn.target, 12.5, .medium, palette.textPrimary).flxLineLimit(1, trunc: .middle).flxHelp(conn.target).ltrTechnicalField(),
            flxText("\(locOut) · \(conn.protocolName.uppercased())", 11, .regular, palette.textSecondary).flxLineLimit(1, trunc: .tail)
        ]).flxHelp(conn.target).layoutPriority(1)),
        flxSpacer(4),
        flxText(isCompactLayout ? "↓ \(TrafficFormatter.formatBytes(conn.downBytes))" : "↑ \(TrafficFormatter.formatBytes(conn.upBytes)) ↓ \(TrafficFormatter.formatBytes(conn.downBytes))", 11, .regular, palette.textSecondary, .monospaced)
            .flxLineLimit(1).flxFixed(horizontal: true, vertical: false).ltrTechnicalField(),
        Menu {
            Button(localeStore.ui("connections.quick_us")) { onQuickRule(conn.target, "auto:US") }
            Button(localeStore.ui("connections.quick_jp")) { onQuickRule(conn.target, "auto:JP") }
            Button(localeStore.ui("connections.quick_hk")) { onQuickRule(conn.target, "auto:HK") }
            Button(localeStore.ui("connections.quick_sg")) { onQuickRule(conn.target, "auto:SG") }
            Divider()
            Button(localeStore.ui("rules.target.direct")) { onQuickRule(conn.target, "direct") }
            Button(localeStore.ui("rules.target.reject")) { onQuickRule(conn.target, "reject") }
        } label: {
            flxText(localeStore.ui("connections.set_rule"), isCompactLayout ? 10.5 : 11, .medium, isHovered ? palette.textPrimary : palette.textSecondary)
        }
        .flxBorderlessMenu().flxFixed(horizontal: true, vertical: true)
        .flxPad(.horizontal, isCompactLayout ? 6 : 8).flxFrame(height: 22)
        .craftBoxSurface(fill: isHovered ? palette.rowSelectedFill : palette.badgeFill, border: palette.badgeBorder, radius: 6, lineWidth: 0.5)
        .flxHelp(localeStore.ui("connections.set_rule"))
    ]).flxPad(flxEdge(4, 8)).craftBg(isHovered ? palette.rowHoverFill : .clear, radius: 6).flxHover(onHoverChanged)
}
