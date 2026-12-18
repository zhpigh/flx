// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Unified top action bar for `ConnectView` (`Nodes` page):
/// Strictly hosts `Test All`, `Refresh Subs`, and `Import Subscription` — zero duplication
/// of Home's master switch, throughput telemetry, or routing mode segmented control.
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
        CraftBorderedButton(
            title: localeStore.ui(viewModel.isRefreshingSubscriptions ? "action.refreshing_subs" : "action.refresh_subs"),
            systemImage: "arrow.triangle.2.circlepath",
            height: 28,
            horizontalPadding: 12,
            palette: palette,
            disabled: viewModel.subscriptions.isEmpty || viewModel.isRefreshingSubscriptions || viewModel.connectionPhase == .offline
        ) {
            flxTask { await viewModel.refreshAllSubscriptions() }
        }.flxHelp(localeStore.ui("help.refresh_subs")),
        flxSpacer(4),
        CraftBorderedButton(
            title: localeStore.ui("home.switch_hint_import_cta"),
            systemImage: "plus",
            height: 28,
            horizontalPadding: 12,
            palette: palette
        ) {
            viewModel.lastAddError = nil
            viewModel.lastSubFetchResult = nil
            viewModel.lastImportResult = nil
            viewModel.isAddSheetPresented = true
        }.flxHelp(localeStore.ui("add.title"))
    ])
}
