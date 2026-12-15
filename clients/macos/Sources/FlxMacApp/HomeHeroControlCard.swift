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

    private var currentMode: RoutingMode {
        viewModel.status?.mode ?? .rule
    }

    var body: some View {
        let isConnected = viewModel.isProtectedActive
        let activeNode = viewModel.effectiveDefaultExitNode
        let dotColor = craftConnectionDotColor(
            phase: viewModel.connectionPhase,
            isSysProxyEnabled: viewModel.isSysProxyEnabled,
            palette: palette
        )

        VStack(alignment: .leading, spacing: 13) {
            HStack(alignment: .center, spacing: 8) {
                CraftStatusDot(color: dotColor, size: 7.5)

                flxText(globalConnectionHeadline, 21, .semibold, palette.textPrimary)
                    .tracking(-0.35)
                    .lineLimit(1)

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
                .help(localeStore.ui("help.master_switch"))
            }

            HStack(spacing: 10) {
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

            flxDivider(palette.hairline)

            VStack(alignment: .leading, spacing: 8) {
                HStack(alignment: .firstTextBaseline, spacing: 10) {
                    flxText(TrafficFormatter.formatSpeed(viewModel.trafficStats.downBps), 19, .semibold, isConnected ? palette.textPrimary : palette.textTertiary, .monospaced)
                        .tracking(-0.35)
                        .lineLimit(1)
                        .fixedSize(horizontal: true, vertical: false)
                        .ltrTechnicalField()

                    flxText("↑ \(TrafficFormatter.formatSpeed(viewModel.trafficStats.upBps))", 11.5, .medium, isConnected ? palette.statusGreen : palette.textTertiary, .monospaced)
                        .lineLimit(1)
                        .fixedSize(horizontal: true, vertical: false)
                        .ltrTechnicalField()

                    Spacer(minLength: 6)

                    Text(
                        "↑ \(TrafficFormatter.formatBytes(viewModel.trafficStats.totalUpBytes)) · ↓ \(TrafficFormatter.formatBytes(viewModel.trafficStats.totalDownBytes))"
                    )
                    .font(flxFont(11, .regular, .monospaced))
                    .foregroundColor(palette.textTertiary)
                    .lineLimit(1)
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
                    .frame(height: 36)
                    .transition(.opacity)
                }
            }
            .animation(.easeInOut(duration: 0.18), value: TrafficFormatter.hasLiveSparklineSignal(samples: viewModel.trafficHistory, isActive: isConnected))
        }
        .padding(16)
        .clipped()
        .craftElevatedCard(palette: palette, cornerRadius: 12)
    }

    private func defaultExitButton(activeNode: OutboundNode?) -> some View {
        Button {
            if viewModel.userNodes.isEmpty {
                viewModel.lastAddError = nil
                viewModel.isAddSheetPresented = true
            } else {
                viewModel.selectPage(.connect)
            }
        } label: {
            HStack(spacing: 6) {
                if viewModel.userNodes.isEmpty {
                    flxIcon("plus.circle", 11.5, .medium, palette.accent)
                    flxText(localeStore.ui("nodes.empty_cta"), 12, .medium, palette.textPrimary)
                        .lineLimit(1)
                } else {
                    flxText(localeStore.ui("connect.default_egress", params: ["node": defaultExitDisplayName]), 12, .medium, palette.textPrimary)
                        .lineLimit(1)
                        .truncationMode(.tail)

                    if let activeNode, !activeNode.isBuiltin {
                        Text("·").foregroundColor(palette.textTertiary)
                        flxText(activeNode.protocolShortBadge, 10.5, .medium, palette.textSecondary, .monospaced)
                            .lineLimit(1)
                            .fixedSize(horizontal: true, vertical: false)
                            .ltrTechnicalField()
                        Text("·").foregroundColor(palette.textTertiary)
                        let lat = viewModel.latencyDisplay(for: activeNode)
                        flxText(latencyText(for: lat, localeStore: localeStore), 11.5, .regular, craftLatencyColor(for: lat, palette: palette), .monospaced)
                            .lineLimit(1)
                            .fixedSize(horizontal: true, vertical: false)
                            .ltrTechnicalField()
                    }

                    flxIcon("chevron.right", 9.5, .semibold, palette.textTertiary)
                }
            }
            .padding(.horizontal, 10)
            .frame(height: 28)
            .craftBoxSurface(fill: isExitHovered ? palette.rowHoverFill : palette.inputFill, border: palette.hairline, radius: 7, lineWidth: 0.5)
        }
        .buttonStyle(.plain)
        .help(localeStore.ui("home.switch_node_help"))
        .onHover { isExitHovered = $0 }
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
