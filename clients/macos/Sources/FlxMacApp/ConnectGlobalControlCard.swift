// SPDX-License-Identifier: Apache-2.0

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
    flxHList(alignment: .center, spacing: 8, [
        CraftBorderedButton(
            title: localeStore.ui(viewModel.isTestingLatency ? "action.testing" : "action.test_all_speed"),
            systemImage: viewModel.isTestingLatency ? "hourglass" : "speedometer",
            height: 28,
            horizontalPadding: 12,
            palette: palette,
            disabled: viewModel.routableUserNodes.isEmpty || viewModel.isTestingLatency
        ) {
            flxTask { await viewModel.testLatency() }
        }.flxHelp(localeStore.ui("help.speed_test")),
        flxSpacer(4)
    ])
}
