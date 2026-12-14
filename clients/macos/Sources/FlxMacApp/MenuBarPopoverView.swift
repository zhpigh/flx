// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// Ultra-compact 288pt native macOS MenuBarExtra popover:
/// - Top row: status dot + current node + live ↑/↓ speed + master switch
/// - Middle: Smart/Global/Direct mode capsule + top 5 quick-switch nodes with colored latency
/// - Footer: Test Speed | Open Window | Quit (auto-restores system proxy)
/// - Zero theme dots, zero engineering jargon!
struct MenuBarPopoverView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore
    let openMainWindow: () -> Void

    var body: some View {
        let palette = themeController.palette
        let layoutDir: LayoutDirection = localeStore.direction == .rtl ? .rightToLeft : .leftToRight

        VStack(alignment: .leading, spacing: 11) {
            // Top row: status dot + current node + live speed + master switch
            HStack(spacing: 10) {
                Circle()
                    .fill(statusDotColor(palette))
                    .frame(width: 8, height: 8)

                VStack(alignment: .leading, spacing: 2) {
                    Text(currentNodeTitle)
                        .font(.system(size: 13.5, weight: .semibold))
                        .foregroundStyle(palette.textPrimary.swiftUIColor)
                        .lineLimit(1)

                    HStack(spacing: 8) {
                        Text("↑ \(TrafficFormatter.formatSpeed(viewModel.trafficStats.upBps))")
                        Text("↓ \(TrafficFormatter.formatSpeed(viewModel.trafficStats.downBps))")
                    }
                    .font(.system(size: 10.5, design: .monospaced))
                    .monospacedDigit()
                    .foregroundStyle(palette.textSecondary.swiftUIColor)
                    .ltrTechnicalField()
                }

                Spacer(minLength: 4)

                MacSwitchToggle(
                    isOn: viewModel.isSysProxyEnabled,
                    palette: palette,
                    compact: true,
                    isDisabled: viewModel.isTogglingSysProxy || viewModel.connectionPhase == .offline
                ) { next in
                    Task { await viewModel.setMasterSwitch(next) }
                }
            }

            // Mode segmented capsule: Smart | Global | Direct
            let modeTrackBg = palette.colorScheme == .dark
                ? palette.bgCanvas.swiftUIColor
                : palette.bgSubtle.swiftUIColor
            let selectedPillBg = palette.colorScheme == .dark
                ? palette.bgRaised.swiftUIColor
                : palette.bgElevated.swiftUIColor

            HStack(spacing: 2) {
                let currentMode = viewModel.status?.mode ?? .rule
                ForEach(RoutingMode.allCases) { mode in
                    let isSelected = mode == currentMode
                    Button {
                        Task { await viewModel.setMode(mode) }
                    } label: {
                        Text(localeStore.ui("mode.\(mode.rawValue)"))
                            .font(.system(size: 12, weight: isSelected ? .semibold : .regular))
                            .foregroundStyle(
                                isSelected
                                    ? palette.textPrimary.swiftUIColor
                                    : palette.textSecondary.swiftUIColor
                            )
                            .frame(maxWidth: .infinity)
                            .frame(height: 26)
                            .background(
                                RoundedRectangle(cornerRadius: 6)
                                    .fill(isSelected ? selectedPillBg : .clear)
                            )
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(2.5)
            .background(
                RoundedRectangle(cornerRadius: 8)
                    .fill(modeTrackBg)
            )
            .overlay(
                RoundedRectangle(cornerRadius: 8)
                    .strokeBorder(palette.borderHairline.swiftUIColor, lineWidth: 1)
            )

            // Quick-switch top 5 user nodes with colored ms latency
            if viewModel.quickSwitchNodes.isEmpty {
                Text(localeStore.ui("nodes.menubar_empty"))
                    .font(.system(size: 11.5))
                    .foregroundStyle(palette.textMuted.swiftUIColor)
                    .padding(.vertical, 6)
            } else {
                VStack(spacing: 2) {
                    ForEach(viewModel.quickSwitchNodes) { node in
                        quickNodeRow(node, palette: palette)
                    }
                }
            }

            // Silent AI strip (0 px when inactive)
            if viewModel.totalActiveAiGovernanceCount > 0 {
                HStack(spacing: 6) {
                    Circle()
                        .fill(palette.statusAmber.swiftUIColor)
                        .frame(width: 6, height: 6)
                    Text(localeStore.ui("ai.banner"))
                        .font(.system(size: 11, weight: .medium))
                        .foregroundStyle(palette.statusAmber.swiftUIColor)
                        .lineLimit(1)
                    Spacer()
                    Button(localeStore.ui("ai.takeover")) {
                        Task { await viewModel.preemptAiLeases() }
                    }
                    .buttonStyle(.plain)
                    .font(.system(size: 11, weight: .semibold))
                    .foregroundStyle(palette.statusAmber.swiftUIColor)
                }
                .padding(.horizontal, 8)
                .padding(.vertical, 5)
                .background(
                    RoundedRectangle(cornerRadius: 6)
                        .fill(palette.statusAmberSubtle.swiftUIColor)
                )
            }

            Rectangle()
                .fill(palette.borderHairline.swiftUIColor)
                .frame(height: 1)

            // Bottom footer: Test Speed | Open Window | Quit
            HStack {
                Button(localeStore.ui(viewModel.isTestingLatency ? "action.testing" : "action.speed_test")) {
                    Task { await viewModel.testLatency() }
                }
                .buttonStyle(.plain)
                .font(.system(size: 12, weight: .medium))
                .foregroundStyle(palette.textSecondary.swiftUIColor)
                .disabled(viewModel.userNodes.isEmpty || viewModel.isTestingLatency)

                Spacer()

                Button(localeStore.ui("menubar.open_window")) {
                    openMainWindow()
                }
                .buttonStyle(.plain)
                .font(.system(size: 12, weight: .medium))
                .foregroundStyle(palette.textPrimary.swiftUIColor)

                Spacer()

                Button(localeStore.ui("menubar.quit")) {
                    NSApp.terminate(nil)
                }
                .buttonStyle(.plain)
                .font(.system(size: 12))
                .foregroundStyle(palette.textSecondary.swiftUIColor)
            }
        }
        .padding(14)
        .frame(width: 288)
        .background(palette.bgElevated.swiftUIColor)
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

    private func quickNodeRow(_ node: OutboundNode, palette: FlxThemePalette) -> some View {
        let isSelected = viewModel.status?.selectedOutbound == node.name
        let display = viewModel.latencyDisplay(for: node)

        return Button {
            Task { await viewModel.selectNode(node.name) }
        } label: {
            HStack(spacing: 8) {
                Text(node.name)
                    .font(.system(size: 12.5, weight: isSelected ? .semibold : .regular))
                    .foregroundStyle(palette.textPrimary.swiftUIColor)
                    .lineLimit(1)

                Spacer(minLength: 6)

                Text(latencyText(for: display, localeStore: localeStore))
                    .font(.system(size: 11.5, weight: .medium, design: .monospaced))
                    .monospacedDigit()
                    .foregroundStyle(latencyColor(for: display, palette: palette))
                    .ltrTechnicalField()

                Image(systemName: "checkmark")
                    .font(.system(size: 11, weight: .semibold))
                    .foregroundStyle(palette.accent.swiftUIColor)
                    .opacity(isSelected ? 1.0 : 0.0)
                    .frame(width: 12)
            }
            .padding(.horizontal, 8)
            .frame(height: 30)
            .background(
                RoundedRectangle(cornerRadius: 6)
                    .fill(isSelected ? palette.accentSubtle.swiftUIColor : .clear)
            )
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }

    private var currentNodeTitle: String {
        guard viewModel.isSysProxyEnabled,
              let selected = viewModel.status?.selectedOutbound,
              !selected.isEmpty else {
            return localeStore.ui("status.disconnected")
        }
        return selected.lowercased() == "direct" ? localeStore.ui("mode.direct") : selected
    }

    private func statusDotColor(_ palette: FlxThemePalette) -> Color {
        switch viewModel.connectionPhase {
        case .connected:
            return viewModel.isSysProxyEnabled
                ? palette.statusSuccess.swiftUIColor
                : palette.textMuted.swiftUIColor.opacity(0.55)
        case .connecting, .reconnecting:
            return palette.statusAmber.swiftUIColor
        case .offline:
            return palette.statusDanger.swiftUIColor
        }
    }
}
