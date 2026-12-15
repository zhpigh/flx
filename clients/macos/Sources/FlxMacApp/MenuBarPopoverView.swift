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

    var body: some View {
        let layoutDir: LayoutDirection = localeStore.direction == .rtl ? .rightToLeft : .leftToRight
        let isConnected = viewModel.isProtectedActive

        VStack(alignment: .leading, spacing: 12) {
            compactHeroCard(isConnected: isConnected)

            CraftSegmentedControl(
                options: RoutingMode.allCases,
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
                Text(localeStore.ui("nodes.menubar_empty"))
                    .font(.system(size: 12))
                    .foregroundStyle(palette.textSecondary)
                    .padding(.vertical, 8)
                    .padding(.horizontal, 4)
            } else {
                VStack(spacing: 2) {
                    ForEach(viewModel.quickSwitchNodes) { node in
                        MenuBarNodeRow(
                            node: node,
                            isSelected: viewModel.status?.selectedOutbound == node.name,
                            latencyDisplay: viewModel.latencyDisplay(for: node),
                            palette: palette,
                            localeStore: localeStore,
                            onSelect: { Task { await viewModel.selectNode(node.name) } }
                        )
                    }
                }
            }

            if viewModel.totalActiveAiGovernanceCount > 0 {
                HStack(spacing: 6) {
                    CraftStatusDot(color: palette.statusAmber, size: 6)
                    Text(localeStore.ui("ai.banner"))
                        .font(.system(size: 11.5, weight: .medium))
                        .foregroundStyle(palette.statusAmber)
                        .lineLimit(1)
                    Spacer()
                    Button(localeStore.ui("ai.takeover")) {
                        Task { await viewModel.preemptAiLeases() }
                    }
                    .buttonStyle(.plain)
                    .font(.system(size: 11.5, weight: .medium))
                    .foregroundStyle(palette.accent)
                }
                .padding(.horizontal, 8)
                .padding(.vertical, 6)
                .background(palette.statusAmber.opacity(0.08), in: RoundedRectangle(cornerRadius: 8, style: .continuous))
            }

            Rectangle()
                .fill(palette.hairline)
                .frame(height: 0.5)

            HStack {
                MenuBarFooterButton(
                    title: localeStore.ui(viewModel.isTestingLatency ? "action.testing" : "action.speed_test"),
                    palette: palette,
                    disabled: viewModel.userNodes.isEmpty || viewModel.isTestingLatency
                ) {
                    Task { await viewModel.testLatency() }
                }
                .help(localeStore.ui("help.speed_test"))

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
        .padding(12)
        .frame(width: 288)
        .background(palette.popoverSurface)
        .environment(\.layoutDirection, layoutDir)
        .preferredColorScheme(themeController.preference.preferredColorScheme)
        .onAppear {
            Task {
                await viewModel.refreshIfChanged()
                if viewModel.isSysProxyEnabled {
                    await viewModel.fetchTrafficStats()
                }
            }
        }
    }

    private func compactHeroCard(isConnected: Bool) -> some View {
        let dotColor = craftConnectionDotColor(
            phase: viewModel.connectionPhase,
            isSysProxyEnabled: viewModel.isSysProxyEnabled,
            palette: palette
        )

        return VStack(alignment: .leading, spacing: 8) {
            HStack(alignment: .center, spacing: 8) {
                CraftStatusDot(color: dotColor, size: 6)

                VStack(alignment: .leading, spacing: 2) {
                    Text(currentNodeTitle)
                        .font(.system(size: 13.5, weight: .semibold))
                        .tracking(-0.2)
                        .foregroundStyle(palette.textPrimary)
                        .lineLimit(1)

                    HStack(spacing: 8) {
                        Text("↑ \(TrafficFormatter.formatSpeed(viewModel.trafficStats.upBps))")
                        Text("↓ \(TrafficFormatter.formatSpeed(viewModel.trafficStats.downBps))")
                    }
                    .font(.system(size: 10.5, design: .monospaced))
                    .foregroundStyle(palette.textSecondary)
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
                    Task { await viewModel.setMasterSwitch(next) }
                }
                .help(localeStore.ui("help.master_switch"))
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
                .frame(height: 24)
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 10)
        .craftElevatedCard(palette: palette, cornerRadius: 12)
    }

    private var currentNodeTitle: String {
        guard viewModel.isSysProxyEnabled,
              let selected = viewModel.status?.selectedOutbound,
              !selected.isEmpty else {
            return localeStore.ui("status.disconnected")
        }
        return selected.lowercased() == "direct" ? localeStore.ui("mode.direct") : selected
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

    var body: some View {
        Button(action: onSelect) {
            HStack(alignment: .center, spacing: 8) {
                SignalStrengthBars(display: latencyDisplay, palette: palette, compact: true)
                    .frame(width: 12)

                Text(node.name)
                    .font(.system(size: 12.5, weight: isSelected ? .semibold : .regular))
                    .foregroundStyle(palette.textPrimary)
                    .lineLimit(1)

                Spacer(minLength: 6)

                Text(latencyText(for: latencyDisplay, localeStore: localeStore))
                    .font(.system(size: 11.5, design: .monospaced))
                    .foregroundStyle(craftLatencyColor(for: latencyDisplay, palette: palette))
                    .ltrTechnicalField()

                Image(systemName: "checkmark")
                    .font(.system(size: 10, weight: .semibold))
                    .foregroundStyle(palette.accent)
                    .opacity(isSelected ? 1.0 : 0.0)
                    .frame(width: 12)
            }
            .padding(.horizontal, 8)
            .frame(height: 32)
            .background {
                if isSelected {
                    RoundedRectangle(cornerRadius: 8, style: .continuous)
                        .fill(palette.rowSelectedFill)
                } else if isHovered {
                    RoundedRectangle(cornerRadius: 8, style: .continuous)
                        .fill(palette.rowHoverFill)
                }
            }
            .contentShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
        }
        .buttonStyle(.plain)
        .onHover { isHovered = $0 }
    }
}

private struct MenuBarFooterButton: View {
    let title: String
    let palette: FlxCraftPalette
    var emphasized: Bool = false
    var disabled: Bool = false
    let action: () -> Void

    @State private var isHovered: Bool = false

    var body: some View {
        Button(action: action) {
            Text(title)
                .font(.system(size: 12, weight: emphasized ? .medium : .regular))
                .foregroundStyle(
                    emphasized
                        ? palette.textPrimary
                        : (isHovered ? palette.textPrimary : palette.textSecondary)
                )
                .padding(.horizontal, 6)
                .frame(height: 24)
                .background(
                    isHovered && !disabled ? palette.rowHoverFill : .clear,
                    in: RoundedRectangle(cornerRadius: 6, style: .continuous)
                )
                .opacity(disabled ? 0.45 : 1.0)
        }
        .buttonStyle(.plain)
        .disabled(disabled)
        .onHover { isHovered = $0 }
    }
}
