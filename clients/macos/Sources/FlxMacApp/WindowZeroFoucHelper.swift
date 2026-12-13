// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// Synchronously aligns `NSWindow.backgroundColor` and `NSWindow.appearance` with the
/// active `ThemeController` before first paint (0ms FOUC) and observes `NSApp.effectiveAppearance`
/// changes in real time without overwriting a persisted `.system` preference.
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
            window.titleVisibility = .hidden
            window.titlebarAppearsTransparent = true
            window.isOpaque = true
            applyToWindow()
        }

        private func observeSystemAppearance() {
            appearanceObservation = NSApp?.observe(\.effectiveAppearance, options: [.initial, .new]) { [weak self] app, _ in
                guard let self else { return }
                let resolved = Self.resolveSystemAppearance(app.effectiveAppearance)
                DispatchQueue.main.async {
                    self.themeController.updateSystemAppearance(resolved)
                    self.applyToWindow()
                }
            }
        }

        func applyToWindow() {
            guard let window else { return }
            let effective = themeController.effectiveAppearance
            let palette = FlxThemePalette.palette(for: effective)
            window.backgroundColor = palette.bgCanvas.nsColor

            switch themeController.preference {
            case .system:
                window.appearance = nil
            case .light:
                window.appearance = NSAppearance(named: .aqua)
            case .dark:
                window.appearance = NSAppearance(named: .darkAqua)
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
