// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// Pure Apple-native 280pt macOS `MenuBarExtra` popover:
/// - Top row: status dot + current node + live speed + native `.controlSize(.small)` switch
/// - Mode: native `.pickerStyle(.segmented)` (Smart / Global / Direct)
/// - Native `Divider()` + hoverable top 5 quick-switch nodes with semantic latency colors
/// - Native `Divider()` + `.buttonStyle(.borderless)` footer (`Test Speed | Open Window | Quit`)
struct MenuBarPopoverView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore
    let openMainWindow: () -> Void

    private var masterSwitchBinding: Binding<Bool> {
        Binding(
            get: { viewModel.isSysProxyEnabled },
            set: { next in
                Task { await viewModel.setMasterSwitch(next) }
            }
        )
    }

    private var routingModeBinding: Binding<RoutingMode> {
        Binding(
            get: { viewModel.status?.mode ?? .rule },
            set: { next in
                Task { await viewModel.setMode(next) }
            }
        )
    }

    var body: some View {
        let layoutDir: LayoutDirection = localeStore.direction == .rtl ? .rightToLeft : .leftToRight

        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                Circle()
                    .fill(
                        nativeConnectionDotColor(
                            phase: viewModel.connectionPhase,
                            isSysProxyEnabled: viewModel.isSysProxyEnabled
                        )
                    )
                    .frame(width: 8, height: 8)

                VStack(alignment: .leading, spacing: 2) {
                    Text(currentNodeTitle)
                        .font(.headline)
                        .lineLimit(1)

                    Text(
                        "↑ \(TrafficFormatter.formatSpeed(viewModel.trafficStats.upBps)) · ↓ \(TrafficFormatter.formatSpeed(viewModel.trafficStats.downBps))"
                    )
                    .font(.caption2.monospacedDigit())
                    .foregroundStyle(.secondary)
                    .ltrTechnicalField()
                }

                Spacer(minLength: 4)

                Toggle("", isOn: masterSwitchBinding)
                    .labelsHidden()
                    .toggleStyle(.switch)
                    .controlSize(.small)
                    .disabled(viewModel.isTogglingSysProxy || viewModel.connectionPhase == .offline)
            }

            Picker(localeStore.ui("connect.routing_mode"), selection: routingModeBinding) {
                ForEach(RoutingMode.allCases) { mode in
                    Text(localeStore.ui("mode.\(mode.rawValue)"))
                        .tag(mode)
                }
            }
            .labelsHidden()
            .pickerStyle(.segmented)
            .controlSize(.small)

            Divider()

            if viewModel.quickSwitchNodes.isEmpty {
                Text(localeStore.ui("nodes.menubar_empty"))
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .padding(.vertical, 4)
            } else {
                VStack(spacing: 2) {
                    ForEach(viewModel.quickSwitchNodes) { node in
                        MenuBarNodeRow(
                            node: node,
                            isSelected: viewModel.status?.selectedOutbound == node.name,
                            latencyDisplay: viewModel.latencyDisplay(for: node),
                            localeStore: localeStore,
                            onSelect: { Task { await viewModel.selectNode(node.name) } }
                        )
                    }
                }
            }

            if viewModel.totalActiveAiGovernanceCount > 0 {
                HStack(spacing: 6) {
                    Circle()
                        .fill(Color.orange)
                        .frame(width: 6, height: 6)
                    Text(localeStore.ui("ai.banner"))
                        .font(.caption)
                        .foregroundStyle(.orange)
                        .lineLimit(1)
                    Spacer()
                    Button(localeStore.ui("ai.takeover")) {
                        Task { await viewModel.preemptAiLeases() }
                    }
                    .buttonStyle(.borderless)
                    .font(.caption.weight(.medium))
                }
            }

            Divider()

            HStack {
                Button(localeStore.ui(viewModel.isTestingLatency ? "action.testing" : "action.speed_test")) {
                    Task { await viewModel.testLatency() }
                }
                .buttonStyle(.borderless)
                .font(.callout)
                .disabled(viewModel.userNodes.isEmpty || viewModel.isTestingLatency)

                Spacer()

                Button(localeStore.ui("menubar.open_window")) {
                    openMainWindow()
                }
                .buttonStyle(.borderless)
                .font(.callout.weight(.medium))

                Spacer()

                Button(localeStore.ui("menubar.quit")) {
                    NSApp.terminate(nil)
                }
                .buttonStyle(.borderless)
                .font(.callout)
            }
        }
        .padding(14)
        .frame(width: 280)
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
    let localeStore: GlobalLocaleStore
    let onSelect: () -> Void

    @State private var isHovered: Bool = false

    var body: some View {
        Button(action: onSelect) {
            HStack(spacing: 8) {
                Text(node.name)
                    .font(.callout)
                    .fontWeight(isSelected ? .medium : .regular)
                    .foregroundStyle(.primary)
                    .lineLimit(1)

                Spacer(minLength: 6)

                Text(latencyText(for: latencyDisplay, localeStore: localeStore))
                    .font(.caption.monospacedDigit())
                    .foregroundStyle(nativeLatencyColor(for: latencyDisplay))
                    .ltrTechnicalField()

                Image(systemName: "checkmark")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(Color.accentColor)
                    .opacity(isSelected ? 1.0 : 0.0)
                    .frame(width: 12)
            }
            .padding(.horizontal, 8)
            .padding(.vertical, 5)
            .background(
                (isHovered || isSelected) ? AnyShapeStyle(.quaternary) : AnyShapeStyle(.clear),
                in: RoundedRectangle(cornerRadius: 6)
            )
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hovering in
            isHovered = hovering
        }
    }
}
