// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Card 1 of `HomeOverviewView`: sole visual focus for connection status, master switch,
/// current default exit + latency, and connected-only live throughput.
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
        let dotColor = craftConnectionDotColor(
            phase: viewModel.connectionPhase,
            isSysProxyEnabled: viewModel.isSysProxyEnabled,
            palette: p
        )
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
                title: localeStore.ui(viewModel.isTestingLatency ? "action.testing" : "action.speed_test"),
                systemImage: viewModel.isTestingLatency ? "hourglass" : "speedometer",
                height: 28,
                horizontalPadding: 12,
                palette: p,
                disabled: viewModel.isTestingLatency || viewModel.connectionPhase == .offline
            ) {
                flxTask { await viewModel.testLatency() }
            }.flxHelp(localeStore.ui("help.speed_test")))
        }

        let bottomSection: AnyView
        if isConnected {
            let hasLive = TrafficFormatter.hasLiveSparklineSignal(samples: viewModel.trafficHistory, isActive: isConnected)
            var trafficRows: [AnyView] = [
                flxHList(alignment: .firstTextBaseline, spacing: 12, [
                    flxNumericText("↓ \(TrafficFormatter.formatSpeed(viewModel.trafficStats.downBps))", 18, .semibold, p.textPrimary)
                        .flxTrack(-0.3).flxLineLimit(1).flxFixed(horizontal: true, vertical: false).ltrTechnicalField(),
                    flxNumericText("↑ \(TrafficFormatter.formatSpeed(viewModel.trafficStats.upBps))", 12, .medium, p.textSecondary)
                        .flxLineLimit(1).flxFixed(horizontal: true, vertical: false).ltrTechnicalField(),
                    flxSpacer(6),
                    flxNumericText(
                        "↓ \(TrafficFormatter.formatBytes(viewModel.trafficStats.totalDownBytes)) · ↑ \(TrafficFormatter.formatBytes(viewModel.trafficStats.totalUpBytes))",
                        11.5, .regular, p.textSecondary
                    )
                    .flxLineLimit(1).ltrTechnicalField()
                ])
            ]
            if hasLive {
                trafficRows.append(
                    AnyView(
                        SpeedSparklineView(samples: viewModel.trafficHistory, isActive: isConnected, palette: p)
                            .flxFrame(height: 30)
                            .transition(.opacity)
                    )
                )
            }
            bottomSection = AnyView(
                flxVList(alignment: .leading, spacing: 8, trafficRows)
                    .animation(.easeInOut(duration: 0.18), value: hasLive)
            )
        } else {
            bottomSection = flxText(localeStore.ui("home.disconnected_ready_hint"), 12.5, .regular, p.textSecondary)
                .flxLineLimit(1)
        }

        var cardItems: [AnyView] = [flxHList(alignment: .center, spacing: 8, topRow)]
        if let hint = viewModel.masterSwitchInlineHint {
            cardItems.append(masterSwitchInlineHintBar(hint, palette: p))
        } else if viewModel.allRoutableNodesTimedOut && !viewModel.isTestingLatency {
            cardItems.append(allTimedOutGuidanceBar(palette: p))
        }
        cardItems.append(flxHList(alignment: .center, spacing: 8, exitRowItems))
        cardItems.append(
            Wave31NodeGroupViews.homeConcurrentCapsule(
                viewModel: viewModel,
                palette: p,
                localeStore: localeStore,
                isExpanded: isConcurrentExpanded
            ) {
                withAnimation(.easeInOut(duration: 0.15)) { isConcurrentExpanded.toggle() }
            }
        )
        cardItems.append(flxDivider(p.hairline))
        cardItems.append(bottomSection)

        return flxVList(alignment: .leading, spacing: 14, cardItems)
            .flxPad(flxEdge(20, 18)).flxClip().craftElevatedCard(palette: p, cornerRadius: 12)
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
    private func allTimedOutGuidanceBar(palette p: FlxCraftPalette) -> AnyView {
        flxHList(alignment: .center, spacing: 8, [
            flxIcon("bolt.slash", 11.5, .medium, p.textSecondary),
            flxText(localeStore.ui("nodes.all_timeout_hint"), 12, .regular, p.textSecondary)
                .flxLineLimit(2).flxFixed(horizontal: false, vertical: true),
            flxSpacer(6),
            CraftBorderedButton(
                title: localeStore.ui("nodes.retest_cta"),
                systemImage: "speedometer",
                height: 26, horizontalPadding: 10, palette: p,
                disabled: viewModel.isTestingLatency || viewModel.connectionPhase == .offline
            ) {
                flxTask { await viewModel.testLatency() }
            },
            CraftPrimaryButton(
                title: localeStore.ui("home.switch_hint_import_cta"),
                height: 26, horizontalPadding: 10, fontSize: 11.5, palette: p
            ) {
                viewModel.lastAddError = nil
                viewModel.isAddSheetPresented = true
            }
        ])
        .flxPad(flxEdge(12, 8))
        .craftBoxSurface(fill: p.cardSecondary, border: p.hairline, radius: 8, lineWidth: 0.5)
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

        let exitLabel = viewModel.homeExitDisplayName()
        var items: [AnyView] = [
            flxIcon("globe", 12, .regular, palette.textSecondary),
            flxText(exitLabel, 13, .medium, palette.textPrimary)
                .flxLineLimit(1, trunc: .tail)
        ]
        if let activeNode, !activeNode.isBuiltin {
            items.append(flxText("·", 12, .regular, palette.textTertiary))
            if viewModel.isTestingLatency {
                items.append(
                    flxText(localeStore.ui("action.testing"), 12, .medium, palette.textSecondary)
                        .flxLineLimit(1).flxFixed(horizontal: true, vertical: false)
                )
            } else {
                let lat = resolvedLatency(for: activeNode)
                items.append(
                    flxNumericText(
                        latencyText(for: lat, localeStore: localeStore),
                        12, .medium,
                        craftLatencyColor(for: lat, palette: palette)
                    )
                    .flxLineLimit(1).flxFixed(horizontal: true, vertical: false).ltrTechnicalField()
                )
            }
        }
        items.append(flxIcon("chevron.right", 9.5, .semibold, palette.textTertiary))

        return AnyView(_flxPlainBtn(
            flxHList(spacing: 6, items)
                .flxPad(.horizontal, 10).flxFrame(height: 30)
                .craftBg(isExitHovered ? palette.rowHoverFill : palette.cardSecondary, radius: 8)
                .flxShapeRR(8)
        ) {
            viewModel.selectPage(.connect)
        }
        .flxA11yLabel(exitLabel)
        .flxHelp(localeStore.ui("home.switch_node_help"))
        .flxHover { isExitHovered = $0 }
        .animation(.easeInOut(duration: 0.16), value: exitLabel))
    }

    private func resolvedLatency(for node: OutboundNode) -> NodeLatencyDisplay {
        let base = viewModel.latencyDisplay(for: node)
        if base == .untested, let fallbackRtt = viewModel.status?.lastRttMs, fallbackRtt > 0 {
            return .measured(fallbackRtt)
        }
        return base
    }
}
