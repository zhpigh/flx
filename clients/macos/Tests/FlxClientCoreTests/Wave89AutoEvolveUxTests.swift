// SPDX-License-Identifier: Apache-2.0

import XCTest
@testable import FlxClientCore

private final class Wave89AutoEvolveTransport: FlxRpcTransport, @unchecked Sendable {
    var legacyDaemonMode: Bool = false
    var evolveEnabled: Bool = true
    var evolveEntries: [[String: JSONValue]] = [
        [
            "target": .string("api.github.com"),
            "best_exit": .string("JP-Tokyo-01"),
            "ladder_tier": .string("L2"),
            "ttfb_ms": .int(42),
            "loss_bps": .int(0),
            "rst_count": .int(0)
        ],
        [
            "target": .string("cdn.openai.com"),
            "best_exit": .string("US-West-02"),
            "ladder_tier": .string("L1"),
            "ttfb_ms": .int(0),
            "loss_bps": .int(15),
            "rst_count": .int(1)
        ],
        [
            "target": .string("registry.npmjs.org"),
            "best_exit": .string("SG-Edge-03"),
            "ladder_tier": .string("L2"),
            "ttfb_ms": .int(88),
            "loss_bps": .int(0),
            "rst_count": .int(0)
        ],
        [
            "target": .string("storage.googleapis.com"),
            "best_exit": .string("HK-Core-04"),
            "ladder_tier": .string("L3"),
            "ttfb_ms": .int(61),
            "loss_bps": .int(0),
            "rst_count": .int(0)
        ]
    ]
    var resetCallCount: Int = 0
    var statusCallCount: Int = 0

    func call(method: String, params: JSONValue, locale: String?) async -> ResponseEnvelope {
        let loc = locale ?? "zh-Hans"
        switch method {
        case "route.evolve_status":
            statusCallCount += 1
            if legacyDaemonMode {
                return makeEnvelope(ok: false, code: .notFound, facts: .object([:]), locale: loc, key: "err.not_found", msg: "unknown method: route.evolve_status")
            }
            return makeEnvelope(
                ok: true,
                code: .ok,
                facts: .object([
                    "enabled": .bool(evolveEnabled),
                    "strict_hold": .bool(true),
                    "entry_count": .int(Int64(evolveEntries.count)),
                    "preferences": .array(evolveEntries.map { .object($0) })
                ]),
                locale: loc,
                key: "ok.evolve_status",
                msg: "ok"
            )
        case "route.evolve_reset":
            resetCallCount += 1
            if legacyDaemonMode {
                return makeEnvelope(ok: false, code: .notFound, facts: .object([:]), locale: loc, key: "err.not_found", msg: "unknown method: route.evolve_reset")
            }
            let cleared = evolveEntries.count
            evolveEntries = []
            return makeEnvelope(
                ok: true,
                code: .ok,
                facts: .object([
                    "state_version": .int(2),
                    "target": .null,
                    "cleared_count": .int(Int64(cleared)),
                    "remaining_count": .int(0),
                    "reset_all": .bool(true)
                ]),
                locale: loc,
                key: "ok.evolve_reset",
                msg: "cleared"
            )
        case "rules.list":
            return makeEnvelope(
                ok: true,
                code: .ok,
                facts: .object([
                    "rules": .array([]),
                    "service_packs": .array([]),
                    "region_groups": .array([]),
                    "node_policies": .object([:])
                ]),
                locale: loc,
                key: "ok.rules",
                msg: "ok"
            )
        default:
            return makeEnvelope(ok: false, code: .notFound, facts: .object([:]), locale: loc, key: "err.not_found", msg: "unknown method")
        }
    }

    private func makeEnvelope(
        ok: Bool, code: ResponseCode, facts: JSONValue, locale: String, key: String, msg: String
    ) -> ResponseEnvelope {
        ResponseEnvelope(
            ok: ok, code: code, stepId: nil, retryable: false, facts: facts,
            activeLocale: locale, direction: .ltr, messageKey: key, params: [:],
            message: msg, nextAction: nil, diagnostic: nil
        )
    }
}

final class Wave89AutoEvolveUxTests: XCTestCase {
    private func makeDefaults() -> UserDefaults {
        let suite = "flx.wave89.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite) ?? .standard
        defaults.removePersistentDomain(forName: suite)
        return defaults
    }

    private func macosRoot() -> URL {
        URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
    }

