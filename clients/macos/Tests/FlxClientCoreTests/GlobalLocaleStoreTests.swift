// SPDX-License-Identifier: Apache-2.0

import Foundation
import XCTest
@testable import FlxClientCore

@MainActor
final class GlobalLocaleStoreTests: XCTestCase {
    private func makeIsolatedDefaults() -> UserDefaults {
        let suite = "dev.flx.tests.locale.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defaults.removePersistentDomain(forName: suite)
        return defaults
    }

    func testManifest200LocalesAndAll26PacksLoad() {
        let store = GlobalLocaleStore(
            defaults: makeIsolatedDefaults(),
            preferredLanguages: ["en-US"]
        )
        XCTAssertEqual(store.entries.count, 200, "Expected 200 global locales from locales/manifest.json")

        let loaded = store.loadAllBundledPacks()
        XCTAssertEqual(loaded.count, 26, "Expected all 26 Tier-1/2 packs to load cleanly")
        for code in loaded {
            let dict = store.loadedPacks[code]
            XCTAssertNotNil(dict)
            XCTAssertGreaterThanOrEqual(dict?.count ?? 0, 40, "Pack \(code) should have full keys")
        }
    }

    func testExplicitFallbackChainTraditionalChineseNeverFallsBackToSimplified() {
        let store = GlobalLocaleStore(
            defaults: makeIsolatedDefaults(),
            preferredLanguages: ["en-US"]
        )

        for tag in ["zh-TW", "zh-HK", "zh-MO", "zh-Hant-TW", "zh-Hant-HK"] {
            let chain = store.fallbackChain(for: tag)
            XCTAssertTrue(chain.contains("zh-Hant"), "Chain for \(tag) must contain zh-Hant: \(chain)")
            XCTAssertFalse(chain.contains("zh-Hans"), "Chain for \(tag) must NEVER contain zh-Hans: \(chain)")
            XCTAssertEqual(chain.last, "en")
        }

        store.setPreference("zh-TW")
        XCTAssertEqual(store.activeLocale, "zh-Hant")
        XCTAssertEqual(store.direction, .ltr)

        let translated = store.translate(key: "status.mode.rule")
        let zhHantExpected = store.loadedPacks["zh-Hant"]?["status.mode.rule"]
        let zhHansText = store.loadedPacks["zh-Hans"]?["status.mode.rule"]
        XCTAssertEqual(translated, zhHantExpected)
        XCTAssertNotEqual(translated, zhHansText)
    }

    func testArabicSaudiResolvesToArabicRtl() {
        let store = GlobalLocaleStore(
            defaults: makeIsolatedDefaults(),
            preferredLanguages: ["en-US"]
        )

        let chain = store.fallbackChain(for: "ar-SA")
        XCTAssertEqual(chain, ["ar-SA", "ar", "en"])

        store.setPreference("ar-SA")
        XCTAssertEqual(store.activeLocale, "ar")
        XCTAssertEqual(store.direction, .rtl)

        let translated = store.translate(key: "status.mode.global")
        XCTAssertEqual(translated, store.loadedPacks["ar"]?["status.mode.global"])
    }

    func testEndonymSearchAndFollowSystemDetection() {
        let store = GlobalLocaleStore(
            defaults: makeIsolatedDefaults(),
            preferredLanguages: ["ja-JP", "en-US"]
        )
        XCTAssertEqual(store.preference, "system")
        XCTAssertEqual(store.systemDetectedLocale, "ja-JP")
        XCTAssertEqual(store.activeLocale, "ja")
        XCTAssertEqual(store.detectedSystemEndonym, "日本語")

        // Search by native endonym, English name, and BCP-47 tag
        let byEndonym = store.searchLocales(query: "العربية")
        XCTAssertTrue(byEndonym.contains { $0.code == "ar" && $0.endonym == "العربية" })

        let byEnglish = store.searchLocales(query: "Japanese")
        XCTAssertTrue(byEnglish.contains { $0.code == "ja" && $0.endonym == "日本語" })

        let byCode = store.searchLocales(query: "zh-Hant")
        XCTAssertTrue(byCode.contains { $0.code == "zh-Hant" && $0.endonym == "繁體中文" })
    }

    func testPerKeyFallbackToEnglishAndPlaceholderInterpolation() {
        let store = GlobalLocaleStore(
            defaults: makeIsolatedDefaults(),
            preferredLanguages: ["en-US"]
        )
        // Register a partial pack missing most keys
        store.registerPack(code: "xx", dictionary: [
            "status.connected": "Custom v{version}"
        ])
        store.setPreference("xx")

        XCTAssertEqual(
            store.translate(key: "status.connected", params: ["version": "42"]),
            "Custom v42"
        )
        // Missing key in partial pack falls back cleanly to English with {var} interpolation
        XCTAssertEqual(
            store.translate(key: "diag.tcp_probe_ok", params: ["target": "1.1.1.1:443", "latency_ms": "19"]),
            "Reached 1.1.1.1:443 in 19 ms."
        )
    }

    func testEnvelopeRenderingInvariant() {
        let store = GlobalLocaleStore(
            defaults: makeIsolatedDefaults(),
            preferredLanguages: ["zh-Hans-CN"]
        )
        let backendChinese = ResponseEnvelope(
            ok: true,
            code: .ok,
            stepId: "status",
            retryable: false,
            facts: .object([:]),
            activeLocale: "zh-Hans",
            direction: .ltr,
            messageKey: "status.connected",
            params: ["version": "7"],
            message: "后端原样中文消息 v7",
            nextAction: nil,
            diagnostic: nil
        )
        // Matching locale renders backend localized string verbatim
        XCTAssertEqual(store.renderEnvelopeMessage(backendChinese), "后端原样中文消息 v7")

        // Switching UI language to English re-renders from {message_key, params}
        store.setPreference("en")
        XCTAssertEqual(store.renderEnvelopeMessage(backendChinese), "Connected to control plane at version 7.")
    }

    func testDeferredColdStartHydratesFullArchiveOnDemandWithZeroFouc() {
        let store = GlobalLocaleStore(
            defaults: makeIsolatedDefaults(),
            preferredLanguages: ["ar-SA"],
            deferArchiveLoad: true
        )
        // Cold-start path resolves locale, RTL direction, and UI copy immediately without full archive
        XCTAssertEqual(store.activeLocale, "ar")
        XCTAssertEqual(store.direction, .rtl)
        XCTAssertEqual(store.entries.count, 4)
        XCTAssertFalse(store.ui("nav.home").isEmpty)

        // On-demand search or explicit hydration expands cleanly to all 200 locales + 26 packs
        let results = store.searchLocales(query: "Japanese")
        XCTAssertTrue(results.contains { $0.code == "ja" && $0.endonym == "日本語" })
        XCTAssertEqual(store.entries.count, 200)
        XCTAssertEqual(store.loadAllBundledPacks().count, 26)
    }
}
