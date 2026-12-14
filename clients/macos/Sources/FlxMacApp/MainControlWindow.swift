// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Root desktop shell combining:
/// - Synchronous zero-FOUC `NSWindow` background/appearance hook
/// - Clean single 168pt left sidebar (`Connect`, `My Devices`, `Settings`)
/// - Compact Shadowrocket-grade main canvas with zero duplicate navigation or dead whitespace
/// - Modal sheets for adding subscriptions/nodes and QR device pairing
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
                SidebarView(
                    viewModel: viewModel,
                    localeStore: localeStore,
                    palette: palette
                )

                Group {
                    switch viewModel.activePage {
                    case .connect:
                        ConnectView(
                            viewModel: viewModel,
                            localeStore: localeStore,
                            palette: palette
                        )
                    case .devices:
                        DevicesView(
                            viewModel: viewModel,
                            localeStore: localeStore,
                            palette: palette
                        )
                    case .settings:
                        SettingsView(
                            viewModel: viewModel,
                            themeController: themeController,
                            localeStore: localeStore,
                            palette: palette
                        )
                    }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(palette.bgCanvas.swiftUIColor)
            }

            if viewModel.isAddSheetPresented {
                modalBackdrop {
                    viewModel.isAddSheetPresented = false
                }
                AddNodeSheetView(
                    viewModel: viewModel,
                    localeStore: localeStore,
                    palette: palette,
                    onDismiss: {
                        viewModel.isAddSheetPresented = false
                    }
                )
            }

            if viewModel.isPairSheetPresented {
                modalBackdrop {
                    viewModel.clearPairingCode()
                }
                PairDeviceSheetView(
                    viewModel: viewModel,
                    localeStore: localeStore,
                    palette: palette,
                    onDismiss: {
                        viewModel.clearPairingCode()
                    }
                )
            }
        }
        .frame(minWidth: 680, minHeight: 480)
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

    private func modalBackdrop(onTap: @escaping () -> Void) -> some View {
        Color.black.opacity(themeController.resolvedTheme == .dark ? 0.52 : 0.28)
            .ignoresSafeArea()
            .onTapGesture(perform: onTap)
    }
}
