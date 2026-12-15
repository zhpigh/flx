// SPDX-License-Identifier: Apache-2.0

import AppKit
import Combine
import Darwin
import FlxClientCore
import Foundation
import SwiftUI

/// Non-interactive read-only cold-start and resident memory benchmark (`--bench-startup-json`).
/// Launches the real signed `FlxMacApp` process with `.prohibited` activation policy so it never
/// steals focus, pops up a window, mutates host state, or leaves residual processes.
@MainActor
enum StartupBenchmark {
    struct Metrics: Encodable {
        let ok: Bool
        let startupMs: Double
        let rssKb: UInt64
        let rssMb: Double
        let physFootprintKb: UInt64
        let physFootprintMb: Double
        let inspectorDeferred: Bool
        let menuBarReady: Bool
        let observableReactive: Bool
        let localesLoaded: Int
        let activeLocale: String
        let theme: String

        enum CodingKeys: String, CodingKey {
            case ok
            case startupMs = "startup_ms"
            case rssKb = "rss_kb"
            case rssMb = "rss_mb"
            case physFootprintKb = "phys_footprint_kb"
            case physFootprintMb = "phys_footprint_mb"
            case inspectorDeferred = "inspector_deferred"
            case menuBarReady = "menu_bar_ready"
            case observableReactive = "observable_reactive"
            case localesLoaded = "locales_loaded"
            case activeLocale = "active_locale"
            case theme
        }
    }

    static func runAndExit(entryNanos: UInt64) -> Never {
        let app = NSApplication.shared
        app.setActivationPolicy(.prohibited)

        let initialAppearance = WindowZeroFoucHelper.Coordinator.resolveSystemAppearance(app.effectiveAppearance)
        let theme = ThemeController(systemAppearance: initialAppearance)
        let locales = GlobalLocaleStore()
        let vm = AppViewModel(
            transport: StaticNoopTransport(),
            themeController: theme,
            localeStore: locales
        )

        // Initialize the real menu bar status item + lightweight Connect first-screen views
        // without constructing Advanced disclosure content or CoreImage QR contexts.
        let statusItem = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
        let symbol = NSImage(systemSymbolName: "shield", accessibilityDescription: "flx")
        symbol?.isTemplate = true
        statusItem.button?.image = symbol
        let menuBarReady = statusItem.button != nil

        _ = ConnectView(
            viewModel: vm,
            themeController: theme,
            localeStore: locales,
            middleColumnWidth: .constant(246)
        )
        _ = MenuBarPopoverView(
            viewModel: vm,
            themeController: theme,
            localeStore: locales,
            openMainWindow: {}
        )

        let elapsedNanos = DispatchTime.now().uptimeNanoseconds &- entryNanos
        let startupMs = (Double(elapsedNanos) / 1_000_000.0 * 100.0).rounded() / 100.0
        let (rssBytes, footprintBytes) = readMachMemoryBytes()

        NSStatusBar.system.removeStatusItem(statusItem)

        let rssKb = rssBytes / 1024
        let footprintKb = footprintBytes / 1024
        let deferred = !vm.advancedExpanded && !vm.isPairSheetPresented

        // Verify Combine ObservableObject @Published reflection metadata is intact in the release Mach-O.
        let probeVm = AppViewModel(
            transport: StaticNoopTransport(),
            themeController: theme,
            localeStore: locales
        )
        var publishedChangeCount = 0
        let cancellable = probeVm.objectWillChange.sink {
            publishedChangeCount += 1
        }
        probeVm.connectionPhase = .connected
        probeVm.activePage = .connect
        cancellable.cancel()
        let observableReactive = publishedChangeCount >= 2

        let metrics = Metrics(
            ok: menuBarReady && deferred && observableReactive && rssKb > 0,
            startupMs: startupMs,
            rssKb: rssKb,
            rssMb: (Double(rssKb) / 1024.0 * 100.0).rounded() / 100.0,
            physFootprintKb: footprintKb,
            physFootprintMb: (Double(footprintKb) / 1024.0 * 100.0).rounded() / 100.0,
            inspectorDeferred: deferred,
            menuBarReady: menuBarReady,
            observableReactive: observableReactive,
            localesLoaded: locales.entries.count,
            activeLocale: locales.activeLocale,
            theme: theme.resolvedTheme.rawValue
        )

        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        if let data = try? encoder.encode(metrics),
           let line = String(data: data, encoding: .utf8) {
            print(line)
            fflush(stdout)
            Darwin.exit(metrics.ok ? 0 : 1)
        }
        fputs("ERROR: failed to encode startup benchmark JSON\n", stderr)
        Darwin.exit(1)
    }

    private static func readMachMemoryBytes() -> (resident: UInt64, physFootprint: UInt64) {
        var basicInfo = mach_task_basic_info()
        var basicCount = mach_msg_type_number_t(
            MemoryLayout<mach_task_basic_info>.size / MemoryLayout<natural_t>.size
        )
        let basicKr = withUnsafeMutablePointer(to: &basicInfo) { ptr in
            ptr.withMemoryRebound(to: integer_t.self, capacity: Int(basicCount)) { intPtr in
                task_info(mach_task_self_, task_flavor_t(MACH_TASK_BASIC_INFO), intPtr, &basicCount)
            }
        }
        let resident = (basicKr == KERN_SUCCESS) ? UInt64(basicInfo.resident_size) : 0

        var vmInfo = task_vm_info_data_t()
        var vmCount = mach_msg_type_number_t(
            MemoryLayout<task_vm_info_data_t>.size / MemoryLayout<natural_t>.size
        )
        let vmKr = withUnsafeMutablePointer(to: &vmInfo) { ptr in
            ptr.withMemoryRebound(to: integer_t.self, capacity: Int(vmCount)) { intPtr in
                task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), intPtr, &vmCount)
            }
        }
        let footprint = (vmKr == KERN_SUCCESS) ? UInt64(vmInfo.phys_footprint) : resident
        return (resident, footprint)
    }
}
