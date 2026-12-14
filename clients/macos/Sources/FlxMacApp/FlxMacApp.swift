// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// Entry point supporting normal interactive `Flx.app` launch, headless 2x Retina SwiftUI
/// screenshot rendering (`--render-evidence <dir>`), and read-only startup/RSS benchmarking
/// (`--bench-startup-json`).
@main
enum FlxAppEntry {
    static func main() {
        let entryNanos = DispatchTime.now().uptimeNanoseconds
        let args = CommandLine.arguments
        if args.contains("--bench-startup-json") {
            MainActor.assumeIsolated {
                StartupBenchmark.runAndExit(entryNanos: entryNanos)
            }
        }
        if let idx = args.firstIndex(of: "--render-evidence"), idx + 1 < args.count {
            let outputDir = URL(fileURLWithPath: args[idx + 1], isDirectory: true)
            MainActor.assumeIsolated {
                let app = NSApplication.shared
                app.setActivationPolicy(.prohibited)
                do {
                    try EvidenceScreenshotExporter.renderAll(to: outputDir)
                    Darwin.exit(0)
                } catch {
                    fputs("ERROR rendering 2x screenshots: \(error)\n", stderr)
                    Darwin.exit(1)
                }
            }
        }
        FlxMacApp.main()
    }
}

/// Shared holder keeping the embedded `flxctl daemon` lifecycle anchored to app lifetime.
final class EmbeddedDaemonHolder: @unchecked Sendable {
    static let shared = EmbeddedDaemonHolder()
    private let lock = NSLock()
    private var manager: EmbeddedDaemonManager?

    func bootstrapIfBundled() -> UdsRpcClient {
        let env = ProcessInfo.processInfo.environment
        if let explicitSocket = env["FLX_SOCKET"], !explicitSocket.isEmpty {
            return UdsRpcClient(
                socketPath: explicitSocket,
                tokenFilePath: env["FLX_TOKEN_FILE"] ?? "/tmp/flx.token"
            )
        }

        if let binaryURL = EmbeddedDaemonManager.locateDaemonBinary() {
            let config = EmbeddedDaemonConfig(
                binaryURL: binaryURL,
                runtimeDirectory: EmbeddedDaemonManager.defaultRuntimeDirectory(),
                mixedListenAddr: "127.0.0.1:0"
            )
            let mgr = EmbeddedDaemonManager(config: config)
            do {
                try mgr.start()
                lock.lock()
                manager = mgr
                lock.unlock()
                return mgr.makeRpcClient()
            } catch {
                fputs("flx embedded daemon startup warning: \(error.localizedDescription)\n", stderr)
                return mgr.makeRpcClient()
            }
        }

        return UdsRpcClient()
    }

    func shutdown() {
        lock.lock()
        let current = manager
        manager = nil
        lock.unlock()
        current?.stop()
    }
}

/// AppKit delegate ensuring immediate zero-FOUC system appearance detection on launch
/// and clean SIGTERM shutdown of the embedded `flxctl` daemon on quit.
final class FlxAppDelegate: NSObject, NSApplicationDelegate {
    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.setActivationPolicy(.regular)
    }

    func applicationWillTerminate(_ notification: Notification) {
        EmbeddedDaemonHolder.shared.shutdown()
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        false
    }
}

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

        let rpcClient = EmbeddedDaemonHolder.shared.bootstrapIfBundled()
        let theme = ThemeController(systemAppearance: initialAppearance)
        let locales = GlobalLocaleStore()
        let vm = AppViewModel(
            transport: rpcClient,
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

                Button(localeStore.ui("import.title")) {
                    viewModel.isImportSheetPresented = true
                }
                .keyboardShortcut("i", modifiers: [.command])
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
