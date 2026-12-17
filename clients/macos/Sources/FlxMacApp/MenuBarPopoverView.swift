// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// Precision `288 pt` macOS `MenuBarExtra` popover matching Magpie/mgo craft:
/// - Compact top card with status dot, live speed, `1.5 pt` emerald curve & switch
/// - Segmented Routing Mode (`Rule | Global | Direct`) with native `.help` tooltips
/// - Top 5 quick-switch nodes with 3-bar signal strength + colored `ms`
/// - Clean footer (`Test Speed · Open Window · Quit`)
struct MenuBarPopoverView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore
    let openMainWindow: () -> Void

    private var palette: FlxCraftPalette {
        FlxCraftPalette.resolve(themeController.resolvedTheme)
    }

    private var currentMode: RoutingMode {
        viewModel.status?.mode ?? .rule
    }

    var body: AnyView {
        flxErase {
        let layoutDir: LayoutDirection = localeStore.direction == .rtl ? .rightToLeft : .leftToRight
        let isConnected = viewModel.isProtectedActive

        FlxVStack(alignment: .leading, spacing: 12) {
            compactHeroCard(isConnected: isConnected)

            CraftSegmentedControl(
                options: RoutingMode.uiModes,
                selection: currentMode,
                label: { localeStore.ui("mode.\($0.rawValue)") },
                helpText: { localeStore.ui("help.mode.\($0.rawValue)") },
                palette: palette,
                compact: true,
                equalWidth: true
            ) { mode in
                Task { await viewModel.setMode(mode) }
            }

            if viewModel.quickSwitchNodes.isEmpty {
                flxText(localeStore.ui("nodes.menubar_empty"), 12, .regular, palette.textSecondary)
                    .flxPad(flxEdge(4, 8))
            } else {
                flxVList(spacing: 2, viewModel.quickSwitchNodes.map { node in
                    AnyView(MenuBarNodeRow(
                        node: node,
                        isSelected: viewModel.status?.selectedOutbound == node.name,
                        latencyDisplay: viewModel.latencyDisplay(for: node),
                        palette: palette,
                        localeStore: localeStore,
                        onSelect: { Task { await viewModel.selectNode(node.name) } }
                    ))
                })
            }

            if viewModel.totalActiveAiGovernanceCount > 0 {
                FlxHStack(spacing: 6) {
                    CraftStatusDot(color: palette.statusAmber, size: 6)
                    flxText(localeStore.ui("ai.banner"), 11.5, .medium, palette.statusAmber)
                        .flxLineLimit(1)
                    Spacer()
                    Button(localeStore.ui("ai.takeover")) {
                        Task { await viewModel.preemptAiLeases() }
                    }
                    .flxPlainStyle()
                    .flxSetFont(flxFont(11.5, .medium))
                    .flxFg(palette.accent)
                }
                .flxPad(flxEdge(8, 6))
                .craftBg(palette.statusAmber.opacity(0.08), radius: 8)
            }

            flxDivider(palette.hairline)

            FlxHStack {
                MenuBarFooterButton(
                    title: localeStore.ui(viewModel.isTestingLatency ? "action.testing" : "action.speed_test"),
                    palette: palette,
                    disabled: viewModel.userNodes.isEmpty || viewModel.isTestingLatency
                ) {
                    Task { await viewModel.testLatency() }
                }
                .flxHelp(localeStore.ui("help.speed_test"))

                Spacer()

                MenuBarFooterButton(
                    title: localeStore.ui("menubar.open_window"),
                    palette: palette,
                    emphasized: true,
                    action: openMainWindow
                )

                Spacer()

                MenuBarFooterButton(
                    title: localeStore.ui("menubar.quit"),
                    palette: palette
                ) {
                    NSApp.terminate(nil)
                }
            }
        }
        .flxPad(12)
        .flxFrame(width: 288)
        .flxFillBg(palette.popoverSurface)
        .environment(\.layoutDirection, layoutDir)
        .preferredColorScheme(themeController.preference.preferredColorScheme)
        .tint(palette.accent)
        .flxOnAppear {
            Task {
                await viewModel.refreshIfChanged()
                if viewModel.isSysProxyEnabled {
                    await viewModel.fetchTrafficStats()
                }
            }
        }
    }
    }

    private func compactHeroCard(isConnected: Bool) -> AnyView {
        let dotColor = craftConnectionDotColor(
            phase: viewModel.connectionPhase,
            isSysProxyEnabled: viewModel.isSysProxyEnabled,
            palette: palette
        )

        return FlxVStack(alignment: .leading, spacing: 8) {
            FlxHStack(alignment: .center, spacing: 8) {
                CraftStatusDot(color: dotColor, size: 6)

                FlxVStack(alignment: .leading, spacing: 2) {
                    flxText(currentNodeTitle, 13.5, .semibold, palette.textPrimary)
                        .flxTrack(-0.2)
                        .flxLineLimit(1)

                    FlxHStack(spacing: 8) {
                        Text("↑ \(TrafficFormatter.formatSpeed(viewModel.trafficStats.upBps))")
                        Text("↓ \(TrafficFormatter.formatSpeed(viewModel.trafficStats.downBps))")
                    }
                    .flxSetFont(flxFont(10.5, .regular, .monospaced))
                    .flxFg(palette.textSecondary)
                    .ltrTechnicalField()
                }

                Spacer(minLength: 4)

                CraftToggleSwitch(
                    isOn: viewModel.isSysProxyEnabled,
                    activeColor: palette.accent,
                    palette: palette,
                    compact: true,
                    disabled: viewModel.isTogglingSysProxy || viewModel.connectionPhase == .offline
                ) { next in
                    viewModel.requestMasterSwitchFromUI(next)
                    if viewModel.permissionCenter.activePrePrompt != nil {
                        openMainWindow()
                    }
                }
                .flxHelp(localeStore.ui("help.master_switch"))
            }

            if TrafficFormatter.hasLiveSparklineSignal(
                samples: viewModel.trafficHistory,
                isActive: isConnected
            ) {
                SpeedSparklineView(
                    samples: viewModel.trafficHistory,
                    isActive: isConnected,
                    palette: palette
                )
                .flxFrame(height: 24)
            }
        }
        .flxPad(flxEdge(12, 10))
        .craftElevatedCard(palette: palette, cornerRadius: 12)
    }

    private var currentNodeTitle: String {
        guard viewModel.isSysProxyEnabled else {
            return localeStore.ui("status.disconnected")
        }
        return viewModel.defaultExitDisplayName()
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
        FlxBtn(action: onSelect) {
            FlxHStack(alignment: .center, spacing: 8) {
                SignalStrengthBars(display: latencyDisplay, palette: palette, compact: true)
                    .flxFrame(width: 12)

                flxText(node.name, 12.5, isSelected ? .semibold : .regular, palette.textPrimary)
                    .flxLineLimit(1)

                Spacer(minLength: 6)

                flxText(latencyText(for: latencyDisplay, localeStore: localeStore), 11.5, .regular, craftLatencyColor(for: latencyDisplay, palette: palette), .monospaced)
                    .ltrTechnicalField()

                flxIcon("checkmark", 10, .semibold, palette.accent)
                    .flxOpacity(isSelected ? 1.0 : 0.0)
                    .flxFrame(width: 12)
            }
            .flxPad(.horizontal, 8)
            .flxFrame(height: 32)
            .craftBg(isSelected ? palette.rowSelectedFill : (isHovered ? palette.rowHoverFill : .clear), radius: 8)
            .flxShapeRR(8)
        }
        .flxHover { isHovered = $0 }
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
        FlxBtn(action: action) {
            Text(title)
                .flxSetFont(flxFont(12, emphasized ? .medium : .regular))
                .flxFg(
                    emphasized
                        ? palette.textPrimary
                        : (isHovered ? palette.textPrimary : palette.textSecondary)
                )
                .flxPad(.horizontal, 6)
                .flxFrame(height: 24)
                .craftBg(isHovered && !disabled ? palette.rowHoverFill : .clear, radius: 6)
                .flxOpacity(disabled ? 0.45 : 1.0)
        }
        .flxDisabled(disabled)
        .flxHover { isHovered = $0 }
    }
}
