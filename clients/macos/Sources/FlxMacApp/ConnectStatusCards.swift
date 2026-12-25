// SPDX-License-Identifier: Apache-2.0
#if !FLX_LEAN_RELEASE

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
        outer.append(flxH5(8, palette.dot(29), palette.u(localeStore, _Uk.tx_banner, _fs(25, 1, 21)), flxSpacer(), palette.ubt(localeStore, _Uk.tx_cancel, nil, _bf(26, 10, 24, false, false)) { await viewModel.rollbackPendingTransaction() }, palette.upbt(localeStore, _Uk.tx_confirm, nil, _bf(26, 10, 24, false, false)) { await viewModel.confirmPendingTransaction() }).flxPadH(14).flxFrame(height: 38).flxCard(palette))
    } else if viewModel.totalActiveAiGovernanceCount > 0 {
        outer.append(flxH4(8, palette.dot(29), palette.u(localeStore, _Uk.ai_banner, _fs(25, 1, 21)), flxSpacer(), palette.ubt(localeStore, _Uk.ai_takeover, nil, _bf(26, 10, 24, false, false)) { await viewModel.preemptAiLeases() }).flxPadH(14).flxFrame(height: 38).flxCard(palette))
    }
    guard !outer.isEmpty else { return AnyView(EmptyView()) }
    return flxVL(10, outer)
}
#endif