    // 1. Decode `route.evolve_status`, enforce top-3 display cap, and guard zero fake `0 ms`.
    @MainActor
    func testAutoEvolveStatusDecodeTopThreeAndZeroFakeZeroMsGuard() async throws {
        let transport = Wave89AutoEvolveTransport()
        let store = GlobalLocaleStore(defaults: makeDefaults(), preferredLanguages: ["zh-Hans"], initialPreference: "zh-CN")
        let vm = AppViewModel(transport: transport, localeStore: store, nodeOverrideDefaults: makeDefaults())

        await vm.refreshAutoEvolveStatus()
        XCTAssertEqual(transport.statusCallCount, 1)
        let snap = try XCTUnwrap(vm.autoEvolveStatus)
        XCTAssertTrue(snap.enabled)
        XCTAssertTrue(snap.shouldDisplayCard)
        XCTAssertEqual(snap.entries.count, 4)
        XCTAssertEqual(snap.displayedEntries.count, 3)
        XCTAssertEqual(snap.overflowEntryCount, 1)

        // Positive TTFB formats cleanly; 0 ms / unmeasured strictly renders "—" (zero fake 0 ms)
        XCTAssertEqual(snap.entries[0].target, "api.github.com")
        XCTAssertEqual(snap.entries[0].bestExit, "JP-Tokyo-01")
        XCTAssertEqual(snap.entries[0].ladderTier, "L2")
        XCTAssertEqual(snap.entries[0].formattedTtfbText, "42 ms")

        XCTAssertEqual(snap.entries[1].target, "cdn.openai.com")
        XCTAssertNil(snap.entries[1].ttfbMs, "0 ms must normalize to nil")
        XCTAssertEqual(snap.entries[1].formattedTtfbText, "—", "0 ms must never render fake 0 ms")
        XCTAssertEqual(snap.entries[1].lossBps, 15)
        XCTAssertEqual(snap.entries[1].rstCount, 1)

        // Direct model guard for nil/0/positive
        XCTAssertEqual(AutoEvolveRouteEntry(target: "a.com", bestExit: "JP", ttfbMs: 0).formattedTtfbText, "—")
        XCTAssertEqual(AutoEvolveRouteEntry(target: "a.com", bestExit: "JP", ttfbMs: nil).formattedTtfbText, "—")
        XCTAssertEqual(AutoEvolveRouteEntry(target: "a.com", bestExit: "JP", ttfbMs: 1).formattedTtfbText, "1 ms")

        // Real Wave 89B daemon wire shape (`preferences`) and legacy `entries` fallback both decode.
        let daemonWire = AutoEvolveStatusSnapshot(json: .object([
            "enabled": .bool(true),
            "strict_hold": .bool(true),
            "entry_count": .int(1),
            "preferences": .array([
                .object([
                    "target": .string("api.openai.com"),
                    "best_exit": .string("jp-reality"),
                    "ladder_tier": .string("stealth_tcp_utls"),
                    "score": .int(9800),
                    "ttfb_ms": .int(77),
                    "loss_bps": .int(0),
                    "rst_count": .int(0),
                    "sample_count": .int(5)
                ])
            ])
        ]))
        XCTAssertEqual(daemonWire?.entries.count, 1)
        XCTAssertEqual(daemonWire?.entries.first?.target, "api.openai.com")
        XCTAssertEqual(daemonWire?.entries.first?.bestExit, "jp-reality")
        XCTAssertEqual(daemonWire?.entries.first?.ladderTier, "stealth_tcp_utls")
        XCTAssertEqual(daemonWire?.entries.first?.formattedTtfbText, "77 ms")

        let legacyWire = AutoEvolveStatusSnapshot(json: .object([
            "enabled": .bool(true),
            "entries": .array([
                .object(["target": .string("example.com"), "best_exit": .string("us-1"), "ttfb_ms": .int(33)])
            ])
        ]))
        XCTAssertEqual(legacyWire?.entries.count, 1)
        XCTAssertEqual(legacyWire?.entries.first?.target, "example.com")
    }

