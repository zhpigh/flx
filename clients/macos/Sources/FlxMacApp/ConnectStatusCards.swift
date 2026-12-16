// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Modular status strip for `ConnectView` matching `mgo`'s signature 1-line collapsible status bar:
/// - Collapsed (default): clean single line (`• 已就绪 · 规则模式自动分流    查看详情 ⌄`)
/// - Expanded: cleanly reveals Magpie live speed curve + local proxy / system proxy diagnostic details
/// - Strictly clipped so zero sub-content leaks when collapsed
struct ConnectStatusCards: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore
    @Binding var isDetailStripExpanded: Bool
    var modeFeedbackText: String?

    private var palette: FlxCraftPalette {
        FlxCraftPalette.resolve(themeController.resolvedTheme)
    }

    private var currentMode: RoutingMode {
        viewModel.status?.mode ?? .rule
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            expandableStatusStrip

            if viewModel.status?.pendingTx != nil {
                pendingTxStrip
            } else if viewModel.totalActiveAiGovernanceCount > 0 {
                aiCoGovernanceStrip
            }
        }
    }

    private var expandableStatusStrip: AnyView {
        let isConnected = viewModel.isProtectedActive
        let dotColor = craftConnectionDotColor(
            phase: viewModel.connectionPhase,
            isSysProxyEnabled: viewModel.isSysProxyEnabled,
            palette: palette
        )
        let summaryTitle = isConnected
            ? localeStore.ui("connect.status_ready")
            : localeStore.ui("status.disconnected")

        return AnyView(VStack(spacing: 0) {
            Button {
                withAnimation(.easeInOut(duration: 0.16)) {
                    isDetailStripExpanded.toggle()
                }
            } label: {
                HStack(spacing: 8) {
                    CraftStatusDot(color: dotColor, size: 6)
                    flxText(summaryTitle, 12.5, .semibold, palette.textPrimary)
                    Text("·")
                        .foregroundColor(palette.textTertiary)
                    flxText(modeFeedbackText ?? localeStore.ui("mode.summary.\(currentMode.rawValue)"), 12, .regular, modeFeedbackText != nil ? palette.statusGreen : palette.textSecondary)
                        .lineLimit(1)

                    Spacer(minLength: 8)

                    HStack(spacing: 4) {
                        flxText(localeStore.ui(isDetailStripExpanded ? "connect.hide_details" : "connect.view_details"), 11.5, .regular, palette.textSecondary)
                        flxIcon(isDetailStripExpanded ? "chevron.up" : "chevron.down", 10, .semibold, palette.textTertiary)
                    }
                }
                .padding(.horizontal, 16)
                .frame(height: 40)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)

            if isDetailStripExpanded {
                flxDivider(palette.hairline)
                    .padding(.horizontal, 16)

                VStack(alignment: .leading, spacing: 10) {
                    // Magpie-inspired live throughput readout + crisp 1.5pt emerald sparkline
                    HStack(alignment: .firstTextBaseline, spacing: 8) {
                        flxText(TrafficFormatter.formatSpeed(viewModel.trafficStats.downBps), 19, .semibold, palette.textPrimary, .monospaced)
                            .tracking(-0.4)
                            .lineLimit(1)
                            .fixedSize(horizontal: true, vertical: false)
                            .ltrTechnicalField()

                        flxText("↑ \(TrafficFormatter.formatSpeed(viewModel.trafficStats.upBps))", 11.5, .medium, isConnected ? palette.statusGreen : palette.textTertiary, .monospaced)
                            .lineLimit(1)
                            .fixedSize(horizontal: true, vertical: false)
                            .ltrTechnicalField()

                        Spacer(minLength: 4)

                        Text(
                            "↑ \(TrafficFormatter.formatBytes(viewModel.trafficStats.totalUpBytes)) · ↓ \(TrafficFormatter.formatBytes(viewModel.trafficStats.totalDownBytes))"
                        )
                        .font(flxFont(10.5, .regular, .monospaced))
                        .foregroundColor(palette.textTertiary)
                        .lineLimit(1)
                        .minimumScaleFactor(0.85)
                        .ltrTechnicalField()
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
                        .frame(height: 46)
                    }

                    flxDivider(palette.hairline)

                    HStack(spacing: 12) {
                        HStack(spacing: 6) {
                            CraftStatusDot(
                                color: isConnected ? palette.statusGreen : palette.textTertiary,
                                size: 5.5
                            )
                            Text(
                                localeStore.ui(
                                    isConnected ? "connect.runtime_auto_ready" : "connect.runtime_paused"
                                )
                            )
                            .font(flxFont(11.5, .medium))
                            .foregroundColor(palette.textSecondary)
                            .lineLimit(1)
                        }

                        Spacer(minLength: 8)

                        Text(
                            localeStore.ui(
                                "connect.active_conns_count",
                                params: ["count": "\(viewModel.trafficStats.activeConnections)"]
                            )
                        )
                        .font(flxFont(11.5, .regular, .monospaced))
                        .foregroundColor(palette.textSecondary)
                        .ltrTechnicalField()
                    }
                }
                .padding(flxEdge(16, 12))
            }
        }
        .clipped()
        .craftElevatedCard(palette: palette, cornerRadius: 10))
    }

    private var aiCoGovernanceStrip: AnyView {
        AnyView(HStack(spacing: 8) {
            CraftStatusDot(color: palette.statusAmber, size: 6)
            flxText(localeStore.ui("ai.banner"), 12.5, .medium, palette.textPrimary)
            Spacer()
            CraftBorderedButton(
                title: localeStore.ui("ai.takeover"),
                height: 26,
                horizontalPadding: 10,
                palette: palette
            ) {
                Task { await viewModel.preemptAiLeases() }
            }
        }
        .padding(.horizontal, 14)
        .frame(height: 38)
        .craftElevatedCard(palette: palette, cornerRadius: 10))
    }

    private var pendingTxStrip: AnyView {
        AnyView(HStack(spacing: 8) {
            CraftStatusDot(color: palette.statusAmber, size: 6)
            flxText(localeStore.ui("tx.banner"), 12.5, .medium, palette.textPrimary)
            Spacer()
            CraftBorderedButton(
                title: localeStore.ui("tx.cancel"),
                height: 26,
                horizontalPadding: 10,
                palette: palette
            ) {
                Task { await viewModel.rollbackPendingTransaction() }
            }
            CraftPrimaryButton(
                title: localeStore.ui("tx.confirm"),
                height: 26,
                horizontalPadding: 10,
                fontSize: 12,
                palette: palette
            ) {
                Task { await viewModel.confirmPendingTransaction() }
            }
        }
        .padding(.horizontal, 14)
        .frame(height: 38)
        .craftElevatedCard(palette: palette, cornerRadius: 10))
    }
}
