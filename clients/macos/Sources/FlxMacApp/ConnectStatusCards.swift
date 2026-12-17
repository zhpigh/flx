// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Modular status strip for `ConnectView` matching `mgo`'s signature 1-line collapsible status bar.
@MainActor @inline(never)
func ConnectStatusCards(
    viewModel: AppViewModel,
    themeController: ThemeController,
    localeStore: GlobalLocaleStore,
    isDetailStripExpanded: Binding<Bool>,
    modeFeedbackText: String? = nil
) -> AnyView {
    let palette = FlxCraftPalette.resolve(themeController.resolvedTheme)
    let currentMode = viewModel.status?.mode ?? .rule
    let isConnected = viewModel.isProtectedActive
    let dotColor = craftConnectionDotColor(phase: viewModel.connectionPhase, isSysProxyEnabled: viewModel.isSysProxyEnabled, palette: palette)
    let expanded = isDetailStripExpanded.wrappedValue

    var stripItems: [AnyView] = [
        _flxPlainBtn(flxHList(spacing: 8, [
            CraftStatusDot(color: dotColor, size: 6),
            flxText(isConnected ? localeStore.ui("connect.status_ready") : localeStore.ui("status.disconnected"), 12.5, .semibold, palette.textPrimary),
            flxText("·", 12, .regular, palette.textTertiary),
            flxText(modeFeedbackText ?? localeStore.ui("mode.summary.\(currentMode.rawValue)"), 12, .regular, modeFeedbackText != nil ? palette.statusGreen : palette.textSecondary).flxLineLimit(1),
            flxSpacer(8),
            flxHList(spacing: 4, [
                flxText(localeStore.ui(expanded ? "connect.hide_details" : "connect.view_details"), 11.5, .regular, palette.textSecondary),
                flxIcon(expanded ? "chevron.up" : "chevron.down", 10, .semibold, palette.textTertiary)
            ])
        ]).flxPad(.horizontal, 16).flxFrame(height: 40).flxShapeRect()) {
            withAnimation(.easeInOut(duration: 0.16)) { isDetailStripExpanded.wrappedValue.toggle() }
        }
    ]
    if expanded {
        stripItems.append(flxDivider(palette.hairline).flxPad(.horizontal, 16))
        var detItems: [AnyView] = [
            flxHList(alignment: .firstTextBaseline, spacing: 8, [
                flxText(TrafficFormatter.formatSpeed(viewModel.trafficStats.downBps), 19, .semibold, palette.textPrimary, .monospaced).flxTrack(-0.4).flxLineLimit(1).flxFixed(horizontal: true, vertical: false).ltrTechnicalField(),
                flxText("↑ \(TrafficFormatter.formatSpeed(viewModel.trafficStats.upBps))", 11.5, .medium, isConnected ? palette.neutralMeta : palette.textTertiary, .monospaced).flxLineLimit(1).flxFixed(horizontal: true, vertical: false).ltrTechnicalField(),
                flxSpacer(4),
                flxText("↑ \(TrafficFormatter.formatBytes(viewModel.trafficStats.totalUpBytes)) · ↓ \(TrafficFormatter.formatBytes(viewModel.trafficStats.totalDownBytes))", 10.5, .regular, palette.textTertiary, .monospaced)
                    .flxLineLimit(1).ltrTechnicalField()
            ])
        ]
        if TrafficFormatter.hasLiveSparklineSignal(samples: viewModel.trafficHistory, isActive: isConnected) {
            detItems.append(SpeedSparklineView(samples: viewModel.trafficHistory, isActive: isConnected, palette: palette).flxFrame(height: 46))
        }
        detItems.append(flxDivider(palette.hairline))
        detItems.append(flxHList(spacing: 12, [
            flxHList(spacing: 6, [
                CraftStatusDot(color: isConnected ? palette.statusGreen : palette.textTertiary, size: 5.5),
                flxText(localeStore.ui(isConnected ? "connect.runtime_auto_ready" : "connect.runtime_paused"), 11.5, .medium, palette.textSecondary).flxLineLimit(1)
            ]),
            flxSpacer(8),
            flxText(localeStore.ui("connect.active_conns_count", params: ["count": "\(viewModel.trafficStats.activeConnections)"]), 11.5, .regular, palette.textSecondary, .monospaced).ltrTechnicalField()
        ]))
        stripItems.append(flxVList(alignment: .leading, spacing: 10, detItems).flxPad(flxEdge(16, 12)))
    }

    var outer: [AnyView] = [flxVList(spacing: 0, stripItems).flxClip().craftElevatedCard(palette: palette, cornerRadius: 10)]
    if !viewModel.strictHoldOutageGroups.isEmpty {
        outer.append(Wave31NodeGroupViews.strictHoldStageStrip(viewModel: viewModel, palette: palette, localeStore: localeStore))
    }
    if viewModel.status?.pendingTx != nil {
        outer.append(flxHList(spacing: 8, [
            CraftStatusDot(color: palette.statusAmber, size: 6),
            flxText(localeStore.ui("tx.banner"), 12.5, .medium, palette.textPrimary),
            flxSpacer(),
            CraftBorderedButton(title: localeStore.ui("tx.cancel"), height: 26, horizontalPadding: 10, palette: palette) { flxTask { await viewModel.rollbackPendingTransaction() } },
            CraftPrimaryButton(title: localeStore.ui("tx.confirm"), height: 26, horizontalPadding: 10, fontSize: 12, palette: palette) { flxTask { await viewModel.confirmPendingTransaction() } }
        ]).flxPad(.horizontal, 14).flxFrame(height: 38).craftElevatedCard(palette: palette, cornerRadius: 10))
    } else if viewModel.totalActiveAiGovernanceCount > 0 {
        outer.append(flxHList(spacing: 8, [
            CraftStatusDot(color: palette.statusAmber, size: 6),
            flxText(localeStore.ui("ai.banner"), 12.5, .medium, palette.textPrimary),
            flxSpacer(),
            CraftBorderedButton(title: localeStore.ui("ai.takeover"), height: 26, horizontalPadding: 10, palette: palette) { flxTask { await viewModel.preemptAiLeases() } }
        ]).flxPad(.horizontal, 14).flxFrame(height: 38).craftElevatedCard(palette: palette, cornerRadius: 10))
    }
    return flxVList(alignment: .leading, spacing: 12, outer)
}
