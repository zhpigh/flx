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
    private static func deltaMs(_ start: UInt64, _ end: UInt64) -> Double {
        (Double(end &- start) / 1_000_000.0 * 100.0).rounded() / 100.0
    }

    private static func jsonString(_ raw: String) -> String {
        let escaped = raw
            .replacingOccurrences(of: "\\", with: "\\\\")
            .replacingOccurrences(of: "\"", with: "\\\"")
        return "\"\(escaped)\""
    }

    static func runAndExit(entryNanos: UInt64) -> Never {
        let app = NSApplication.shared
        app.setActivationPolicy(.prohibited)
        let tApp = DispatchTime.now().uptimeNanoseconds

        let defaultsStyle = UserDefaults.standard.string(forKey: "AppleInterfaceStyle")
        let initialAppearance: EffectiveAppearance = (defaultsStyle == "Dark") ? .dark : .light
        let theme = ThemeController(systemAppearance: initialAppearance)
        let tTheme = DispatchTime.now().uptimeNanoseconds

        let locales = GlobalLocaleStore(deferArchiveLoad: true)
        let tLocales = DispatchTime.now().uptimeNanoseconds

        let vm = AppViewModel(
            transport: StaticNoopTransport(),
            themeController: theme,
            localeStore: locales
        )
        let tVm = DispatchTime.now().uptimeNanoseconds

        let statusItem = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
        let tStatus = DispatchTime.now().uptimeNanoseconds
        let symbol = FlxYoukunMark.makeMenuBarTemplateImage(active: true)
        statusItem.button?.image = symbol
        let menuBarReady = statusItem.button != nil
        let tSymbol = DispatchTime.now().uptimeNanoseconds

        #if FLX_LEAN_RELEASE
        _ = HomeOverviewView(
            viewModel: vm,
            themeController: theme,
            localeStore: locales
        )
        #else
        _ = ConnectView(
            viewModel: vm,
            themeController: theme,
            localeStore: locales,
            middleColumnWidth: .constant(246)
        )
        #endif
        _ = MenuBarPopoverView(
            viewModel: vm,
            themeController: theme,
            localeStore: locales,
            openMainWindow: {}
        )
        let tViews = DispatchTime.now().uptimeNanoseconds

        let startupMs = deltaMs(entryNanos, tViews)
        let appInitMs = deltaMs(entryNanos, tApp)
        let themeMs = deltaMs(tApp, tTheme)
        let localesMs = deltaMs(tTheme, tLocales)
        let viewModelMs = deltaMs(tLocales, tVm)
        let statusItemMs = deltaMs(tVm, tStatus)
        let symbolMs = deltaMs(tStatus, tSymbol)
        let viewsMs = deltaMs(tSymbol, tViews)
        let (rssBytes, footprintBytes) = readMachMemoryBytes()

        NSStatusBar.system.removeStatusItem(statusItem)
        locales.ensureFullArchiveLoaded()

        let rssKb = rssBytes / 1024
        let footprintKb = footprintBytes / 1024
        let rssMb = (Double(rssKb) / 1024.0 * 100.0).rounded() / 100.0
        let footprintMb = (Double(footprintKb) / 1024.0 * 100.0).rounded() / 100.0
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
        let ok = menuBarReady && deferred && observableReactive && rssKb > 0

        let phasesJson = "{\"app_init_ms\":\(appInitMs),\"locales_ms\":\(localesMs),\"status_item_ms\":\(statusItemMs),\"symbol_ms\":\(symbolMs),\"theme_ms\":\(themeMs),\"view_model_ms\":\(viewModelMs),\"views_ms\":\(viewsMs)}"
        let line = "{\"active_locale\":\(jsonString(locales.activeLocale)),\"inspector_deferred\":\(deferred),\"locales_loaded\":\(locales.entries.count),\"menu_bar_ready\":\(menuBarReady),\"observable_reactive\":\(observableReactive),\"ok\":\(ok),\"phases_ms\":\(phasesJson),\"phys_footprint_kb\":\(footprintKb),\"phys_footprint_mb\":\(footprintMb),\"rss_kb\":\(rssKb),\"rss_mb\":\(rssMb),\"startup_ms\":\(startupMs),\"theme\":\(jsonString(theme.resolvedTheme.rawValue))}"
        print(line)
        fflush(stdout)
        Darwin.exit(ok ? 0 : 1)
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
