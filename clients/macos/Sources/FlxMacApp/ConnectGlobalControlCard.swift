// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Top Global Control Card for `ConnectView` — strictly global connection status, default exit subtitle,
/// global `Test All` / `Refresh Subs` actions, and global `Rule | Global | Direct` mode selector.
struct ConnectGlobalControlCard: View {
    @ObservedObject var viewModel: AppViewModel
    let palette: FlxCraftPalette
    @ObservedObject var localeStore: GlobalLocaleStore
    let useCompactTwoRowActions: Bool
    let onModeSelected: (RoutingMode) -> Void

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

        VStack(alignment: .leading, spacing: 12) {
            HStack(alignment: .center, spacing: 8) {
                CraftStatusDot(color: dotColor, size: 7)

                Text(globalConnectionHeadline)
                    .font(.system(size: 20, weight: .semibold))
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

            // Subtitle row: Default Exit node · Protocol · Latency (and ↑ / ↓ speed inline or stacked when compact)
            if useCompactTwoRowActions {
                VStack(alignment: .leading, spacing: 4) {
                    defaultExitSubtitle(activeNode: activeNode)
                    liveSpeedReadout(isConnected: isConnected)
                }
            } else {
                HStack(spacing: 6) {
                    defaultExitSubtitle(activeNode: activeNode)
                    Spacer(minLength: 6)
                    liveSpeedReadout(isConnected: isConnected)
                }
            }

            Rectangle()
                .fill(palette.hairline)
                .frame(height: 0.5)

            if useCompactTwoRowActions {
                VStack(alignment: .leading, spacing: 8) {
                    HStack(spacing: 8) {
                        globalActionButtons
                        Spacer(minLength: 0)
                    }
                    modeSegmentedControl
                }
            } else {
                HStack(spacing: 8) {
                    globalActionButtons
                    Spacer(minLength: 8)
                    modeSegmentedControl
                }
            }
        }
        .padding(16)
        .clipped()
        .craftElevatedCard(palette: palette, cornerRadius: 12)
    }

    @ViewBuilder
    private func defaultExitSubtitle(activeNode: OutboundNode?) -> some View {
        HStack(spacing: 6) {
            Text(localeStore.ui("connect.default_egress", params: ["node": defaultExitDisplayName]))
                .font(.system(size: 12, weight: .medium))
                .foregroundStyle(palette.textSecondary)
                .lineLimit(1)
                .truncationMode(.tail)

            if let activeNode, !activeNode.isBuiltin {
                Text("·").foregroundStyle(palette.textTertiary)
                Text(activeNode.protocolShortBadge)
                    .font(.system(size: 11, weight: .medium, design: .monospaced))
                    .foregroundStyle(palette.textTertiary)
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
        }
    }

    private func liveSpeedReadout(isConnected: Bool) -> some View {
        Text(
            "↑ \(TrafficFormatter.formatSpeed(viewModel.trafficStats.upBps))  ↓ \(TrafficFormatter.formatSpeed(viewModel.trafficStats.downBps))"
        )
        .font(.system(size: 11.5, design: .monospaced))
        .foregroundStyle(isConnected ? palette.textSecondary : palette.textTertiary)
        .lineLimit(1)
        .fixedSize(horizontal: true, vertical: false)
        .ltrTechnicalField()
        .layoutPriority(1)
    }

    @ViewBuilder
    private var globalActionButtons: some View {
        CraftBorderedButton(
            title: localeStore.ui(viewModel.isTestingLatency ? "action.testing" : "action.test_all_speed"),
            systemImage: viewModel.isTestingLatency ? "hourglass" : "speedometer",
            palette: palette,
            disabled: viewModel.userNodes.isEmpty || viewModel.isTestingLatency
        ) {
            Task { await viewModel.testLatency() }
        }
        .help(localeStore.ui("help.speed_test"))

        CraftBorderedButton(
            title: localeStore.ui(viewModel.isRefreshingSubscriptions ? "action.refreshing_subs" : "action.refresh_subs"),
            systemImage: "arrow.triangle.2.circlepath",
            palette: palette,
            disabled: viewModel.isRefreshingSubscriptions || viewModel.connectionPhase == .offline
        ) {
            Task { await viewModel.refreshAllSubscriptions() }
        }
        .help(localeStore.ui("help.refresh_subs"))
    }

    private var modeSegmentedControl: some View {
        CraftSegmentedControl(
            options: RoutingMode.allCases,
            selection: currentMode,
            label: { localeStore.ui("mode.\($0.rawValue)") },
            helpText: { localeStore.ui("help.mode_global.\($0.rawValue)") },
            palette: palette
        ) { mode in
            onModeSelected(mode)
        }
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
