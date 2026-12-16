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

    var body: AnyView {
        flxErase {
        let isConnected = viewModel.isProtectedActive
        let activeNode = viewModel.effectiveDefaultExitNode
        let dotColor = craftConnectionDotColor(
            phase: viewModel.connectionPhase,
            isSysProxyEnabled: viewModel.isSysProxyEnabled,
            palette: palette
        )

        FlxVStack(alignment: .leading, spacing: 12) {
            FlxHStack(alignment: .center, spacing: 8) {
                CraftStatusDot(color: dotColor, size: 7)

                flxText(globalConnectionHeadline, 20, .semibold, palette.textPrimary)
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

            // Subtitle row: Default Exit node · Protocol · Latency (and ↑ / ↓ speed inline or stacked when compact)
            if useCompactTwoRowActions {
                FlxVStack(alignment: .leading, spacing: 4) {
                    defaultExitSubtitle(activeNode: activeNode)
                    liveSpeedReadout(isConnected: isConnected)
                }
            } else {
                FlxHStack(spacing: 6) {
                    defaultExitSubtitle(activeNode: activeNode)
                    Spacer(minLength: 6)
                    liveSpeedReadout(isConnected: isConnected)
                }
            }

            flxDivider(palette.hairline)

            if useCompactTwoRowActions {
                FlxVStack(alignment: .leading, spacing: 8) {
                    FlxHStack(spacing: 8) {
                        globalActionButtons
                        Spacer(minLength: 0)
                    }
                    modeSegmentedControl
                }
            } else {
                FlxHStack(spacing: 8) {
                    globalActionButtons
                    Spacer(minLength: 8)
                    modeSegmentedControl
                }
            }
        }
        .flxPad(16)
        .flxClip()
        .craftElevatedCard(palette: palette, cornerRadius: 12)
    }
    }

    private func defaultExitSubtitle(activeNode: OutboundNode?) -> AnyView {
        FlxHStack(spacing: 6) {
            flxText(localeStore.ui("connect.default_egress", params: ["node": defaultExitDisplayName]), 12, .medium, palette.textSecondary)
                .flxLineLimit(1, trunc: .tail)

            if let activeNode, !activeNode.isBuiltin {
                Text("·").flxFg(palette.textTertiary)
                flxText(activeNode.protocolShortBadge, 11, .medium, palette.textTertiary, .monospaced)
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
        }
    }

    private func liveSpeedReadout(isConnected: Bool) -> AnyView {
        AnyView(Text(
            "↑ \(TrafficFormatter.formatSpeed(viewModel.trafficStats.upBps))  ↓ \(TrafficFormatter.formatSpeed(viewModel.trafficStats.downBps))"
        )
        .flxSetFont(flxFont(11.5, .regular, .monospaced))
        .flxFg(isConnected ? palette.textSecondary : palette.textTertiary)
        .flxLineLimit(1)
        .flxFixed(horizontal: true, vertical: false)
        .ltrTechnicalField()
        .layoutPriority(1))
    }

    private var globalActionButtons: AnyView {
        FlxHStack(spacing: 8) {
            CraftBorderedButton(
                title: localeStore.ui(viewModel.isTestingLatency ? "action.testing" : "action.test_all_speed"),
                systemImage: viewModel.isTestingLatency ? "hourglass" : "speedometer",
                palette: palette,
                disabled: viewModel.userNodes.isEmpty || viewModel.isTestingLatency
            ) {
                Task { await viewModel.testLatency() }
            }
            .flxHelp(localeStore.ui("help.speed_test"))

            CraftBorderedButton(
                title: localeStore.ui(viewModel.isRefreshingSubscriptions ? "action.refreshing_subs" : "action.refresh_subs"),
                systemImage: "arrow.triangle.2.circlepath",
                palette: palette,
                disabled: viewModel.isRefreshingSubscriptions || viewModel.connectionPhase == .offline
            ) {
                Task { await viewModel.refreshAllSubscriptions() }
            }
            .flxHelp(localeStore.ui("help.refresh_subs"))
        }
    }

    private var modeSegmentedControl: AnyView {
        AnyView(CraftSegmentedControl(
            options: RoutingMode.uiModes,
            selection: currentMode,
            label: { localeStore.ui("mode.\($0.rawValue)") },
            helpText: { localeStore.ui("help.mode_global.\($0.rawValue)") },
            palette: palette
        ) { mode in
            onModeSelected(mode)
        })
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
