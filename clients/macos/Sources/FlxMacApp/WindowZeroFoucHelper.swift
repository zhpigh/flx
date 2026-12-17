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
                guard let self else { return }
                let resolved = Self.resolveSystemAppearance(app.effectiveAppearance)
                DispatchQueue.main.async {
                    if self.themeController.preference == .system {
                        self.themeController.updateSystemAppearance(resolved)
                    }
                    self.applyToWindow()
                }
            }
        }

        func applyToWindow() {
            let targetAppearance = themeController.preference.windowAppearance
            if NSApp?.appearance != targetAppearance {
                NSApp?.appearance = targetAppearance
            }
            let liveSys: EffectiveAppearance
            if let app = NSApp, app.appearance == nil {
                liveSys = Self.resolveSystemAppearance(app.effectiveAppearance)
            } else {
                let defaultsStyle = UserDefaults.standard.string(forKey: "AppleInterfaceStyle")
                liveSys = (defaultsStyle == "Dark") ? .dark : .light
            }
            if themeController.systemAppearance != liveSys {
                themeController.updateSystemAppearance(liveSys)
            }
            let resolved = themeController.resolvedTheme
            let palette = FlxCraftPalette.resolve(resolved)
            if Thread.isMainThread {
                MainActor.assumeIsolated {
                    _ = FlxRuntimeAppIconSync.shared.sync(for: resolved)
                }
            } else {
                Task { @MainActor in
                    _ = FlxRuntimeAppIconSync.shared.sync(for: resolved)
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
            let match = appearance.bestMatch(from: [.darkAqua, .aqua])
            return match == .darkAqua ? .dark : .light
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
