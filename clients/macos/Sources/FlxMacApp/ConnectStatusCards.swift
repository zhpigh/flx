// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Conditional alert strips for `ConnectView` (strict-hold outage, pending 2PC tx, active AI lease).
/// Renders nothing during normal operation (no duplicate disconnected/mode status bar).
@MainActor @inline(never)
func ConnectStatusCards(
    viewModel: AppViewModel,
    themeController: ThemeController,
    localeStore: GlobalLocaleStore
) -> AnyView {
    let palette = FlxCraftPalette.resolve(themeController.resolvedTheme)
    var outer: [AnyView] = []
    if !viewModel.strictHoldOutageGroups.isEmpty {
        outer.append(Wave31NodeGroupViews.strictHoldStageStrip(viewModel: viewModel, palette: palette, localeStore: localeStore))
    }
    if viewModel.status?.pendingTx != nil {
        outer.append(flxHList(spacing: 8, [
            CraftStatusDot(color: palette.statusAmber),
            flxUi(localeStore, "tx.banner", 12.5, .medium, palette.textPrimary),
            flxSpacer(),
            CraftBorderedButton(title: localeStore.ui("tx.cancel"), height: 26, horizontalPadding: 10, palette: palette) {
                flxTask { await viewModel.rollbackPendingTransaction() }
            },
            CraftPrimaryButton(title: localeStore.ui("tx.confirm"), height: 26, horizontalPadding: 10, fontSize: 12, palette: palette) {
                flxTask { await viewModel.confirmPendingTransaction() }
            }
        ]).flxPadH(14).flxFrame(height: 38).craftElevatedCard(palette: palette))
    } else if viewModel.totalActiveAiGovernanceCount > 0 {
        outer.append(flxHList(spacing: 8, [
            CraftStatusDot(color: palette.statusAmber),
            flxUi(localeStore, "ai.banner", 12.5, .medium, palette.textPrimary),
            flxSpacer(),
            CraftBorderedButton(title: localeStore.ui("ai.takeover"), height: 26, horizontalPadding: 10, palette: palette) {
                flxTask { await viewModel.preemptAiLeases() }
            }
        ]).flxPadH(14).flxFrame(height: 38).craftElevatedCard(palette: palette))
    }
    guard !outer.isEmpty else { return AnyView(EmptyView()) }
    return flxVL(10, outer)
}
