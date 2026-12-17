// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// Synchronously aligns `NSApp.appearance` and `NSWindow.appearance` with the 3 native
/// macOS appearance modes (`system | light | dark`) before first paint (0ms FOUC) and observes
/// live OS appearance changes without overwriting a persisted `.system` preference.
struct WindowZeroFoucHelper: NSViewRepresentable {
    @ObservedObject var themeController: ThemeController

    func makeCoordinator() -> Coordinator {
        Coordinator(themeController: themeController)
    }

    func makeNSView(context: Context) -> ZeroFoucHostingView {
        let view = ZeroFoucHostingView()
        view.onWindowAttach = { [weak coordinator = context.coordinator] window in
            coordinator?.attach(to: window)
        }
        return view
    }

    func updateNSView(_ nsView: ZeroFoucHostingView, context: Context) {
        context.coordinator.themeController = themeController
        context.coordinator.applyToWindow()
    }

    final class Coordinator: NSObject {
        var themeController: ThemeController
        private weak var window: NSWindow?
        private var appearanceObservation: NSKeyValueObservation?

        init(themeController: ThemeController) {
            self.themeController = themeController
            super.init()
            observeSystemAppearance()
        }

        deinit {
            appearanceObservation?.invalidate()
        }

        func attach(to window: NSWindow?) {
            guard let window else { return }
            self.window = window
            applyToWindow()
        }

        private func observeSystemAppearance() {
            appearanceObservation = NSApp?.observe(\.effectiveAppearance, options: [.initial, .new]) { [weak self] app, _ in
                DispatchQueue.main.async { [weak self, weak app] in
                    guard let self, let app else { return }
                    let resolved = SystemAppearanceResolver.currentAppearance(app: app)
                    self.themeController.updateSystemAppearance(resolved)
                    self.applyToWindow()
                }
            }
        }

        func applyToWindow() {
            let targetAppearance = themeController.preference.windowAppearance
            if NSApp?.appearance != targetAppearance {
                NSApp?.appearance = targetAppearance
            }
            let liveSys = SystemAppearanceResolver.currentAppearance()
            if themeController.systemAppearance != liveSys {
                let controller = themeController
                DispatchQueue.main.async {
                    if controller.systemAppearance != liveSys {
                        controller.updateSystemAppearance(liveSys)
                    }
                }
            }
            let resolved = themeController.resolvedTheme
            let palette = FlxCraftPalette.resolve(resolved)
            if Thread.isMainThread {
                MainActor.assumeIsolated {
                    _ = FlxRuntimeAppIconSync.shared.sync(for: SystemAppearanceResolver.currentTheme())
                }
            } else {
                Task { @MainActor in
                    _ = FlxRuntimeAppIconSync.shared.sync(for: SystemAppearanceResolver.currentTheme())
                }
            }
            guard let window else { return }
            if window.appearance != targetAppearance {
                window.appearance = targetAppearance
            }
            if !window.titlebarAppearsTransparent {
                window.titlebarAppearsTransparent = true
            }
            if window.titleVisibility != .hidden {
                window.titleVisibility = .hidden
            }
            if window.isMovableByWindowBackground {
                window.isMovableByWindowBackground = false
            }
            if window.backgroundColor != palette.stageNSColor {
                window.backgroundColor = palette.stageNSColor
            }
        }

        static func resolveSystemAppearance(_ appearance: NSAppearance) -> EffectiveAppearance {
            SystemAppearanceResolver.resolveAppearance(appearance)
        }
    }
}

/// Custom NSView that configures the parent `NSWindow` synchronously inside `viewWillMove(toWindow:)`
/// before the window paints its first frame.
final class ZeroFoucHostingView: NSView {
    var onWindowAttach: ((NSWindow?) -> Void)?

    override func viewWillMove(toWindow newWindow: NSWindow?) {
        super.viewWillMove(toWindow: newWindow)
        onWindowAttach?(newWindow)
    }
}
