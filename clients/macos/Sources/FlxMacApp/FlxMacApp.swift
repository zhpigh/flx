// SPDX-License-Identifier: Apache-2.0

import AppKit
import Combine
import FlxClientCore
import SwiftUI

/// Entry point supporting normal interactive `flx.app` launch, headless 2x Retina SwiftUI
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
        let evidenceJobs: [(String, @MainActor (URL) throws -> Void)] = [
            ("--render-evidence", { dir in
                try EvidenceScreenshotExporter.renderAll(to: dir)
                try EvidenceScreenshotExporter.renderWave31(to: dir.appendingPathComponent("wave31", isDirectory: true))
                try EvidenceMotionExporter.renderAll(to: dir.appendingPathComponent("motion", isDirectory: true))
            }),
            ("--render-evidence-wave16b", EvidenceScreenshotExporter.renderWave16B),
            ("--render-evidence-wave67", EvidenceScreenshotExporter.renderWave67),
            ("--render-evidence-wave68", EvidenceScreenshotExporter.renderWave68),
            ("--render-evidence-wave69", EvidenceScreenshotExporter.renderWave69),
            ("--render-evidence-wave77", EvidenceScreenshotExporter.renderWave77),
            ("--render-evidence-wave78", EvidenceScreenshotExporter.renderWave78),
            ("--render-evidence-v1", EvidenceScreenshotExporter.renderV1)
        ]
        for (flag, render) in evidenceJobs {
            if let idx = args.firstIndex(of: flag), idx + 1 < args.count {
                let outputDir = URL(fileURLWithPath: args[idx + 1], isDirectory: true)
                MainActor.assumeIsolated {
                    NSApplication.shared.setActivationPolicy(.prohibited)
                    do { try render(outputDir); Darwin.exit(0) }
                    catch { fputs("ERROR rendering \(flag): \(error)\n", stderr); Darwin.exit(1) }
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
            let defaultTokenPath = EmbeddedDaemonManager.defaultRuntimeDirectory()
                .appendingPathComponent("flx.token").path
            let client = UdsRpcClient(
                socketPath: explicitSocket,
                tokenFilePath: env["FLX_TOKEN_FILE"] ?? defaultTokenPath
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

/// AppKit delegate ensuring zero-FOUC launch, single-authority Dock icon theme sync,
/// Dock click Youkun micro-motion, and clean system proxy restore on quit.
@MainActor
final class FlxAppDelegate: NSObject, NSApplicationDelegate {
    static weak var sharedThemeController: ThemeController?
    static var shouldQuitOnLastWindowClose: Bool = false

    private var appearanceObservation: NSKeyValueObservation?
    private var systemThemeObserver: NSObjectProtocol?
    private var themeChangeCancellable: AnyCancellable?

    func syncAuthoritativeDockIcon(force: Bool = false) {
        if let themeController = Self.sharedThemeController {
            let targetAppearance = themeController.preference.windowAppearance
            if NSApp?.appearance != targetAppearance {
                NSApp?.appearance = targetAppearance
            }
            let liveSys = SystemAppearanceResolver.currentAppearance()
            if themeController.systemAppearance != liveSys {
                themeController.updateSystemAppearance(liveSys)
            }
            _ = FlxRuntimeAppIconSync.shared.sync(for: themeController.resolvedTheme, force: force)
        } else {
            _ = FlxRuntimeAppIconSync.shared.sync(for: SystemAppearanceResolver.currentTheme(), force: force)
        }
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.setActivationPolicy(.regular)
        installAppearanceObservers()
        syncAuthoritativeDockIcon(force: true)
        FlxDockMotionPlayer.shared.playIfAllowed(for: FlxRuntimeAppIconSync.shared.dockIconTheme)
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        syncAuthoritativeDockIcon(force: false)
        FlxDockMotionPlayer.shared.playIfAllowed(for: FlxRuntimeAppIconSync.shared.dockIconTheme)
        return true
    }

    func applicationWillTerminate(_ notification: Notification) {
        appearanceObservation?.invalidate()
        appearanceObservation = nil
        if let obs = systemThemeObserver {
            DistributedNotificationCenter.default().removeObserver(obs)
            systemThemeObserver = nil
        }
        themeChangeCancellable?.cancel()
        themeChangeCancellable = nil
        EmbeddedDaemonHolder.shared.shutdownAndRestoreSysProxy()
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        Self.shouldQuitOnLastWindowClose
    }

    private func installAppearanceObservers() {
        appearanceObservation?.invalidate()
        appearanceObservation = NSApp?.observe(\.effectiveAppearance, options: [.new]) { [weak self] _, _ in
            Task { @MainActor [weak self] in
                self?.syncAuthoritativeDockIcon(force: false)
            }
        }
        if systemThemeObserver == nil {
            systemThemeObserver = DistributedNotificationCenter.default().addObserver(
                forName: Notification.Name("AppleInterfaceThemeChangedNotification"),
                object: nil,
                queue: .main
            ) { [weak self] _ in
                Task { @MainActor [weak self] in
                    self?.syncAuthoritativeDockIcon(force: false)
                }
            }
        }
        if let tc = Self.sharedThemeController {
            themeChangeCancellable?.cancel()
            themeChangeCancellable = tc.objectWillChange.sink { [weak self] _ in
                Task { @MainActor [weak self] in
                    self?.syncAuthoritativeDockIcon(force: false)
                }
            }
        }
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
        let initialAppearance = SystemAppearanceResolver.currentAppearance(app: NSApp)

        let rpcClient = EmbeddedDaemonHolder.shared.bootstrapIfBundled()
        let prefsStore = SovereignPrefsStore()
        #if !FLX_LEAN_RELEASE
        let brainStore: SovereignBrainStore? = SovereignBrainStore()
        #else
        let brainStore: SovereignBrainStore? = nil
        #endif
        let theme = ThemeController(
            systemAppearance: initialAppearance,
            initialPreference: prefsStore.hasLoadedFile ? prefsStore.current.themePreference : nil
        )
        FlxAppDelegate.sharedThemeController = theme
        FlxDockMotionPlayer.shared.setLiveThemeResolver { [weak theme] in
            theme?.resolvedTheme ?? SystemAppearanceResolver.currentTheme()
        }
        if let app = NSApp {
            app.appearance = theme.preference.windowAppearance
            _ = FlxRuntimeAppIconSync.shared.sync(for: theme.resolvedTheme, force: true)
        }
        let locales = GlobalLocaleStore(
            deferArchiveLoad: true,
            initialPreference: prefsStore.hasLoadedFile ? prefsStore.current.language : nil
        )
        let vm = AppViewModel(
            transport: rpcClient,
            themeController: theme,
            localeStore: locales,
            sovereignPrefsStore: prefsStore,
            sovereignBrainStore: brainStore
        )
        // Defer non-critical first-frame work (network wake observer, SMAppService status,
        // 200-locale LZMA archive hydration, sovereign prefs/brain hot sync) after first frame paints.
        // Authoritative Dock icon sync + cold-start motion run in applicationDidFinishLaunching.
        Task { @MainActor [weak vm, weak locales] in
            locales?.prewarmArchiveInBackground()
            vm?.startNetworkWakeObserver()
            vm?.syncLaunchAtLoginStatus()
            vm?.startPermissionCenter()
            vm?.startSovereignPrefsSync()
            #if !FLX_LEAN_RELEASE
            vm?.startSovereignBrainSync()
            #endif
        }
        EmbeddedDaemonHolder.shared.registerTerminationCleanup { [weak vm] in
            let cleanup: @MainActor () -> Void = {
                vm?.stopNetworkWakeObserver(); vm?.stopPermissionCenter(); vm?.stopSovereignPrefsSync()
                #if !FLX_LEAN_RELEASE
                vm?.stopSovereignBrainSync()
                #endif
            }
            if Thread.isMainThread { MainActor.assumeIsolated(cleanup) } else { Task { @MainActor in cleanup() } }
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
        .defaultSize(width: 900, height: 600)
        .commands {
            CommandGroup(replacing: .appSettings) {
                Button(localeStore.ui(_Uk.nav_settings)) {
                    viewModel.openSettings(section: viewModel.activeSettingsSection)
                    if viewModel.releaseScope == .v1 {
                        openWindow(id: "main")
                    } else {
                        openWindow(id: "settings")
                    }
                    NSApp.activate(ignoringOtherApps: true)
                }
                .keyboardShortcut(",", modifiers: [.command])
            }

            CommandMenu("flx") {
                Button(localeStore.ui(_Uk.iceberg_cmdk_menu_title)) {
                    viewModel.toggleCommandPalette()
                }
                .keyboardShortcut("k", modifiers: [.command])

                Button(V1Copy.t(localeStore, "切换侧边栏")) {
                    viewModel.v1State.sidebarToggleNonce &+= 1
                    viewModel.v1State.notifyChange()
                }
                .keyboardShortcut("\\", modifiers: [.command])

                Button(localeStore.ui(_Uk.add_title)) {
                    viewModel.isAddSheetPresented = true
                }
                .keyboardShortcut("i", modifiers: [.command])

                Button(localeStore.ui(_Uk.action_speed_test)) {
                    Task { await viewModel.testLatency() }
                }
                .keyboardShortcut("t", modifiers: [.command])

                #if !FLX_LEAN_RELEASE
                if viewModel.releaseScope.showsLiveConnections {
                    Button(localeStore.ui("liveconn.open_entry")) { viewModel.openLiveConnectionsSheet() }
                        .keyboardShortcut("l", modifiers: [.command, .shift])
                }
                #endif
            }
        }

        #if !FLX_LEAN_RELEASE
        Window(localeStore.ui(_Uk.settings_title), id: "settings") {
            SettingsWindowContent(
                viewModel: viewModel, themeController: themeController, localeStore: localeStore,
                openMainWindow: { openWindow(id: "main"); NSApp.activate(ignoringOtherApps: true) }
            )
        }
        .windowStyle(.hiddenTitleBar)
        .defaultSize(width: 760, height: 520)
        #endif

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
            .onAppear { FlxYoukunMotion.runOnce(slot: 2) { p, _ in menuBarMotionProgress = p } }
        } label: {
            HStack(spacing: 4) {
                Image(nsImage: FlxYoukunMark.makeMenuBarTemplateImage(active: viewModel.isProtectedActive, progress: menuBarMotionProgress))
                if viewModel.v1State.wave2b.showMenuBarLiveSpeed && viewModel.isProtectedActive {
                    Text(TrafficFormatter.formatSpeed(viewModel.trafficStats.downBps))
                        .font(.system(size: 11, weight: .medium).monospacedDigit())
                }
            }
        }
        .menuBarExtraStyle(.window)
    }
}
