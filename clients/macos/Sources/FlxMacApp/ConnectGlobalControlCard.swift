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
    let headline = isConnected ? localeStore.ui("status.connected")
        : (viewModel.connectionPhase == .offline ? localeStore.ui("status.offline")
            : (viewModel.connectionPhase == .connected ? localeStore.ui("status.disconnected") : localeStore.ui("status.reconnecting")))

    var exitItems: [AnyView] = [
        flxText(localeStore.ui("connect.default_egress", params: ["node": viewModel.defaultExitDisplayName()]), 12, .medium, palette.textSecondary).flxLineLimit(1, trunc: .tail)
    ]
    if let activeNode, !activeNode.isBuiltin {
        let lat = viewModel.latencyDisplay(for: activeNode)
        exitItems.append(flxText("·", 12, .regular, palette.textTertiary))
        exitItems.append(flxText(activeNode.protocolShortBadge, 11, .regular, palette.textTertiary.opacity(palette.isDark ? 0.72 : 0.76), .monospaced).flxLineLimit(1).flxFixed(horizontal: true, vertical: false).ltrTechnicalField())
        exitItems.append(flxText("·", 12, .regular, palette.textTertiary))
        exitItems.append(flxText(latencyText(for: lat, localeStore: localeStore), 11.5, .regular, craftLatencyColor(for: lat, palette: palette), .monospaced).flxLineLimit(1).flxFixed(horizontal: true, vertical: false).ltrTechnicalField())
    }
    let speedRow = AnyView(flxText("↑ \(TrafficFormatter.formatSpeed(viewModel.trafficStats.upBps))  ↓ \(TrafficFormatter.formatSpeed(viewModel.trafficStats.downBps))", 11.5, .regular, isConnected ? palette.textSecondary : palette.textTertiary, .monospaced)
        .flxLineLimit(1).flxFixed(horizontal: true, vertical: false).ltrTechnicalField().layoutPriority(1))
    let actionButtons = flxHList(spacing: 8, [
        CraftBorderedButton(title: localeStore.ui(viewModel.isTestingLatency ? "action.testing" : "action.test_all_speed"), systemImage: viewModel.isTestingLatency ? "hourglass" : "speedometer", palette: palette, disabled: viewModel.userNodes.isEmpty || viewModel.isTestingLatency) {
            flxTask { await viewModel.testLatency() }
        }.flxHelp(localeStore.ui("help.speed_test")),
        CraftBorderedButton(title: localeStore.ui(viewModel.isRefreshingSubscriptions ? "action.refreshing_subs" : "action.refresh_subs"), systemImage: "arrow.triangle.2.circlepath", palette: palette, disabled: viewModel.isRefreshingSubscriptions || viewModel.connectionPhase == .offline) {
            flxTask { await viewModel.refreshAllSubscriptions() }
        }.flxHelp(localeStore.ui("help.refresh_subs"))
    ])
    let modes = RoutingMode.uiModes
    let modeControl = flxSegmented(labels: modes.map { localeStore.ui("mode.\($0.rawValue)") }, selected: modes.firstIndex(of: currentMode) ?? 0, helps: modes.map { localeStore.ui("help.mode_global.\($0.rawValue)") }, palette: palette) { onModeSelected(modes[$0]) }

    var headerItems: [AnyView] = [
        CraftStatusDot(color: dotColor, size: 7),
        flxText(headline, 20, .semibold, palette.textPrimary).flxTrack(-0.35).flxLineLimit(1)
    ]
    if viewModel.isModeOverriddenByNode { headerItems.append(CraftProtocolBadge(label: localeStore.ui("inspector.override_active_pill"), palette: palette)) }
    headerItems.append(flxSpacer(8))
    headerItems.append(CraftToggleSwitch(isOn: viewModel.isSysProxyEnabled, activeColor: palette.accent, palette: palette, disabled: viewModel.isTogglingSysProxy || viewModel.connectionPhase == .offline) { next in
        flxTask { await viewModel.setMasterSwitch(next) }
    }.flxHelp(localeStore.ui("help.master_switch")))

    let bottomBar: AnyView = useCompactTwoRowActions
        ? flxVList(alignment: .leading, spacing: 8, [flxHList(spacing: 8, [actionButtons, flxSpacer(0)]), modeControl])
        : flxHList(spacing: 8, [actionButtons, flxSpacer(8), modeControl])

    return flxVList(alignment: .leading, spacing: 12, [
        flxHList(alignment: .center, spacing: 8, headerItems),
        flxVList(alignment: .leading, spacing: 5, [flxHList(spacing: 6, exitItems), speedRow]),
        flxDivider(palette.hairline),
        bottomBar
    ]).flxPad(16).flxClip().craftElevatedCard(palette: palette, cornerRadius: 12)
}
