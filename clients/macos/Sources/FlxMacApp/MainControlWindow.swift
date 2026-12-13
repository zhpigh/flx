// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Root desktop shell combining:
/// - Synchronous zero-FOUC `NSWindow` background/appearance hook
/// - Exact 68pt left navigation rail aligned with macOS traffic lights (`8+52+8`)
/// - 3:1 Calm Computing primary control stage + quiet hairline secondary rows
/// - Collapsible 360pt docked right inspector (`Cmd+\`, never a floating overlay)
/// - Live RTL layout direction switching for Arabic / Hebrew / Persian / Urdu
struct MainControlWindow: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore

    var body: some View {
        let palette = themeController.palette
        let layoutDir: LayoutDirection = localeStore.direction == .rtl ? .rightToLeft : .leftToRight

        HStack(spacing: 0) {
            LeftNavigationRail(viewModel: viewModel, palette: palette)
            PrimaryStageView(viewModel: viewModel, palette: palette)
            if viewModel.inspectorVisible {
                DockedInspectorView(viewModel: viewModel, palette: palette)
            }
        }
        .frame(minWidth: 760, minHeight: 520)
        .background(palette.bgCanvas.swiftUIColor)
        .background(WindowZeroFoucHelper(themeController: themeController))
        .environment(\.layoutDirection, layoutDir)
        .preferredColorScheme(preferredColorScheme)
        .onAppear {
            viewModel.startPolling()
        }
    }

    private var preferredColorScheme: ColorScheme? {
        switch themeController.preference {
        case .system: return nil
        case .light: return .light
        case .dark: return .dark
        }
    }
}