    // 2. One-click reset (`route.evolve_reset`) clears learned state cleanly and collapses card.
    @MainActor
    func testOneClickResetClearsLearnedEntriesAndCollapsesCard() async throws {
        let transport = Wave89AutoEvolveTransport()
        let store = GlobalLocaleStore(defaults: makeDefaults(), preferredLanguages: ["zh-Hans"], initialPreference: "zh-CN")
        let vm = AppViewModel(transport: transport, localeStore: store, nodeOverrideDefaults: makeDefaults())

        await vm.refreshRules()
        XCTAssertEqual(vm.autoEvolveStatus?.entries.count, 4)
        XCTAssertEqual(vm.autoEvolveStatus?.shouldDisplayCard, true)

        let didReset = await vm.resetAutoEvolveLearning()
        XCTAssertTrue(didReset)
        XCTAssertEqual(transport.resetCallCount, 1)
        XCTAssertEqual(vm.autoEvolveStatus?.enabled, true)
        XCTAssertEqual(vm.autoEvolveStatus?.entries.isEmpty, true)
        XCTAssertEqual(vm.autoEvolveStatus?.shouldDisplayCard, false)
        XCTAssertFalse(vm.isRuleFeedbackError)
        XCTAssertEqual(vm.ruleFeedbackMessage, store.ui("rules.evolve_reset_done"))
    }

    // 3. Legacy daemon returning NOT_FOUND / unknown method degrades silently with zero errors or toasts.
    @MainActor
    func testLegacyDaemonUnknownMethodSilentlyDegradesWithZeroErrors() async {
        let transport = Wave89AutoEvolveTransport()
        transport.legacyDaemonMode = true
        let store = GlobalLocaleStore(defaults: makeDefaults(), preferredLanguages: ["en"], initialPreference: "en")
        let vm = AppViewModel(transport: transport, localeStore: store, nodeOverrideDefaults: makeDefaults())

        await vm.refreshAutoEvolveStatus()
        XCTAssertNil(vm.autoEvolveStatus)
        XCTAssertNil(vm.lastEnvelope, "Silent status probe must not pollute lastEnvelope on legacy daemon")
        XCTAssertNil(vm.activeToast)
        XCTAssertNil(vm.ruleFeedbackMessage)

        let didReset = await vm.resetAutoEvolveLearning()
        XCTAssertFalse(didReset)
        XCTAssertNil(vm.autoEvolveStatus)
        XCTAssertNil(vm.activeToast)
        XCTAssertNil(vm.ruleFeedbackMessage)
    }

    // 4. 12-locale copy parity, static redlines (<=400 lines, 0 force-unwraps, Home 3-card & nav).
    @MainActor
    func testWave89TwelveLocaleCopyParityAndStaticRedlines() throws {
        let locales = ["en", "zh-Hans", "zh-Hant", "ja", "ko", "fr", "de", "es", "pt", "ru", "ar", "hi"]
        let keys = UiCopyCatalogWave89.allEnglishKeys
        XCTAssertEqual(keys.count, 5, "Expected 5 Wave 89C copy keys")
        for loc in locales {
            let store = GlobalLocaleStore(defaults: makeDefaults(), preferredLanguages: [loc], initialPreference: loc)
            for key in keys {
                XCTAssertTrue(UiCopyCatalog.hasDirectTranslation(key: key, locale: loc), "Missing \(loc) copy for \(key)")
                let text = store.ui(key, "count", "3")
                XCTAssertFalse(text.isEmpty, "Empty copy for \(loc):\(key)")
                XCTAssertNotEqual(text, key, "Fallback raw key for \(loc):\(key)")
                XCTAssertFalse(text.contains("{count}"), "Uninterpolated placeholder in \(loc):\(key)")
            }
        }

        let root = macosRoot()
        let rulesSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/RulesPageView.swift"), encoding: .utf8)
        XCTAssertTrue(rulesSrc.contains("autoEvolveSummaryCard"))
        XCTAssertTrue(rulesSrc.contains("rules.evolve_human_priority"))
        XCTAssertTrue(rulesSrc.contains("rules.evolve_reset_btn"))
        XCTAssertLessThanOrEqual(rulesSrc.components(separatedBy: "\n").count, 400)

        let modelSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxClientCore/Wave89AutoEvolveModels.swift"), encoding: .utf8)
        XCTAssertLessThanOrEqual(modelSrc.components(separatedBy: "\n").count, 400)

        let homeSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/HomeOverviewView.swift"), encoding: .utf8)
        XCTAssertFalse(homeSrc.contains("quickNodesCard"))
        XCTAssertEqual(AppPage.sidebarPrimaryPages, [.home, .connect, .rules, .devices])
    }
}
