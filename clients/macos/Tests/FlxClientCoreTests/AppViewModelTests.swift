// SPDX-License-Identifier: Apache-2.0

import Foundation
import XCTest
@testable import FlxClientCore

@MainActor
final class AppViewModelTests: XCTestCase {
    private func makeIsolatedDefaults() -> UserDefaults {
        let suite = "dev.flx.tests.vm.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defaults.removePersistentDomain(forName: suite)
        return defaults
    }

    func testStateVersionDeduplicationPreventsRedundantUiRefreshes() async throws {
        let server = try TestUdsServer()
        defer { server.stop() }

        let defaults = makeIsolatedDefaults()
        let client = UdsRpcClient(socketPath: server.socketPath, tokenFilePath: server.tokenFilePath)
        let vm = AppViewModel(
            transport: client,
            themeController: ThemeController(defaults: defaults),
            localeStore: GlobalLocaleStore(defaults: defaults, preferredLanguages: ["en-US"])
        )

        let first = await vm.refreshIfChanged()
        XCTAssertTrue(first)
        XCTAssertEqual(vm.connectionPhase, .connected)
        XCTAssertEqual(vm.lastRenderedStateVersion, 1)
        XCTAssertEqual(vm.uiRefreshCount, 1)

        // Second poll at identical state_version must skip UI refresh completely
        let second = await vm.refreshIfChanged()
        XCTAssertFalse(second)
        XCTAssertEqual(vm.uiRefreshCount, 1)

        // Mutating mode increments state_version -> triggers refresh
        await vm.setMode(.global)
        XCTAssertEqual(vm.status?.mode, .global)
        XCTAssertGreaterThan(vm.lastRenderedStateVersion, 1)
        XCTAssertGreaterThanOrEqual(vm.uiRefreshCount, 2)
    }

    func testOfflineFourSecondGraceDebounce() async {
        let defaults = makeIsolatedDefaults()
        var currentNow = Date(timeIntervalSince1970: 1_700_000_000)

        let deadClient = UdsRpcClient(
            socketPath: "/tmp/flx-dead-\(UUID().uuidString.prefix(8)).sock",
            tokenFilePath: nil,
            explicitToken: "none"
        )
        let vm = AppViewModel(
            transport: deadClient,
            themeController: ThemeController(defaults: defaults),
            localeStore: GlobalLocaleStore(defaults: defaults, preferredLanguages: ["en-US"]),
            offlineGraceSeconds: 4.0,
            nowProvider: { currentNow }
        )

        await vm.refreshIfChanged()
        XCTAssertEqual(vm.connectionPhase, .reconnecting)

        currentNow = currentNow.addingTimeInterval(3.5)
        await vm.refreshIfChanged()
        XCTAssertEqual(vm.connectionPhase, .reconnecting)

        currentNow = currentNow.addingTimeInterval(0.6)
        await vm.refreshIfChanged()
        XCTAssertEqual(vm.connectionPhase, .offline)
    }

    func testInstantAutoSavePreferencesAndHumanPreemption() async throws {
        let server = try TestUdsServer()
        defer { server.stop() }
        server.seedActiveAiGovernance()

        let defaults = makeIsolatedDefaults()
        let client = UdsRpcClient(socketPath: server.socketPath, tokenFilePath: server.tokenFilePath)
        let vm = AppViewModel(
            transport: client,
            themeController: ThemeController(defaults: defaults),
            localeStore: GlobalLocaleStore(defaults: defaults, preferredLanguages: ["en-US"])
        )

        await vm.refreshIfChanged()
        XCTAssertEqual(vm.totalActiveAiGovernanceCount, 2)

        await vm.preemptAiLeases()
        XCTAssertEqual(vm.totalActiveAiGovernanceCount, 0)

        await vm.setThemePreference(.dark)
        XCTAssertEqual(vm.themeController.preference, .dark)
        XCTAssertEqual(vm.themeController.resolvedTheme, .dark)
        XCTAssertEqual(vm.status?.theme, .dark)
        XCTAssertEqual(vm.status?.effectiveTheme, .dark)

        await vm.setThemePreference(.light)
        XCTAssertEqual(vm.themeController.preference, .light)
        XCTAssertEqual(vm.themeController.effectiveAppearance, .light)
        XCTAssertEqual(vm.status?.theme, .light)

        await vm.setThemePreference(.system)
        XCTAssertEqual(vm.themeController.preference, .system)
        XCTAssertEqual(vm.status?.theme, .system)

        await vm.setLocalePreference("ar-SA")
        XCTAssertEqual(vm.localeStore.direction, .rtl)
        XCTAssertEqual(vm.status?.locale, "ar-SA")
    }

    func testColdStartDefersSecondaryDevicesAndAdvancedCollections() async throws {
        let server = try TestUdsServer()
        defer { server.stop() }

        let defaults = makeIsolatedDefaults()
        let client = UdsRpcClient(socketPath: server.socketPath, tokenFilePath: server.tokenFilePath)
        let vm = AppViewModel(
            transport: client,
            themeController: ThemeController(defaults: defaults),
            localeStore: GlobalLocaleStore(defaults: defaults, preferredLanguages: ["en-US"])
        )

        XCTAssertEqual(vm.activePage, .connect)
        XCTAssertFalse(vm.advancedExpanded, "Advanced section must start collapsed on cold launch")

        await vm.refreshIfChanged()
        XCTAssertEqual(server.callCount(for: "status"), 1)
        XCTAssertEqual(server.callCount(for: "nodes.list"), 1)
        XCTAssertEqual(server.callCount(for: "lease.list"), 0)
        XCTAssertEqual(server.callCount(for: "isolated_proxy.list"), 0)
        XCTAssertEqual(server.callCount(for: "audit.list"), 0)
        XCTAssertEqual(server.callCount(for: "mesh.peers"), 0)
        XCTAssertEqual(server.callCount(for: "liquid.status"), 0)

        // Expanding Advanced inside Settings lazily hydrates audit.list once for this state_version
        vm.activePage = .settings
        vm.advancedExpanded = true
        await vm.hydrateSecondaryIfVisible()
        XCTAssertEqual(server.callCount(for: "audit.list"), 1)

        // Second call at identical state_version must skip redundant fetch
        await vm.hydrateSecondaryIfVisible()
        XCTAssertEqual(server.callCount(for: "audit.list"), 1)
    }
}
