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

        // First failure enters .reconnecting (not .offline)
        await vm.refreshIfChanged()
        XCTAssertEqual(vm.connectionPhase, .reconnecting)

        // At 3.5 seconds, still within 4-second grace window
        currentNow = currentNow.addingTimeInterval(3.5)
        await vm.refreshIfChanged()
        XCTAssertEqual(vm.connectionPhase, .reconnecting)

        // At 4.1 seconds, transitions cleanly to .offline
        currentNow = currentNow.addingTimeInterval(0.6)
        await vm.refreshIfChanged()
        XCTAssertEqual(vm.connectionPhase, .offline)
    }

    func testInstantAutoSavePreferencesAndHumanPreemptionAndDiagnose() async throws {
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

        await vm.setThemePreference(.midnight)
        XCTAssertEqual(vm.themeController.preference, .midnight)
        XCTAssertEqual(vm.themeController.resolvedTheme, .midnight)
        XCTAssertEqual(vm.status?.theme, .midnight)
        XCTAssertEqual(vm.status?.effectiveTheme, .midnight)

        await vm.setThemePreference(.warmPaper)
        XCTAssertEqual(vm.themeController.preference, .warmPaper)
        XCTAssertEqual(vm.themeController.effectiveAppearance, .light)
        XCTAssertEqual(vm.status?.theme, .warmPaper)
        XCTAssertEqual(vm.status?.effectiveTheme, .warmPaper)

        await vm.setThemePreference(.highContrast)
        XCTAssertEqual(vm.themeController.preference, .highContrast)
        XCTAssertEqual(vm.themeController.effectiveAppearance, .dark)
        XCTAssertEqual(vm.status?.theme, .highContrast)
        XCTAssertEqual(vm.status?.effectiveTheme, .highContrast)

        await vm.setLocalePreference("ar-SA")
        XCTAssertEqual(vm.localeStore.direction, .rtl)
        XCTAssertEqual(vm.status?.locale, "ar-SA")

        await vm.runDiagnose(url: "https://api.anthropic.com")
        XCTAssertEqual(vm.lastDiagnoseReport?.probeOk, true)
        XCTAssertEqual(vm.lastDiagnoseReport?.latencyMs, 36)
    }

    func testIsoCodeExtractionUsesMonospaceAsciiCodesOnly() {
        XCTAssertEqual(AppViewModel.isoCode(for: "jp-tokyo-01"), "JP")
        XCTAssertEqual(AppViewModel.isoCode(for: "us-silicon-valley"), "US")
        XCTAssertEqual(AppViewModel.isoCode(for: "sg-edge-02"), "SG")
        XCTAssertEqual(AppViewModel.isoCode(for: "de-frankfurt"), "DE")
        XCTAssertEqual(AppViewModel.isoCode(for: "direct"), "DR")
    }

    func testColdStartDefersHeavyInspectorCollectionsUntilPanelOpens() async throws {
        let server = try TestUdsServer()
        defer { server.stop() }

        let defaults = makeIsolatedDefaults()
        let client = UdsRpcClient(socketPath: server.socketPath, tokenFilePath: server.tokenFilePath)
        let vm = AppViewModel(
            transport: client,
            themeController: ThemeController(defaults: defaults),
            localeStore: GlobalLocaleStore(defaults: defaults, preferredLanguages: ["en-US"])
        )

        XCTAssertFalse(vm.inspectorVisible, "Inspector must start deferred on cold launch")

        await vm.refreshIfChanged()
        XCTAssertEqual(server.callCount(for: "status"), 1)
        XCTAssertEqual(server.callCount(for: "nodes.list"), 1)
        XCTAssertEqual(server.callCount(for: "lease.list"), 0, "Empty leases should not trigger RPC on cold start")
        XCTAssertEqual(server.callCount(for: "isolated_proxy.list"), 0, "Empty proxies should not trigger RPC on cold start")
        XCTAssertEqual(server.callCount(for: "audit.list"), 0, "Audit collection must defer until inspector opens")
        XCTAssertEqual(server.callCount(for: "mesh.status"), 0, "Mesh status must defer until inspector opens")
        XCTAssertEqual(server.callCount(for: "liquid.status"), 0, "Liquid status must defer until inspector opens")

        // Opening the Audit tab lazily hydrates auditEntries exactly once for this state_version
        vm.inspectorVisible = true
        vm.activeInspectorTab = .audit
        await vm.hydrateActiveInspectorIfNeeded()
        XCTAssertEqual(server.callCount(for: "audit.list"), 1)

        // Second call at identical state_version must skip redundant fetch
        await vm.hydrateActiveInspectorIfNeeded()
        XCTAssertEqual(server.callCount(for: "audit.list"), 1)
    }
}
