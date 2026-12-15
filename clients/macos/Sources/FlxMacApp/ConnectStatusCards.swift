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

            if let message = viewModel.bannerMessage, !message.isEmpty {
                inlineBannerStrip(message: message, isError: viewModel.isBannerError)
            }

            if viewModel.status?.pendingTx != nil {
                pendingTxStrip
            } else if viewModel.totalActiveAiGovernanceCount > 0 {
                aiCoGovernanceStrip
            }
        }
    }

    private var expandableStatusStrip: some View {
        let isConnected = viewModel.isProtectedActive
        let dotColor = craftConnectionDotColor(
            phase: viewModel.connectionPhase,
            isSysProxyEnabled: viewModel.isSysProxyEnabled,
            palette: palette
        )
        let summaryTitle = isConnected
            ? localeStore.ui("connect.status_ready")
            : localeStore.ui("status.disconnected")

        return VStack(spacing: 0) {
            Button {
                withAnimation(.easeInOut(duration: 0.16)) {
                    isDetailStripExpanded.toggle()
                }
            } label: {
                HStack(spacing: 8) {
                    CraftStatusDot(color: dotColor, size: 6)
                    Text(summaryTitle)
                        .font(.system(size: 12.5, weight: .semibold))
                        .foregroundStyle(palette.textPrimary)
                    Text("·")
                        .foregroundStyle(palette.textTertiary)
                    Text(modeFeedbackText ?? localeStore.ui("mode.summary.\(currentMode.rawValue)"))
                        .font(.system(size: 12))
                        .foregroundStyle(modeFeedbackText != nil ? palette.statusGreen : palette.textSecondary)
                        .lineLimit(1)

                    Spacer(minLength: 8)

                    HStack(spacing: 4) {
                        Text(localeStore.ui(isDetailStripExpanded ? "connect.hide_details" : "connect.view_details"))
                            .font(.system(size: 11.5))
                            .foregroundStyle(palette.textSecondary)
                        Image(systemName: isDetailStripExpanded ? "chevron.up" : "chevron.down")
                            .font(.system(size: 10, weight: .semibold))
                            .foregroundStyle(palette.textTertiary)
                    }
                }
                .padding(.horizontal, 16)
                .frame(height: 40)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)

            if isDetailStripExpanded {
                Rectangle()
                    .fill(palette.hairline)
                    .frame(height: 0.5)
                    .padding(.horizontal, 16)

                VStack(alignment: .leading, spacing: 10) {
                    // Magpie-inspired live throughput readout + crisp 1.5pt emerald sparkline
                    HStack(alignment: .firstTextBaseline, spacing: 8) {
                        Text(TrafficFormatter.formatSpeed(viewModel.trafficStats.downBps))
                            .font(.system(size: 19, weight: .semibold, design: .monospaced))
                            .tracking(-0.4)
                            .foregroundStyle(palette.textPrimary)
                            .lineLimit(1)
                            .fixedSize(horizontal: true, vertical: false)
                            .ltrTechnicalField()

                        Text("↑ \(TrafficFormatter.formatSpeed(viewModel.trafficStats.upBps))")
                            .font(.system(size: 11.5, weight: .medium, design: .monospaced))
                            .foregroundStyle(isConnected ? palette.statusGreen : palette.textTertiary)
                            .lineLimit(1)
                            .fixedSize(horizontal: true, vertical: false)
                            .ltrTechnicalField()

                        Spacer(minLength: 4)

                        Text(
                            "↑ \(TrafficFormatter.formatBytes(viewModel.trafficStats.totalUpBytes)) · ↓ \(TrafficFormatter.formatBytes(viewModel.trafficStats.totalDownBytes))"
                        )
                        .font(.system(size: 10.5, design: .monospaced))
                        .foregroundStyle(palette.textTertiary)
                        .lineLimit(1)
                        .minimumScaleFactor(0.85)
                        .ltrTechnicalField()
                    }

                    SpeedSparklineView(
                        samples: viewModel.trafficHistory,
                        isActive: isConnected,
                        palette: palette
                    )
                    .frame(height: 46)

                    Rectangle()
                        .fill(palette.hairline)
                        .frame(height: 0.5)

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
                            .font(.system(size: 11.5, weight: .medium))
                            .foregroundStyle(palette.textSecondary)
                            .lineLimit(1)
                        }

                        Spacer(minLength: 8)

                        Text(
                            localeStore.ui(
                                "connect.active_conns_count",
                                params: ["count": "\(viewModel.trafficStats.activeConnections)"]
                            )
                        )
                        .font(.system(size: 11.5, design: .monospaced))
                        .foregroundStyle(palette.textSecondary)
                        .ltrTechnicalField()
                    }
                }
                .padding(.horizontal, 16)
                .padding(.vertical, 12)
            }
        }
        .clipped()
        .craftElevatedCard(palette: palette, cornerRadius: 10)
    }

    private func inlineBannerStrip(message: String, isError: Bool) -> some View {
        HStack(spacing: 8) {
            CraftStatusDot(color: isError ? palette.statusRed : palette.statusAmber, size: 6)
            Text(message)
                .font(.system(size: 12, weight: .medium))
                .foregroundStyle(palette.textPrimary)
                .lineLimit(1)
            Spacer(minLength: 6)
            Button {
                viewModel.bannerMessage = nil
                viewModel.isBannerError = false
            } label: {
                Image(systemName: "xmark")
                    .font(.system(size: 10, weight: .semibold))
                    .foregroundStyle(palette.textTertiary)
                    .frame(width: 20, height: 20)
            }
            .buttonStyle(.plain)
        }
        .padding(.horizontal, 14)
        .frame(height: 36)
        .craftElevatedCard(palette: palette, cornerRadius: 10)
    }

    private var aiCoGovernanceStrip: some View {
        HStack(spacing: 8) {
            CraftStatusDot(color: palette.statusAmber, size: 6)
            Text(localeStore.ui("ai.banner"))
                .font(.system(size: 12.5, weight: .medium))
                .foregroundStyle(palette.textPrimary)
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
        .craftElevatedCard(palette: palette, cornerRadius: 10)
    }

    private var pendingTxStrip: some View {
        HStack(spacing: 8) {
            CraftStatusDot(color: palette.accent, size: 6)
            Text(localeStore.ui("tx.banner"))
                .font(.system(size: 12.5, weight: .medium))
                .foregroundStyle(palette.textPrimary)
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
        .craftElevatedCard(palette: palette, cornerRadius: 10)
    }
}
