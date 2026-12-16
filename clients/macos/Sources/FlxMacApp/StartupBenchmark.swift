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
        let phasesMs: PhaseBreakdown

        struct PhaseBreakdown: Encodable {
            let appInitMs: Double
            let themeMs: Double
            let localesMs: Double
            let viewModelMs: Double
            let statusItemMs: Double
            let symbolMs: Double
            let viewsMs: Double

            enum CodingKeys: String, CodingKey {
                case appInitMs = "app_init_ms"
                case themeMs = "theme_ms"
                case localesMs = "locales_ms"
                case viewModelMs = "view_model_ms"
                case statusItemMs = "status_item_ms"
                case symbolMs = "symbol_ms"
                case viewsMs = "views_ms"
            }
        }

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
            case phasesMs = "phases_ms"
        }
    }

    private static func deltaMs(_ start: UInt64, _ end: UInt64) -> Double {
        (Double(end &- start) / 1_000_000.0 * 100.0).rounded() / 100.0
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

        // Initialize the real menu bar status item + lightweight Connect first-screen views
        // without constructing Advanced disclosure content, SF Symbols catalog, or CoreImage QR.
        let statusItem = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
        let tStatus = DispatchTime.now().uptimeNanoseconds
        let symbol = makeTemplateShieldIcon()
        statusItem.button?.image = symbol
        let menuBarReady = statusItem.button != nil
        let tSymbol = DispatchTime.now().uptimeNanoseconds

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
        let tViews = DispatchTime.now().uptimeNanoseconds

        let startupMs = deltaMs(entryNanos, tViews)
        let phases = Metrics.PhaseBreakdown(
            appInitMs: deltaMs(entryNanos, tApp),
            themeMs: deltaMs(tApp, tTheme),
            localesMs: deltaMs(tTheme, tLocales),
            viewModelMs: deltaMs(tLocales, tVm),
            statusItemMs: deltaMs(tVm, tStatus),
            symbolMs: deltaMs(tStatus, tSymbol),
            viewsMs: deltaMs(tSymbol, tViews)
        )
        let (rssBytes, footprintBytes) = readMachMemoryBytes()

        NSStatusBar.system.removeStatusItem(statusItem)

        // Hydrate full 200-locale archive after first-frame timing (matches post-first-frame background prewarm).
        locales.ensureFullArchiveLoaded()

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
            theme: theme.resolvedTheme.rawValue,
            phasesMs: phases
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

    private static func makeTemplateShieldIcon() -> NSImage {
        let img = NSImage(size: NSSize(width: 16, height: 16), flipped: false) { rect in
            let p = NSBezierPath()
            p.move(to: NSPoint(x: rect.midX, y: rect.maxY - 1.5))
            p.line(to: NSPoint(x: rect.maxX - 2.5, y: rect.maxY - 4.0))
            p.line(to: NSPoint(x: rect.maxX - 2.5, y: rect.midY - 0.5))
            p.curve(
                to: NSPoint(x: rect.midX, y: rect.minY + 1.5),
                controlPoint1: NSPoint(x: rect.maxX - 2.5, y: rect.minY + 4.0),
                controlPoint2: NSPoint(x: rect.midX + 2.5, y: rect.minY + 2.2)
            )
            p.curve(
                to: NSPoint(x: rect.minX + 2.5, y: rect.midY - 0.5),
                controlPoint1: NSPoint(x: rect.midX - 2.5, y: rect.minY + 2.2),
                controlPoint2: NSPoint(x: rect.minX + 2.5, y: rect.minY + 4.0)
            )
            p.line(to: NSPoint(x: rect.minX + 2.5, y: rect.maxY - 4.0))
            p.close()
            p.lineWidth = 1.4
            NSColor.labelColor.setStroke()
            p.stroke()
            return true
        }
        img.isTemplate = true
        img.accessibilityDescription = "flx"
        return img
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
