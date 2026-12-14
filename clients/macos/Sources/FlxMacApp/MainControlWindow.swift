// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Root desktop shell combining:
/// - Synchronous zero-FOUC `NSWindow` background/appearance hook
/// - Exact 68pt left navigation rail aligned with macOS traffic lights (`8+52+8`)
/// - 3:1 Calm Computing primary control stage + quiet hairline secondary rows
/// - Collapsible 360pt docked right inspector (`Cmd+\`, never a floating overlay)
/// - Universal paste-to-import sheet overlay (`ImportSheetView`)
/// - Live RTL layout direction switching for Arabic / Hebrew / Persian / Urdu
struct MainControlWindow: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore
    var autoStartPolling: Bool = true
    var attachWindowZeroFouc: Bool = true

    var body: some View {
        let palette = themeController.palette
        let layoutDir: LayoutDirection = localeStore.direction == .rtl ? .rightToLeft : .leftToRight

        ZStack {
            HStack(spacing: 0) {
                LeftNavigationRail(viewModel: viewModel, palette: palette)
                PrimaryStageView(viewModel: viewModel, palette: palette)
                if viewModel.inspectorVisible {
                    DockedInspectorView(
                        viewModel: viewModel,
                        themeController: themeController,
                        localeStore: localeStore,
                        palette: palette
                    )
                }
            }

            if viewModel.isImportSheetPresented {
                Color.black.opacity(0.36)
                    .ignoresSafeArea()
                    .onTapGesture {
                        viewModel.isImportSheetPresented = false
                    }

                ImportSheetView(
                    viewModel: viewModel,
                    localeStore: localeStore,
                    palette: palette,
                    onDismiss: {
                        viewModel.isImportSheetPresented = false
                    }
                )
            }
        }
        .frame(minWidth: 760, minHeight: 520)
        .background(palette.bgCanvas.swiftUIColor)
        .background {
            if attachWindowZeroFouc {
                WindowZeroFoucHelper(themeController: themeController)
            }
        }
        .environment(\.layoutDirection, layoutDir)
        .preferredColorScheme(themeController.preference.preferredColorScheme)
        .onAppear {
            if autoStartPolling {
                viewModel.startPolling()
            }
        }
    }
}
