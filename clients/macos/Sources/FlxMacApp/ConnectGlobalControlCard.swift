// SPDX-License-Identifier: Apache-2.0
#if !FLX_LEAN_RELEASE

import FlxClientCore
import SwiftUI

/// Focused top action bar for `ConnectView` (`Nodes` page):
/// Hosts `Test All` only — subscription refresh & import stay strictly in the middle column
/// (zero right-stage duplication of middle-column controls or Home's master switch).
@MainActor @inline(never)
func ConnectNodesActionBar(
    viewModel: AppViewModel,
    palette: FlxCraftPalette,
    localeStore: GlobalLocaleStore
) -> AnyView {
    flxH2(8, palette.bt(localeStore.ui(viewModel.isTestingLatency ? "action.testing" : "action.test_all_speed"), viewModel.isTestingLatency ? "hourglass" : "speedometer", _bf(28, 12, 24, false, viewModel.routableUserNodes.isEmpty || viewModel.isTestingLatency)) { await viewModel.testLatency() }.flxHelp(localeStore.ui(_Uk.help_speed_test)), flxSpacer(4))
}
#endif
