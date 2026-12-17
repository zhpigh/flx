// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Top Global Control Card for `ConnectView` — strictly global connection status, default exit subtitle,
/// global `Test All` / `Refresh Subs` actions, and global `Rule | Global | Direct` mode selector.
@MainActor @inline(never)
func ConnectGlobalControlCard(
    viewModel: AppViewModel,
    palette: FlxCraftPalette,
    localeStore: GlobalLocaleStore,
    useCompactTwoRowActions: Bool,
    onModeSelected: @escaping (RoutingMode) -> Void
) -> AnyView {
    let currentMode = viewModel.status?.mode ?? .rule
    let isConnected = viewModel.isProtectedActive
    let activeNode = viewModel.effectiveDefaultExitNode
    let dotColor = craftConnectionDotColor(phase: viewModel.connectionPhase, isSysProxyEnabled: viewModel.isSysProxyEnabled, palette: palette)
    let headline: String = {
        if isConnected { return localeStore.ui("status.connected") }
        switch viewModel.connectionPhase {
        case .offline: return localeStore.ui("status.offline")
        case .connecting, .reconnecting: return localeStore.ui("status.reconnecting")
        case .connected: return localeStore.ui("status.disconnected")
        }
    }()

    let defaultExitRow = FlxHStack(spacing: 6) {
        flxText(localeStore.ui("connect.default_egress", params: ["node": viewModel.defaultExitDisplayName()]), 12, .medium, palette.textSecondary)
            .flxLineLimit(1, trunc: .tail)
        if let activeNode, !activeNode.isBuiltin {
            Text("·").flxFg(palette.textTertiary)
            flxText(activeNode.protocolShortBadge, 11, .regular, palette.textTertiary.opacity(palette.isDark ? 0.72 : 0.76), .monospaced)
                .flxLineLimit(1).flxFixed(horizontal: true, vertical: false).ltrTechnicalField()
            Text("·").flxFg(palette.textTertiary)
            let lat = viewModel.latencyDisplay(for: activeNode)
            flxText(latencyText(for: lat, localeStore: localeStore), 11.5, .regular, craftLatencyColor(for: lat, palette: palette), .monospaced)
                .flxLineLimit(1).flxFixed(horizontal: true, vertical: false).ltrTechnicalField()
        }
    }

    let speedRow = AnyView(Text("↑ \(TrafficFormatter.formatSpeed(viewModel.trafficStats.upBps))  ↓ \(TrafficFormatter.formatSpeed(viewModel.trafficStats.downBps))")
        .flxSetFont(flxFont(11.5, .regular, .monospaced))
        .flxFg(isConnected ? palette.textSecondary : palette.textTertiary)
        .flxLineLimit(1).flxFixed(horizontal: true, vertical: false).ltrTechnicalField().layoutPriority(1))

    let actionButtons = FlxHStack(spacing: 8) {
        CraftBorderedButton(
            title: localeStore.ui(viewModel.isTestingLatency ? "action.testing" : "action.test_all_speed"),
            systemImage: viewModel.isTestingLatency ? "hourglass" : "speedometer",
            palette: palette,
            disabled: viewModel.userNodes.isEmpty || viewModel.isTestingLatency
        ) { Task { await viewModel.testLatency() } }
        .flxHelp(localeStore.ui("help.speed_test"))

        CraftBorderedButton(
            title: localeStore.ui(viewModel.isRefreshingSubscriptions ? "action.refreshing_subs" : "action.refresh_subs"),
            systemImage: "arrow.triangle.2.circlepath",
            palette: palette,
            disabled: viewModel.isRefreshingSubscriptions || viewModel.connectionPhase == .offline
        ) { Task { await viewModel.refreshAllSubscriptions() } }
        .flxHelp(localeStore.ui("help.refresh_subs"))
    }

    let modeControl = CraftSegmentedControl(
        options: RoutingMode.uiModes,
        selection: currentMode,
        label: { localeStore.ui("mode.\($0.rawValue)") },
        helpText: { localeStore.ui("help.mode_global.\($0.rawValue)") },
        palette: palette,
        onSelect: onModeSelected
    )

    return FlxVStack(alignment: .leading, spacing: 12) {
        FlxHStack(alignment: .center, spacing: 8) {
            CraftStatusDot(color: dotColor, size: 7)
            flxText(headline, 20, .semibold, palette.textPrimary).flxTrack(-0.35).flxLineLimit(1)
            if viewModel.isModeOverriddenByNode {
                CraftProtocolBadge(label: localeStore.ui("inspector.override_active_pill"), palette: palette)
            }
            Spacer(minLength: 8)
            CraftToggleSwitch(
                isOn: viewModel.isSysProxyEnabled,
                activeColor: palette.accent,
                palette: palette,
                disabled: viewModel.isTogglingSysProxy || viewModel.connectionPhase == .offline
            ) { next in Task { await viewModel.setMasterSwitch(next) } }
            .flxHelp(localeStore.ui("help.master_switch"))
        }
        FlxVStack(alignment: .leading, spacing: 5) {
            defaultExitRow
            speedRow
        }
        flxDivider(palette.hairline)
        if useCompactTwoRowActions {
            FlxVStack(alignment: .leading, spacing: 8) {
                FlxHStack(spacing: 8) { actionButtons; Spacer(minLength: 0) }
                modeControl
            }
        } else {
            FlxHStack(spacing: 8) { actionButtons; Spacer(minLength: 8); modeControl }
        }
    }
    .flxPad(16)
    .flxClip()
    .craftElevatedCard(palette: palette, cornerRadius: 12)
}
