// SPDX-License-Identifier: Apache-2.0

import SwiftUI
import FlxIosApp
import FlxIosCore
import FlxIosModels

/// Main iOS / iPadOS application entry point for flx V1.
@main
struct FlxIosEntryApp: App {
    @StateObject private var themeStore = FlxIosThemeStore()
    @StateObject private var viewModel = FlxIosViewModel()
    @StateObject private var wave3031Store = FlxIosWave3031Store()
    @StateObject private var v1Store = FlxIosV1Store()

    var body: some Scene {
        WindowGroup {
            FlxIosHomeView(
                themeStore: themeStore,
                viewModel: viewModel,
                wave3031Store: wave3031Store,
                v1Store: v1Store
            )
            .onOpenURL { url in
                handleFlxUrlScheme(url)
            }
        }
    }

    private func handleFlxUrlScheme(_ url: URL) {
        guard url.scheme?.lowercased() == "flx" else { return }
        switch url.host?.lowercased() {
        case "proxy":
            if url.path.contains("toggle") {
                viewModel.connected.toggle()
            }
        case "exit":
            viewModel.selectAutoFastest()
        default:
            break
        }
    }
}
