// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// AppKit delegate ensuring immediate zero-FOUC system appearance detection on launch
/// before any SwiftUI window paints its first frame.
final class FlxAppDelegate: NSObject, NSApplicationDelegate {
    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.setActivationPolicy(.regular)
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        // Keep MenuBarExtra resident when main window is closed
        false
    }
}

@main
struct FlxMacApp: App {
    @NSApplicationDelegateAdaptor(FlxAppDelegate.self) private var appDelegate
    @Environment(\.openWindow) private var openWindow

    @StateObject private var themeController: ThemeController
    @StateObject private var localeStore: GlobalLocaleStore
    @StateObject private var viewModel: AppViewModel

    init() {
        let initialAppearance: EffectiveAppearance
        if let app = NSApp {
            initialAppearance = WindowZeroFoucHelper.Coordinator.resolveSystemAppearance(app.effectiveAppearance)
        } else {
            let defaultsStyle = UserDefaults.standard.string(forKey: "AppleInterfaceStyle")
            initialAppearance = (defaultsStyle == "Dark") ? .dark : .light
        }

        let theme = ThemeController(systemAppearance: initialAppearance)
        let locales = GlobalLocaleStore()
        let vm = AppViewModel(
            transport: UdsRpcClient(),
            themeController: theme,
            localeStore: locales
        )

        _themeController = StateObject(wrappedValue: theme)
        _localeStore = StateObject(wrappedValue: locales)
        _viewModel = StateObject(wrappedValue: vm)
    }

    var body: some Scene {
        Window("flx", id: "main") {
            MainControlWindow(
                viewModel: viewModel,
                themeController: themeController,
                localeStore: localeStore
            )
        }
        .windowStyle(.hiddenTitleBar)
        .defaultSize(width: 1080, height: 680)
        .commands {
            CommandMenu("View") {
                Button(localeStore.ui("inspector.toggle")) {
                    withAnimation(.easeOut(duration: 0.15)) {
                        viewModel.toggleInspector()
                    }
                }
                .keyboardShortcut("\\", modifiers: [.command])
            }
        }

        MenuBarExtra {
            MenuBarPopoverView(
                viewModel: viewModel,
                themeController: themeController,
                localeStore: localeStore,
                openMainWindow: {
                    NSApp.activate(ignoringOtherApps: true)
                    openWindow(id: "main")
                }
            )
        } label: {
            Image(systemName: menuBarSymbolName)
                .symbolRenderingMode(.monochrome)
        }
        .menuBarExtraStyle(.window)
    }

    private var menuBarSymbolName: String {
        if viewModel.totalActiveAiGovernanceCount > 0 {
            return "dot.radiowaves.left.and.right"
        }
        return viewModel.isProtectedActive ? "shield.lefthalf.filled" : "shield"
    }
}
