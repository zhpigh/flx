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

    var body: AnyView {
        let p = palette
        let isConnected = viewModel.isProtectedActive
        let activeNode = viewModel.effectiveDefaultExitNode
        let dotColor = craftConnectionDotColor(phase: viewModel.connectionPhase, isSysProxyEnabled: viewModel.isSysProxyEnabled, palette: p)
        let headline = isConnected ? localeStore.ui("status.connected")
            : (viewModel.connectionPhase == .offline ? localeStore.ui("status.offline")
                : (viewModel.connectionPhase == .connected ? localeStore.ui("status.disconnected") : localeStore.ui("status.reconnecting")))

        var topRow: [AnyView] = [
            CraftStatusDot(color: dotColor, size: 7.5),
            flxText(headline, 21, .semibold, p.textPrimary).flxTrack(-0.35).flxLineLimit(1)
        ]
        if viewModel.isModeOverriddenByNode {
            topRow.append(CraftProtocolBadge(label: localeStore.ui("inspector.override_active_pill"), palette: p))
        }
        topRow.append(flxSpacer(8))
        topRow.append(CraftToggleSwitch(
            isOn: viewModel.isSysProxyEnabled,
            activeColor: p.accent,
            palette: p,
            disabled: viewModel.isTogglingSysProxy,
            accessibilityLabel: localeStore.ui("help.master_switch")
        ) {
            viewModel.requestHeroMasterSwitchFromUI($0)
        }.flxHelp(localeStore.ui("help.master_switch")))

        var exitRowItems: [AnyView] = [defaultExitControl(activeNode: activeNode), flxSpacer(8)]
        if !viewModel.routableUserNodes.isEmpty {
            exitRowItems.append(CraftBorderedButton(
                title: localeStore.ui(viewModel.isTestingLatency ? "action.testing" : "action.test_all_speed"),
                systemImage: viewModel.isTestingLatency ? "hourglass" : "speedometer",
                height: 28, horizontalPadding: 12, palette: p,
                disabled: viewModel.isTestingLatency || viewModel.connectionPhase == .offline
            ) {
                flxTask { await viewModel.testLatency() }
            }.flxHelp(localeStore.ui("help.speed_test")))
        }

        let hasLive = TrafficFormatter.hasLiveSparklineSignal(samples: viewModel.trafficHistory, isActive: isConnected)
        var trafficRows: [AnyView] = [
            flxHList(alignment: .firstTextBaseline, spacing: 10, [
                flxText(TrafficFormatter.formatSpeed(viewModel.trafficStats.downBps), 19, .semibold, isConnected ? p.textPrimary : p.textTertiary, .monospaced)
                    .flxTrack(-0.35).flxLineLimit(1).flxFixed(horizontal: true, vertical: false).ltrTechnicalField(),
                flxText("↑ \(TrafficFormatter.formatSpeed(viewModel.trafficStats.upBps))", 11.5, .medium, isConnected ? p.textSecondary : p.textTertiary, .monospaced)
                    .flxLineLimit(1).flxFixed(horizontal: true, vertical: false).ltrTechnicalField(),
                flxSpacer(6),
                flxText("↑ \(TrafficFormatter.formatBytes(viewModel.trafficStats.totalUpBytes)) · ↓ \(TrafficFormatter.formatBytes(viewModel.trafficStats.totalDownBytes))", 11, .regular, p.textSecondary, .monospaced)
                    .flxLineLimit(1).ltrTechnicalField()
            ])
        ]
        if hasLive {
            trafficRows.append(AnyView(SpeedSparklineView(samples: viewModel.trafficHistory, isActive: isConnected, palette: p).flxFrame(height: 32).transition(.opacity)))
        }

        var cardItems: [AnyView] = [flxHList(alignment: .center, spacing: 8, topRow)]
        if let hint = viewModel.masterSwitchInlineHint {
            cardItems.append(masterSwitchInlineHintBar(hint, palette: p))
        }
        cardItems.append(flxHList(alignment: .center, spacing: 8, exitRowItems))
        cardItems.append(Wave31NodeGroupViews.homeConcurrentCapsule(viewModel: viewModel, palette: p, localeStore: localeStore, isExpanded: isConcurrentExpanded) {
            withAnimation(.easeInOut(duration: 0.15)) { isConcurrentExpanded.toggle() }
        })
        cardItems.append(flxDivider(p.hairline))
        cardItems.append(AnyView(flxVList(alignment: .leading, spacing: 7, trafficRows).animation(.easeInOut(duration: 0.18), value: hasLive)))

        return flxVList(alignment: .leading, spacing: 14, cardItems)
            .flxPad(flxEdge(18, 16)).flxClip().craftElevatedCard(palette: p, cornerRadius: 12)
    }

    @inline(never)
    private func masterSwitchInlineHintBar(_ hint: MasterSwitchInlineHint, palette p: FlxCraftPalette) -> AnyView {
        flxHList(alignment: .center, spacing: 8, [
            flxIcon(hint == .missingNodes ? "globe" : "shield", 12, .medium, p.statusAmber),
            flxText(localeStore.ui(hint.messageKey), 12, .medium, p.textPrimary)
                .flxLineLimit(2).flxFixed(horizontal: false, vertical: true),
            flxSpacer(6),
            CraftPrimaryButton(
                title: localeStore.ui(hint.actionKey),
                height: 28, horizontalPadding: 12, fontSize: 12, palette: p
            ) {
                viewModel.performMasterSwitchInlineHintAction()
            },
            _flxPlainBtn(flxIcon("xmark", 10, .medium, p.textTertiary).flxFrame(width: 22, height: 22)) {
                viewModel.dismissMasterSwitchInlineHint()
            }.flxA11yLabel(localeStore.ui("add.cancel"))
        ])
        .flxPad(flxEdge(12, 8))
        .craftBg(p.cardSecondary, radius: 8)
    }

    @inline(never)
    private func defaultExitControl(activeNode: OutboundNode?) -> AnyView {
        if viewModel.routableUserNodes.isEmpty {
            return CraftPrimaryButton(
                title: localeStore.ui("home.exit_import_cta"),
                systemImage: "plus",
                height: 28,
                horizontalPadding: 12,
                fontSize: 12,
                palette: palette
            ) {
                viewModel.lastAddError = nil
                viewModel.isAddSheetPresented = true
            }
        }

        var items: [AnyView] = [
            flxText(localeStore.ui("connect.default_egress", params: ["node": viewModel.defaultExitDisplayName()]), 12, .medium, palette.textPrimary)
                .flxLineLimit(1, trunc: .tail)
        ]
        if let activeNode, !activeNode.isBuiltin {
            let lat = resolvedLatency(for: activeNode)
            let readout = exitHealthLabel(for: lat)
            let color = exitHealthColor(for: lat)
            items.append(flxText("·", 12, .regular, palette.textTertiary))
            items.append(flxText(readout, 11.5, .regular, color, .monospaced)
                .flxLineLimit(1).flxFixed(horizontal: true, vertical: false).ltrTechnicalField())
        }
        items.append(flxIcon("chevron.right", 9.5, .semibold, palette.textTertiary))

        return _flxPlainBtn(
            flxHList(spacing: 6, items).flxPad(.horizontal, 12).flxFrame(height: 28)
                .craftBg(isExitHovered ? palette.rowHoverFill : palette.cardSecondary, radius: 8).flxShapeRR(8)
        ) {
            viewModel.selectPage(.connect)
        }.flxA11yLabel(viewModel.defaultExitDisplayName()).flxHelp(localeStore.ui("home.switch_node_help")).flxHover { isExitHovered = $0 }
    }

    private func resolvedLatency(for node: OutboundNode) -> NodeLatencyDisplay {
        let base = viewModel.latencyDisplay(for: node)
        if base == .untested, let fallbackRtt = viewModel.status?.lastRttMs, fallbackRtt > 0 {
            return .measured(fallbackRtt)
        }
        return base
    }

    private func exitHealthLabel(for display: NodeLatencyDisplay) -> String {
        switch display {
        case .measured(let ms): return "\(ms) ms"
        case .timeout: return localeStore.ui("nodes.timeout")
        case .untested: return viewModel.connectionPhase == .connected ? localeStore.ui("home.exit_ready") : "—"
        }
    }

    private func exitHealthColor(for display: NodeLatencyDisplay) -> Color {
        switch display {
        case .measured, .timeout: return craftLatencyColor(for: display, palette: palette)
        case .untested: return palette.textSecondary
        }
    }
}
