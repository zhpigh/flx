// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Tier 1 Hero Control Card for `HomeOverviewView`:
/// - Global Connected / Not Connected status + master switch
/// - Clickable Default Exit pill (navigates directly to `Nodes`) + global `Rule | Global | Direct` switch
/// - Live upload/download throughput + honest `SpeedSparklineView`
struct HomeHeroControlCard: View {
    @ObservedObject var viewModel: AppViewModel
    let palette: FlxCraftPalette
    @ObservedObject var localeStore: GlobalLocaleStore

    @State private var isExitHovered: Bool = false
    @State private var isConcurrentExpanded: Bool = false

    private var currentMode: RoutingMode {
        viewModel.status?.mode ?? .rule
    }

    var body: AnyView {
        flxErase {
        let isConnected = viewModel.isProtectedActive
        let activeNode = viewModel.effectiveDefaultExitNode
        let dotColor = craftConnectionDotColor(
            phase: viewModel.connectionPhase,
            isSysProxyEnabled: viewModel.isSysProxyEnabled,
            palette: palette
        )

        FlxVStack(alignment: .leading, spacing: 13) {
            FlxHStack(alignment: .center, spacing: 8) {
                CraftStatusDot(color: dotColor, size: 7.5)

                flxText(globalConnectionHeadline, 21, .semibold, palette.textPrimary)
                    .flxTrack(-0.35)
                    .flxLineLimit(1)

                if viewModel.isModeOverriddenByNode {
                    CraftProtocolBadge(
                        label: localeStore.ui("inspector.override_active_pill"),
                        palette: palette
                    )
                }

                Spacer(minLength: 8)

                CraftToggleSwitch(
                    isOn: viewModel.isSysProxyEnabled,
                    activeColor: palette.accent,
                    palette: palette,
                    disabled: viewModel.isTogglingSysProxy || viewModel.connectionPhase == .offline
                ) { next in
                    Task { await viewModel.setMasterSwitch(next) }
                }
                .flxHelp(localeStore.ui("help.master_switch"))
            }

            FlxHStack(spacing: 10) {
                defaultExitButton(activeNode: activeNode)

                Spacer(minLength: 8)

                CraftSegmentedControl(
                    options: RoutingMode.uiModes,
                    selection: currentMode,
                    label: { localeStore.ui("mode.\($0.rawValue)") },
                    helpText: { localeStore.ui("help.mode_global.\($0.rawValue)") },
                    palette: palette
                ) { mode in
                    Task { await viewModel.setMode(mode) }
                }
            }

            Wave31NodeGroupViews.homeConcurrentCapsule(
                viewModel: viewModel,
                palette: palette,
                localeStore: localeStore,
                isExpanded: isConcurrentExpanded
            ) {
                withAnimation(.easeInOut(duration: 0.15)) {
                    isConcurrentExpanded.toggle()
                }
            }

            flxDivider(palette.hairline)

            FlxVStack(alignment: .leading, spacing: 8) {
                FlxHStack(alignment: .firstTextBaseline, spacing: 10) {
                    flxText(TrafficFormatter.formatSpeed(viewModel.trafficStats.downBps), 19, .semibold, isConnected ? palette.textPrimary : palette.textTertiary, .monospaced)
                        .flxTrack(-0.35)
                        .flxLineLimit(1)
                        .flxFixed(horizontal: true, vertical: false)
                        .ltrTechnicalField()

                    flxText("↑ \(TrafficFormatter.formatSpeed(viewModel.trafficStats.upBps))", 11.5, .medium, isConnected ? palette.neutralMeta : palette.textTertiary, .monospaced)
                        .flxLineLimit(1)
                        .flxFixed(horizontal: true, vertical: false)
                        .ltrTechnicalField()

                    Spacer(minLength: 6)

                    Text(
                        "↑ \(TrafficFormatter.formatBytes(viewModel.trafficStats.totalUpBytes)) · ↓ \(TrafficFormatter.formatBytes(viewModel.trafficStats.totalDownBytes))"
                    )
                    .flxSetFont(flxFont(11, .regular, .monospaced))
                    .flxFg(palette.textTertiary)
                    .flxLineLimit(1)
                    .ltrTechnicalField()
                }

                let hasLiveTraffic = TrafficFormatter.hasLiveSparklineSignal(
                    samples: viewModel.trafficHistory,
                    isActive: isConnected
                )
                if hasLiveTraffic {
                    SpeedSparklineView(
                        samples: viewModel.trafficHistory,
                        isActive: isConnected,
                        palette: palette
                    )
                    .flxFrame(height: 36)
                    .transition(.opacity)
                }
            }
            .animation(.easeInOut(duration: 0.18), value: TrafficFormatter.hasLiveSparklineSignal(samples: viewModel.trafficHistory, isActive: isConnected))
        }
        .flxPad(16)
        .flxClip()
        .craftElevatedCard(palette: palette, cornerRadius: 12)
    }
    }

    private func defaultExitButton(activeNode: OutboundNode?) -> some View {
        FlxBtn {
            if viewModel.userNodes.isEmpty {
                viewModel.lastAddError = nil
                viewModel.isAddSheetPresented = true
            } else {
                viewModel.selectPage(.connect)
            }
        } label: {
            FlxHStack(spacing: 6) {
                if viewModel.userNodes.isEmpty {
                    flxIcon("plus.circle", 11.5, .medium, palette.accent)
                    flxText(localeStore.ui("nodes.empty_cta"), 12, .medium, palette.textPrimary)
                        .flxLineLimit(1)
                } else {
                    flxText(localeStore.ui("connect.default_egress", params: ["node": defaultExitDisplayName]), 12, .medium, palette.textPrimary)
                        .flxLineLimit(1, trunc: .tail)

                    if let activeNode, !activeNode.isBuiltin {
                        Text("·").flxFg(palette.textTertiary)
                        flxText(activeNode.protocolShortBadge, 10.5, .medium, palette.textSecondary, .monospaced)
                            .flxLineLimit(1)
                            .flxFixed(horizontal: true, vertical: false)
                            .ltrTechnicalField()
                        Text("·").flxFg(palette.textTertiary)
                        let lat = viewModel.latencyDisplay(for: activeNode)
                        flxText(latencyText(for: lat, localeStore: localeStore), 11.5, .regular, craftLatencyColor(for: lat, palette: palette), .monospaced)
                            .flxLineLimit(1)
                            .flxFixed(horizontal: true, vertical: false)
                            .ltrTechnicalField()
                    }

                    flxIcon("chevron.right", 9.5, .semibold, palette.textTertiary)
                }
            }
            .flxPad(.horizontal, 10)
            .flxFrame(height: 28)
            .craftBoxSurface(fill: isExitHovered ? palette.rowHoverFill : palette.inputFill, border: palette.hairline, radius: 7, lineWidth: 0.5)
        }
        .flxHelp(localeStore.ui("home.switch_node_help"))
        .flxHover { isExitHovered = $0 }
    }

    private var globalConnectionHeadline: String {
        if viewModel.isProtectedActive {
            return localeStore.ui("status.connected")
        }
        switch viewModel.connectionPhase {
        case .offline: return localeStore.ui("status.offline")
        case .connecting, .reconnecting: return localeStore.ui("status.reconnecting")
        case .connected: return localeStore.ui("status.disconnected")
        }
    }

    private var defaultExitDisplayName: String {
        viewModel.defaultExitDisplayName()
    }
}
