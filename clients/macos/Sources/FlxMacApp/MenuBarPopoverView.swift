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
            ) { idx in Task { await viewModel.setMode(modes[idx]) } }
        ]
        if viewModel.quickSwitchNodes.isEmpty {
            parts.append(flxText(localeStore.ui("nodes.menubar_empty"), 12, .regular, palette.textSecondary).flxPad(flxEdge(4, 8)))
        } else {
            parts.append(flxVList(spacing: 2, viewModel.quickSwitchNodes.map { node in
                AnyView(MenuBarNodeRow(
                    node: node, isSelected: viewModel.status?.selectedOutbound == node.name,
                    latencyDisplay: viewModel.latencyDisplay(for: node), palette: palette, localeStore: localeStore,
                    onSelect: { flxTask { await viewModel.selectNode(node.name) } }
                ))
            }))
        }
        if viewModel.totalActiveAiGovernanceCount > 0 {
            parts.append(flxHList(spacing: 6, [
                CraftStatusDot(color: palette.statusAmber, size: 6),
                flxText(localeStore.ui("ai.banner"), 11.5, .medium, palette.statusAmber).flxLineLimit(1),
                flxSpacer(),
                _flxPlainBtn(flxText(localeStore.ui("ai.takeover"), 11.5, .medium, palette.accent)) {
                    flxTask { await viewModel.preemptAiLeases() }
                }
            ]).flxPad(flxEdge(8, 6)).craftBg(palette.statusAmber.opacity(0.08), radius: 8))
        }
        parts.append(flxDivider(palette.hairline))
        parts.append(flxHList(spacing: 4, [
            AnyView(MenuBarFooterButton(
                title: localeStore.ui(viewModel.isTestingLatency ? "action.testing" : "action.speed_test"),
                palette: palette, disabled: viewModel.userNodes.isEmpty || viewModel.isTestingLatency
            ) { flxTask { await viewModel.testLatency() } }).flxHelp(localeStore.ui("help.speed_test")),
            flxSpacer(),
            AnyView(MenuBarFooterButton(title: localeStore.ui("menubar.open_window"), palette: palette, emphasized: true, action: openMainWindow)),
            flxSpacer(),
            AnyView(MenuBarFooterButton(title: localeStore.ui("menubar.quit"), palette: palette) { NSApp.terminate(nil) })
        ]))

        return AnyView(
            flxVList(alignment: .leading, spacing: 12, parts)
                .flxPad(12).flxFrame(width: 288).flxFillBg(palette.popoverSurface)
                .environment(\.layoutDirection, layoutDir)
                .preferredColorScheme(themeController.preference.preferredColorScheme)
                .tint(palette.accent)
                .flxOnAppear {
                    flxTask {
                        await viewModel.refreshIfChanged()
                        if viewModel.isSysProxyEnabled { await viewModel.fetchTrafficStats() }
                    }
                }
        )
    }

    private func compactHeroCard(isConnected: Bool) -> AnyView {
        let dotColor = craftConnectionDotColor(phase: viewModel.connectionPhase, isSysProxyEnabled: viewModel.isSysProxyEnabled, palette: palette)
        var rows: [AnyView] = [
            flxHList(alignment: .center, spacing: 8, [
                CraftStatusDot(color: dotColor, size: 6),
                flxVList(alignment: .leading, spacing: 2, [
                    flxText(currentNodeTitle, 13.5, .semibold, palette.textPrimary).flxTrack(-0.2).flxLineLimit(1),
                    flxHList(spacing: 8, [
                        flxText("↑ \(TrafficFormatter.formatSpeed(viewModel.trafficStats.upBps))", 10.5, .regular, palette.textSecondary, .monospaced),
                        flxText("↓ \(TrafficFormatter.formatSpeed(viewModel.trafficStats.downBps))", 10.5, .regular, palette.textSecondary, .monospaced)
                    ]).ltrTechnicalField()
                ]),
                flxSpacer(4),
                CraftToggleSwitch(
                    isOn: viewModel.isSysProxyEnabled, activeColor: palette.accent, palette: palette, compact: true,
                    disabled: viewModel.isTogglingSysProxy || viewModel.connectionPhase == .offline
                ) { next in
                    viewModel.requestMasterSwitchFromUI(next)
                    if viewModel.permissionCenter.activePrePrompt != nil { openMainWindow() }
                }.flxHelp(localeStore.ui("help.master_switch"))
            ])
        ]
        if TrafficFormatter.hasLiveSparklineSignal(samples: viewModel.trafficHistory, isActive: isConnected) {
            rows.append(SpeedSparklineView(samples: viewModel.trafficHistory, isActive: isConnected, palette: palette).flxFrame(height: 24))
        }
        return flxVList(alignment: .leading, spacing: 8, rows).flxPad(flxEdge(12, 10)).craftElevatedCard(palette: palette, cornerRadius: 12)
    }

    private var currentNodeTitle: String {
        viewModel.isSysProxyEnabled ? viewModel.defaultExitDisplayName() : localeStore.ui("status.disconnected")
    }
}

private struct MenuBarNodeRow: View {
    let node: OutboundNode
    let isSelected: Bool
    let latencyDisplay: NodeLatencyDisplay
    let palette: FlxCraftPalette
    let localeStore: GlobalLocaleStore
    let onSelect: () -> Void
    @State private var isHovered: Bool = false

    var body: AnyView {
        _flxPlainBtn(
            flxHList(alignment: .center, spacing: 8, [
                SignalStrengthBars(display: latencyDisplay, palette: palette, compact: true).flxFrame(width: 12),
                flxText(NodeDisplayFormatter.humanizedNodeLabel(for: node, localeStore: localeStore), 12.5, isSelected ? .semibold : .regular, palette.textPrimary).flxLineLimit(1),
                flxSpacer(6),
                flxText(latencyText(for: latencyDisplay, localeStore: localeStore), 11.5, .regular, craftLatencyColor(for: latencyDisplay, palette: palette), .monospaced).ltrTechnicalField(),
                flxIcon("checkmark", 10, .semibold, palette.accent).flxOpacity(isSelected ? 1.0 : 0.0).flxFrame(width: 12)
            ])
            .flxPad(.horizontal, 8).flxFrame(height: 32)
            .craftBg(isSelected ? palette.rowSelectedFill : (isHovered ? palette.rowHoverFill : .clear), radius: 8)
            .flxShapeRR(8),
            action: onSelect
        ).flxHover { isHovered = $0 }
    }
}

private struct MenuBarFooterButton: View {
    let title: String
    let palette: FlxCraftPalette
    var emphasized: Bool = false
    var disabled: Bool = false
    let action: () -> Void
    @State private var isHovered: Bool = false

    var body: AnyView {
        _flxPlainBtn(
            flxText(title, 12, emphasized ? .medium : .regular, emphasized ? palette.textPrimary : (isHovered ? palette.textPrimary : palette.textSecondary))
                .flxPad(.horizontal, 6).flxFrame(height: 24)
                .craftBg(isHovered && !disabled ? palette.rowHoverFill : .clear, radius: 6)
                .flxOpacity(disabled ? 0.45 : 1.0),
            action: action
        ).flxDisabled(disabled).flxHover { isHovered = $0 }
    }
}
