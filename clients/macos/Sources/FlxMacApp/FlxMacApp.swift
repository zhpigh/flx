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
        #if FLX_INCLUDE_EVIDENCE
        if let idx = args.firstIndex(of: "--render-evidence"), idx + 1 < args.count {
            let outputDir = URL(fileURLWithPath: args[idx + 1], isDirectory: true)
            MainActor.assumeIsolated {
                let app = NSApplication.shared
                app.setActivationPolicy(.prohibited)
                do {
                    try EvidenceScreenshotExporter.renderAll(to: outputDir)
                    try EvidenceScreenshotExporter.renderWave31(to: outputDir.appendingPathComponent("wave31", isDirectory: true))
                    try EvidenceMotionExporter.renderAll(to: outputDir.appendingPathComponent("motion", isDirectory: true))
                    Darwin.exit(0)
                } catch {
                    fputs("ERROR rendering 2x screenshots: \(error)\n", stderr)
                    Darwin.exit(1)
                }
            }
        }
        if let idx = args.firstIndex(of: "--render-evidence-wave16b"), idx + 1 < args.count {
            let outputDir = URL(fileURLWithPath: args[idx + 1], isDirectory: true)
            MainActor.assumeIsolated {
                let app = NSApplication.shared
                app.setActivationPolicy(.prohibited)
                do {
                    try EvidenceScreenshotExporter.renderWave16B(to: outputDir)
                    Darwin.exit(0)
                } catch {
                    fputs("ERROR rendering Wave 16B screenshots: \(error)\n", stderr)
                    Darwin.exit(1)
                }
            }
        }
        #endif
        FlxMacApp.main()
    }
}

/// Shared holder keeping the embedded `flxctl daemon` lifecycle anchored to app lifetime
/// and cleanly restoring macOS system proxy before process termination.
final class EmbeddedDaemonHolder: @unchecked Sendable {
    static let shared = EmbeddedDaemonHolder()
    private let lock = NSLock()
    private var manager: EmbeddedDaemonManager?
    private var rpcClient: UdsRpcClient?
    private var terminationCleanup: (@Sendable () -> Void)?

    func registerTerminationCleanup(_ cleanup: @escaping @Sendable () -> Void) {
        lock.lock()
        terminationCleanup = cleanup
        lock.unlock()
    }

    func bootstrapIfBundled() -> UdsRpcClient {
        let env = ProcessInfo.processInfo.environment
        if let explicitSocket = env["FLX_SOCKET"], !explicitSocket.isEmpty {
            let client = UdsRpcClient(
                socketPath: explicitSocket,
                tokenFilePath: env["FLX_TOKEN_FILE"] ?? "/tmp/flx.token"
            )
            lock.lock()
            rpcClient = client
            lock.unlock()
            return client
        }

        if let binaryURL = EmbeddedDaemonManager.locateDaemonBinary() {
            let config = EmbeddedDaemonConfig(
                binaryURL: binaryURL,
                runtimeDirectory: EmbeddedDaemonManager.defaultRuntimeDirectory(),
                mixedListenAddr: "127.0.0.1:0"
            )
            let mgr = EmbeddedDaemonManager(config: config)
            let client = mgr.makeRpcClient()
            lock.lock()
            manager = mgr
            rpcClient = client
            lock.unlock()
            // Launch embedded flxctl daemon asynchronously with bounded TerminateAndSpawn self-heal retries.
            Task.detached(priority: .userInitiated) {
                let maxAttempts = 3
                for attempt in 1...maxAttempts {
                    do {
                        try mgr.start()
                        return
                    } catch {
                        fputs(
                            "flx embedded daemon startup attempt \(attempt)/\(maxAttempts) warning: \(error.localizedDescription)\n",
                            stderr
                        )
                        if attempt < maxAttempts {
                            try? await Task.sleep(nanoseconds: 250_000_000)
                        }
                    }
                }
            }
            return client
        }

        let client = UdsRpcClient()
        lock.lock()
        rpcClient = client
        lock.unlock()
        return client
    }

    /// Synchronously disable/restore macOS system proxy if active, stop wake observer, then stop embedded daemon.
    func shutdownAndRestoreSysProxy() {
        lock.lock()
        let client = rpcClient
        let current = manager
        let cleanup = terminationCleanup
        manager = nil
        rpcClient = nil
        terminationCleanup = nil
        lock.unlock()

        cleanup?()

        if let client {
            let sem = DispatchSemaphore(value: 0)
            Task.detached(priority: .userInitiated) {
                let st = await client.status()
                if st.ok, st.facts["sysproxy_enabled"]?.boolValue == true {
                    _ = await client.applySysProxy(
                        enable: false,
                        reason: "macos app quit restore"
                    )
                }
                sem.signal()
            }
            _ = sem.wait(timeout: .now() + 2.0)
        }
        current?.stop()
    }
}

/// AppKit delegate ensuring zero-FOUC launch, Dock click Youkun micro-motion, and clean system proxy restore on quit.
final class FlxAppDelegate: NSObject, NSApplicationDelegate {
    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.setActivationPolicy(.regular)
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        let theme = FlxRuntimeAppIconSync.shared.lastAppliedTheme ?? .dark
        FlxDockMotionPlayer.shared.playIfAllowed(for: theme)
        return true
    }

    func applicationWillTerminate(_ notification: Notification) {
        EmbeddedDaemonHolder.shared.shutdownAndRestoreSysProxy()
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
    @State private var menuBarMotionProgress: Double = 0.0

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
        let locales = GlobalLocaleStore(deferArchiveLoad: true)
        let vm = AppViewModel(
            transport: rpcClient,
            themeController: theme,
            localeStore: locales
        )
        // Defer non-critical first-frame work (network wake observer, SMAppService status,
        // runtime dual-theme Dock icon sync, 200-locale LZMA archive hydration) to run immediately after first frame paints.
        Task { @MainActor [weak vm, weak locales, weak theme] in
            if let resolved = theme?.resolvedTheme {
                FlxRuntimeAppIconSync.shared.sync(for: resolved)
                FlxDockMotionPlayer.shared.playIfAllowed(for: resolved)
            }
            locales?.prewarmArchiveInBackground()
            vm?.startNetworkWakeObserver()
            vm?.syncLaunchAtLoginStatus()
        }
        EmbeddedDaemonHolder.shared.registerTerminationCleanup { [weak vm] in
            if Thread.isMainThread {
                MainActor.assumeIsolated {
                    vm?.stopNetworkWakeObserver()
                }
            } else {
                Task { @MainActor in
                    vm?.stopNetworkWakeObserver()
                }
            }
        }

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
        .defaultSize(width: 920, height: 620)
        .commands {
            CommandMenu("flx") {
                Button(localeStore.ui("add.title")) {
                    viewModel.isAddSheetPresented = true
                }
                .keyboardShortcut("i", modifiers: [.command])

                Button(localeStore.ui("action.speed_test")) {
                    Task { await viewModel.testLatency() }
                }
                .keyboardShortcut("t", modifiers: [.command])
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
            .onAppear { FlxYoukunMotion.runOnce(slot: 2) { p in menuBarMotionProgress = p } }
        } label: {
            Image(nsImage: FlxYoukunMark.makeMenuBarTemplateImage(active: viewModel.isProtectedActive, progress: menuBarMotionProgress))
        }
        .menuBarExtraStyle(.window)
    }
}
