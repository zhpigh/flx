// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Tier 1 Hero Control Card for `HomeOverviewView`.
struct HomeHeroControlCard: View {
    @ObservedObject var viewModel: AppViewModel
    let palette: FlxCraftPalette
    @ObservedObject var localeStore: GlobalLocaleStore
    @State private var isExitHovered: Bool = false
    @State private var isConcurrentExpanded: Bool = false

    private var currentMode: RoutingMode { viewModel.status?.mode ?? .rule }

    var body: AnyView {
        let p = palette
        let isConnected = viewModel.isProtectedActive
        let activeNode = viewModel.effectiveDefaultExitNode
        let dotColor = craftConnectionDotColor(phase: viewModel.connectionPhase, isSysProxyEnabled: viewModel.isSysProxyEnabled, palette: p)
        let headline = isConnected ? localeStore.ui("status.connected")
            : (viewModel.connectionPhase == .offline ? localeStore.ui("status.offline")
                : (viewModel.connectionPhase == .connected ? localeStore.ui("status.disconnected") : localeStore.ui("status.reconnecting")))

        var topRow: [AnyView] = [CraftStatusDot(color: dotColor, size: 7.5), flxText(headline, 21, .semibold, p.textPrimary).flxTrack(-0.35).flxLineLimit(1)]
        if viewModel.isModeOverriddenByNode { topRow.append(CraftProtocolBadge(label: localeStore.ui("inspector.override_active_pill"), palette: p)) }
        topRow.append(flxSpacer(8))
        topRow.append(CraftToggleSwitch(isOn: viewModel.isSysProxyEnabled, activeColor: p.accent, palette: p, disabled: viewModel.isTogglingSysProxy || viewModel.connectionPhase == .offline) {
            viewModel.requestMasterSwitchFromUI($0)
        }.flxHelp(localeStore.ui("help.master_switch")))

        let modes = RoutingMode.uiModes
        let hasLive = TrafficFormatter.hasLiveSparklineSignal(samples: viewModel.trafficHistory, isActive: isConnected)
        var trafficRows: [AnyView] = [
            flxHList(alignment: .firstTextBaseline, spacing: 10, [
                flxText(TrafficFormatter.formatSpeed(viewModel.trafficStats.downBps), 19, .semibold, isConnected ? p.textPrimary : p.textTertiary, .monospaced).flxTrack(-0.35).flxLineLimit(1).flxFixed(horizontal: true, vertical: false).ltrTechnicalField(),
                flxText("↑ \(TrafficFormatter.formatSpeed(viewModel.trafficStats.upBps))", 11.5, .medium, isConnected ? p.neutralMeta : p.textTertiary, .monospaced).flxLineLimit(1).flxFixed(horizontal: true, vertical: false).ltrTechnicalField(),
                flxSpacer(6),
                flxText("↑ \(TrafficFormatter.formatBytes(viewModel.trafficStats.totalUpBytes)) · ↓ \(TrafficFormatter.formatBytes(viewModel.trafficStats.totalDownBytes))", 11, .regular, p.textTertiary, .monospaced).flxLineLimit(1).ltrTechnicalField()
            ])
        ]
        if hasLive {
            trafficRows.append(AnyView(SpeedSparklineView(samples: viewModel.trafficHistory, isActive: isConnected, palette: p).flxFrame(height: 36).transition(.opacity)))
        }

        return flxVList(alignment: .leading, spacing: 13, [
            flxHList(alignment: .center, spacing: 8, topRow),
            flxHList(spacing: 10, [
                defaultExitButton(activeNode: activeNode), flxSpacer(8),
                flxSegmented(labels: modes.map { localeStore.ui("mode.\($0.rawValue)") }, selected: modes.firstIndex(of: currentMode) ?? 0, helps: modes.map { localeStore.ui("help.mode_global.\($0.rawValue)") }, palette: p) { idx in
                    flxTask { await viewModel.setMode(modes[idx]) }
                }
            ]),
            Wave31NodeGroupViews.homeConcurrentCapsule(viewModel: viewModel, palette: p, localeStore: localeStore, isExpanded: isConcurrentExpanded) {
                withAnimation(.easeInOut(duration: 0.15)) { isConcurrentExpanded.toggle() }
            },
            flxDivider(p.hairline),
            AnyView(flxVList(alignment: .leading, spacing: 8, trafficRows).animation(.easeInOut(duration: 0.18), value: hasLive))
        ]).flxPad(16).flxClip().craftElevatedCard(palette: p, cornerRadius: 12)
    }

    @inline(never)
    private func defaultExitButton(activeNode: OutboundNode?) -> AnyView {
        var items: [AnyView] = []
        if viewModel.userNodes.isEmpty {
            items = [flxIcon("plus.circle", 11.5, .medium, palette.accent), flxText(localeStore.ui("nodes.empty_cta"), 12, .medium, palette.textPrimary).flxLineLimit(1)]
        } else {
            items.append(flxText(localeStore.ui("connect.default_egress", params: ["node": viewModel.defaultExitDisplayName()]), 12, .medium, palette.textPrimary).flxLineLimit(1, trunc: .tail))
            if let activeNode, !activeNode.isBuiltin {
                let lat = viewModel.latencyDisplay(for: activeNode)
                items.append(flxText("·", 12, .regular, palette.textTertiary))
                items.append(flxText(latencyText(for: lat, localeStore: localeStore), 11.5, .regular, craftLatencyColor(for: lat, palette: palette), .monospaced).flxLineLimit(1).flxFixed(horizontal: true, vertical: false).ltrTechnicalField())
            }
            items.append(flxIcon("chevron.right", 9.5, .semibold, palette.textTertiary))
        }
        return _flxPlainBtn(
            flxHList(spacing: 6, items).flxPad(.horizontal, 10).flxFrame(height: 28)
                .craftBoxSurface(fill: isExitHovered ? palette.rowHoverFill : palette.inputFill, border: palette.hairline, radius: 7, lineWidth: 0.5)
        ) {
            if viewModel.userNodes.isEmpty { viewModel.lastAddError = nil; viewModel.isAddSheetPresented = true }
            else { viewModel.selectPage(.connect) }
        }.flxHelp(localeStore.ui("home.switch_node_help")).flxHover { isExitHovered = $0 }
    }
}
