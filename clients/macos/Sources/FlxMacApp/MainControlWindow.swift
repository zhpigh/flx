// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Pure Apple-native macOS desktop shell:
/// - Real `NavigationSplitView` + `.listStyle(.sidebar)` (`185...200 pt`, non-collapsible)
/// - 3 sidebar items: Connect, My Devices, Settings
/// - Native `.sheet(isPresented:)` for adding subscriptions/nodes and QR device pairing
/// - Synchronous `NSWindow` / `NSApp` appearance alignment via `WindowZeroFoucHelper`
struct MainControlWindow: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore
    var autoStartPolling: Bool = true
    var attachWindowZeroFouc: Bool = true

    @State private var columnVisibility: NavigationSplitViewVisibility = .all

    private var selectedPageBinding: Binding<AppPage?> {
        Binding(
            get: { viewModel.activePage },
            set: { next in
                if let next {
                    viewModel.selectPage(next)
                }
            }
        )
    }

    var body: some View {
        let layoutDir: LayoutDirection = localeStore.direction == .rtl ? .rightToLeft : .leftToRight

        NavigationSplitView(columnVisibility: $columnVisibility) {
            List(AppPage.allCases, selection: selectedPageBinding) { page in
                Label {
                    Text(localeStore.ui(titleKey(for: page)))
                } icon: {
                    Image(systemName: iconName(for: page))
                        .foregroundStyle(viewModel.activePage == page ? Color.accentColor : .secondary)
                }
                .tag(page)
            }
            .listStyle(.sidebar)
            .navigationSplitViewColumnWidth(min: 185, ideal: 192, max: 200)
            .toolbar(removing: .sidebarToggle)
        } detail: {
            detailContent
        }
        .navigationSplitViewStyle(.balanced)
        .navigationTitle(localeStore.ui(titleKey(for: viewModel.activePage)))
        .frame(minWidth: 720, minHeight: 500)
        .sheet(isPresented: $viewModel.isAddSheetPresented) {
            AddNodeSheetView(viewModel: viewModel, localeStore: localeStore)
        }
        .sheet(isPresented: $viewModel.isPairSheetPresented, onDismiss: {
            viewModel.clearPairingCode()
        }) {
            PairDeviceSheetView(viewModel: viewModel, localeStore: localeStore)
        }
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

    @ViewBuilder
    private var detailContent: some View {
        switch viewModel.activePage {
        case .connect:
            ConnectView(viewModel: viewModel, localeStore: localeStore)
        case .devices:
            DevicesView(viewModel: viewModel, localeStore: localeStore)
        case .settings:
            SettingsView(
                viewModel: viewModel,
                themeController: themeController,
                localeStore: localeStore
            )
        }
    }

    private func iconName(for page: AppPage) -> String {
        switch page {
        case .connect: return "paperplane"
        case .devices: return "laptopcomputer.and.iphone"
        case .settings: return "gearshape"
        }
    }

    private func titleKey(for page: AppPage) -> String {
        switch page {
        case .connect: return "nav.connect"
        case .devices: return "nav.devices"
        case .settings: return "nav.settings"
        }
    }
}
