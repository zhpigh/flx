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
        let activeNode = viewModel.activeOutboundNode
        let dotColor = craftConnectionDotColor(
            phase: viewModel.connectionPhase,
            isSysProxyEnabled: viewModel.isSysProxyEnabled,
            palette: palette
        )

        VStack(alignment: .leading, spacing: 13) {
            HStack(alignment: .center, spacing: 8) {
                CraftStatusDot(color: dotColor, size: 7.5)

                Text(globalConnectionHeadline)
                    .font(.system(size: 21, weight: .semibold))
                    .tracking(-0.35)
                    .foregroundStyle(palette.textPrimary)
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
                    options: RoutingMode.allCases,
                    selection: currentMode,
                    label: { localeStore.ui("mode.\($0.rawValue)") },
                    helpText: { localeStore.ui("help.mode_global.\($0.rawValue)") },
                    palette: palette
                ) { mode in
                    Task { await viewModel.setMode(mode) }
                }
            }

            Rectangle()
                .fill(palette.hairline)
                .frame(height: 0.5)

            VStack(alignment: .leading, spacing: 8) {
                HStack(alignment: .firstTextBaseline, spacing: 10) {
                    Text(TrafficFormatter.formatSpeed(viewModel.trafficStats.downBps))
                        .font(.system(size: 19, weight: .semibold, design: .monospaced))
                        .tracking(-0.35)
                        .foregroundStyle(isConnected ? palette.textPrimary : palette.textTertiary)
                        .lineLimit(1)
                        .fixedSize(horizontal: true, vertical: false)
                        .ltrTechnicalField()

                    Text("↑ \(TrafficFormatter.formatSpeed(viewModel.trafficStats.upBps))")
                        .font(.system(size: 11.5, weight: .medium, design: .monospaced))
                        .foregroundStyle(isConnected ? palette.statusGreen : palette.textTertiary)
                        .lineLimit(1)
                        .fixedSize(horizontal: true, vertical: false)
                        .ltrTechnicalField()

                    Spacer(minLength: 6)

                    Text(
                        "↑ \(TrafficFormatter.formatBytes(viewModel.trafficStats.totalUpBytes)) · ↓ \(TrafficFormatter.formatBytes(viewModel.trafficStats.totalDownBytes))"
                    )
                    .font(.system(size: 11, design: .monospaced))
                    .foregroundStyle(palette.textTertiary)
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
                    Image(systemName: "plus.circle")
                        .font(.system(size: 11.5, weight: .medium))
                        .foregroundStyle(palette.accent)
                    Text(localeStore.ui("nodes.empty_cta"))
                        .font(.system(size: 12, weight: .medium))
                        .foregroundStyle(palette.textPrimary)
                        .lineLimit(1)
                } else {
                    Text(localeStore.ui("connect.default_egress", params: ["node": defaultExitDisplayName]))
                        .font(.system(size: 12, weight: .medium))
                        .foregroundStyle(palette.textPrimary)
                        .lineLimit(1)
                        .truncationMode(.tail)

                    if let activeNode, !activeNode.isBuiltin {
                        Text("·").foregroundStyle(palette.textTertiary)
                        Text(activeNode.protocolShortBadge)
                            .font(.system(size: 10.5, weight: .medium, design: .monospaced))
                            .foregroundStyle(palette.textSecondary)
                            .lineLimit(1)
                            .fixedSize(horizontal: true, vertical: false)
                            .ltrTechnicalField()
                        Text("·").foregroundStyle(palette.textTertiary)
                        let lat = viewModel.latencyDisplay(for: activeNode)
                        Text(latencyText(for: lat, localeStore: localeStore))
                            .font(.system(size: 11.5, design: .monospaced))
                            .foregroundStyle(craftLatencyColor(for: lat, palette: palette))
                            .lineLimit(1)
                            .fixedSize(horizontal: true, vertical: false)
                            .ltrTechnicalField()
                    }

                    Image(systemName: "chevron.right")
                        .font(.system(size: 9.5, weight: .semibold))
                        .foregroundStyle(palette.textTertiary)
                }
            }
            .padding(.horizontal, 10)
            .frame(height: 28)
            .background(
                isExitHovered ? palette.rowHoverFill : palette.inputFill,
                in: RoundedRectangle(cornerRadius: 7, style: .continuous)
            )
            .overlay {
                RoundedRectangle(cornerRadius: 7, style: .continuous)
                    .strokeBorder(palette.hairline, lineWidth: 0.5)
            }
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
        if let selected = viewModel.status?.selectedOutbound, !selected.isEmpty {
            return selected.lowercased() == "direct" ? localeStore.ui("mode.direct") : selected
        }
        return localeStore.ui("mode.direct")
    }
}
