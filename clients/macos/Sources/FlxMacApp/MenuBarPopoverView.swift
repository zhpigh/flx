// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// Precision `288 pt` macOS `MenuBarExtra` popover.
struct MenuBarPopoverView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore
    let openMainWindow: () -> Void

    private var palette: FlxCraftPalette { FlxCraftPalette.resolve(themeController.resolvedTheme) }
    private var currentMode: RoutingMode { viewModel.status?.mode ?? .rule }

    var body: AnyView {
        let layoutDir: LayoutDirection = localeStore.direction == .rtl ? .rightToLeft : .leftToRight
        let isConnected = viewModel.isProtectedActive
        let modes = RoutingMode.uiModes
        let modeIdx = modes.firstIndex(of: currentMode) ?? 0

        var parts: [AnyView] = [
            compactHeroCard(isConnected: isConnected),
            flxSegmented(
                labels: modes.map { localeStore.ui("mode.\($0.rawValue)") },
                selected: modeIdx,
                helps: modes.map { localeStore.ui("help.mode.\($0.rawValue)") },
                palette: palette, compact: true, equalWidth: true
            ) { idx in flxTask { await viewModel.setMode(modes[idx]) } }
        ]
        if viewModel.quickSwitchNodes.isEmpty {
            parts.append(palette.u(localeStore, _Uk.nodes_menubar_empty, _fs(24, 0, 22)).flxPad(4, 8))
        } else {
            parts.append(flxVC(2, viewModel.quickSwitchNodes.map { node in
                AnyView(MenuBarNodeRow(
                    node: node, isSelected: viewModel.status?.selectedOutbound == node.name,
                    latencyDisplay: viewModel.latencyDisplay(for: node), palette: palette, localeStore: localeStore,
                    onSelect: { flxTask { await viewModel.selectNode(node.name) } }
                ))
            }))
        }
        if viewModel.totalActiveAiGovernanceCount > 0 {
            parts.append(flxH4(6, palette.dot(29), palette.u(localeStore, _Uk.ai_banner, _fs(23, 1, 29, 1)), flxSpacer(), _flxPlainTask(palette.u(localeStore, _Uk.ai_takeover, _fs(23, 1, 25))) { await viewModel.preemptAiLeases() }).flxPad(8, 6).craftBg(palette.statusAmber.opacity(0.08), radius: 8))
        }
        parts.append(palette.div())
        parts.append(flxH5(4, AnyView(MenuBarFooterButton(
                title: localeStore.ui(viewModel.isTestingLatency ? "action.testing" : "action.speed_test"),
                palette: palette, disabled: viewModel.userNodes.isEmpty || viewModel.isTestingLatency
            ) { flxTask { await viewModel.testLatency() } }).flxHelp(localeStore.ui(_Uk.help_speed_test)), flxSpacer(), AnyView(MenuBarFooterButton(title: localeStore.ui(_Uk.menubar_open_window), palette: palette, emphasized: true, action: openMainWindow)), flxSpacer(), AnyView(MenuBarFooterButton(title: localeStore.ui(_Uk.menubar_quit), palette: palette) { NSApp.terminate(nil) })))

        return AnyView(
            flxVL(12, parts)
                .flxPad(12).flxFrame(width: 288).flxFillBg(palette.popoverSurface)
                .environment(\.layoutDirection, layoutDir)
                .preferredColorScheme(themeController.preference.preferredColorScheme)
                .tint(palette.accent)
                .flxOnAppearTask {
                        await viewModel.refreshIfChanged()
                        if viewModel.isSysProxyEnabled { await viewModel.fetchTrafficStats() }
                    }
        )
    }

    private func compactHeroCard(isConnected: Bool) -> AnyView {
        let dotColor = craftConnectionDotColor(phase: viewModel.connectionPhase, isSysProxyEnabled: viewModel.isSysProxyEnabled, palette: palette)
        var rows: [AnyView] = [
            flxH4(8, CraftStatusDot(color: dotColor), flxV2(2, palette.t(currentNodeTitle, _fs(27, 2, 21)).flxTrack(-0.2).flxLineLimit(1), flxH2(8, palette.n("↑ \(TrafficFormatter.formatSpeed(viewModel.trafficStats.upBps))", _fs(21, 0, 22)), palette.n("↓ \(TrafficFormatter.formatSpeed(viewModel.trafficStats.downBps))", _fs(21, 0, 22))).ltrTechnicalField()), flxSpacer(4), CraftToggleSwitch(
                    isOn: viewModel.isSysProxyEnabled, activeColor: palette.accent, palette: palette, compact: true,
                    disabled: viewModel.isTogglingSysProxy || viewModel.connectionPhase == .offline
                ) { next in
                    viewModel.requestMasterSwitchFromUI(next)
                    if viewModel.permissionCenter.activePrePrompt != nil { openMainWindow() }
                }.flxHelp(localeStore.ui(_Uk.help_master_switch)))
        ]
        if TrafficFormatter.hasLiveSparklineSignal(samples: viewModel.trafficHistory, isActive: isConnected) {
            rows.append(SpeedSparklineView(samples: viewModel.trafficHistory, isActive: isConnected, palette: palette).flxFrame(height: 24))
        }
        return flxVL(8, rows).flxCard(palette, 12, 10)
    }

    private var currentNodeTitle: String {
        viewModel.isSysProxyEnabled ? viewModel.defaultExitDisplayName() : localeStore.ui(_Uk.status_disconnected)
    }
}

@MainActor @inline(never)
private func MenuBarNodeRow(
    node: OutboundNode,
    isSelected: Bool,
    latencyDisplay: NodeLatencyDisplay,
    palette: FlxCraftPalette,
    localeStore: GlobalLocaleStore,
    onSelect: @escaping () -> Void
) -> AnyView {
    let label = NodeDisplayFormatter.humanizedNodeLabel(for: node, localeStore: localeStore)
    let latStr = latencyText(for: latencyDisplay, localeStore: localeStore)
    let latCol = craftLatencyColor(for: latencyDisplay, palette: palette)
    return _flxHoverState { isHovered in
        _flxPlainBtn(
            flxH5(8, SignalStrengthBars(display: latencyDisplay, palette: palette, compact: true).flxFrame(width: 12), flxText(label, 12.5, isSelected ? .semibold : .regular, palette.textPrimary).flxLineLimit(1), flxSpacer(6), flxNumericText(latStr, 11.5, .regular, latCol).ltrTechnicalField(), palette.ic("checkmark", _fs(20, 2, 25)).flxOpacity(isSelected ? 1.0 : 0.0).flxFrame(width: 12))
            .flxPadH(8).flxFrame(height: 32)
            .craftBg(isSelected ? palette.rowSelectedFill : (isHovered ? palette.rowHoverFill : .clear), radius: 8)
            .flxShapeRR(8),
            action: onSelect
        )
    }
}

@MainActor @inline(never)
private func MenuBarFooterButton(
    title: String,
    palette: FlxCraftPalette,
    emphasized: Bool = false,
    disabled: Bool = false,
    action: @escaping () -> Void
) -> AnyView {
    _flxHoverState { isHovered in
        _flxPlainBtn(
            flxText(title, 12, emphasized ? .medium : .regular, emphasized ? palette.textPrimary : (isHovered ? palette.textPrimary : palette.textSecondary))
                .flxPadH(6).flxFrame(height: 24)
                .craftBg(isHovered && !disabled ? palette.rowHoverFill : .clear, radius: 6)
                .flxOpacity(disabled ? 0.45 : 1.0),
            action: action
        ).flxDisabled(disabled)
    }
}
