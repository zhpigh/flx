// SPDX-License-Identifier: Apache-2.0

import Foundation
import XCTest
@testable import FlxClientCore

private struct DynamicI18nNoopTransport: FlxRpcTransport {
    func call(method: String, params: JSONValue, locale: String?) async -> ResponseEnvelope {
        ResponseEnvelope(
            ok: true, code: .ok, stepId: method, retryable: false, facts: .object([:]),
            activeLocale: locale ?? "en", direction: .ltr, messageKey: "ok",
            params: [:], message: "OK", nextAction: nil, diagnostic: nil
        )
    }
}

@MainActor
final class DynamicI18nPackTests: XCTestCase {
    private func makeDefaults() -> UserDefaults {
        let suite = "flx.dynamic.i18n.\(UUID().uuidString)"
        let d = UserDefaults(suiteName: suite) ?? .standard
        d.removePersistentDomain(forName: suite)
        return d
    }

    func testStartupSystemAutoFetchSucceedsCachesToDiskAndHotSwaps() async throws {
        let repoPacks = try XCTUnwrap(DynamicI18nPackStore.discoverRepoPacksDirectory())
        let cacheDir = FileManager.default.temporaryDirectory.appendingPathComponent("flx-dyn-ok-\(UUID().uuidString)", isDirectory: true)
        addTeardownBlock { try? FileManager.default.removeItem(at: cacheDir) }

        let packStore = DynamicI18nPackStore(cacheDirectory: cacheDir, baseURLs: [repoPacks.absoluteString])
        let store = GlobalLocaleStore(
            defaults: makeDefaults(),
            preferredLanguages: ["ja-JP"],
            deferArchiveLoad: true,
            packStore: packStore
        )

        // Default preference MUST stay `system`, and startup must immediately trigger fetch for ja
        XCTAssertEqual(store.preference, "system")
        XCTAssertEqual(store.activeCanonicalLanguageCode, "ja")
        XCTAssertEqual(store.loadingLanguageCode, "ja")
        XCTAssertTrue(store.isLoadingLanguagePack)
        // While loading, UI must render clean built-in English (zero Chinese leaks)
        XCTAssertEqual(V1Copy.t(store, "首页"), "Home")
        XCTAssertFalse(V1Copy.containsHan(V1Copy.t(store, "设置")))

        await store.waitForDynamicPackLoad()
        XCTAssertNil(store.loadingLanguageCode)
        XCTAssertFalse(store.isLoadingLanguagePack)
        XCTAssertEqual(V1Copy.t(store, "首页"), "ホーム")
        XCTAssertEqual(V1Copy.t(store, "设置"), "設定")
        XCTAssertTrue(FileManager.default.fileExists(atPath: cacheDir.appendingPathComponent("ja.json").path))

        // Second launch with cold in-memory cache loads synchronously from disk (< 2ms, zero loading spinner)
        packStore.clearMemoryCache()
        let store2 = GlobalLocaleStore(
            defaults: makeDefaults(),
            preferredLanguages: ["ja-JP"],
            deferArchiveLoad: true,
            packStore: packStore
        )
        XCTAssertNil(store2.loadingLanguageCode)
        XCTAssertEqual(V1Copy.t(store2, "首页"), "ホーム")
    }

    func testStartupAndManualLoadFailureSilentlyFallsBackToPureEnglishWithZeroToast() async throws {
        let cacheDir = FileManager.default.temporaryDirectory.appendingPathComponent("flx-dyn-fail-\(UUID().uuidString)", isDirectory: true)
        let badDir = FileManager.default.temporaryDirectory.appendingPathComponent("flx-dyn-bad-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: badDir, withIntermediateDirectories: true)
        try Data("not-valid-json{{{".utf8).write(to: badDir.appendingPathComponent("de.json"))
        addTeardownBlock {
            try? FileManager.default.removeItem(at: cacheDir)
            try? FileManager.default.removeItem(at: badDir)
        }

        // 1. Startup in `system` mode with OS locale `de-DE` hitting corrupt JSON -> 100% silent English fallback
        let packStore = DynamicI18nPackStore(
            cacheDirectory: cacheDir,
            baseURLs: [badDir.absoluteString, "http://127.0.0.1:1/unreachable"],
            requestTimeoutSeconds: 0.4
        )
        let store = GlobalLocaleStore(
            defaults: makeDefaults(),
            preferredLanguages: ["de-DE"],
            deferArchiveLoad: true,
            packStore: packStore
        )
        let vm = AppViewModel(transport: DynamicI18nNoopTransport(), localeStore: store)
        XCTAssertEqual(store.preference, "system")
        await store.waitForDynamicPackLoad()
        XCTAssertNil(store.loadingLanguageCode)
        XCTAssertNil(vm.activeToast, "Load failure MUST be 100% silent with zero error toast")
        for key in ["首页", "代理", "组网", "设置", "通用", "语言", "界面语言设置", "正在加载语言包…"] {
            let text = V1Copy.t(store, key)
            XCTAssertFalse(V1Copy.containsHan(text), "Fallback leaked Chinese for \(key): \(text)")
            XCTAssertEqual(text, V1Copy.resolve(code: "en", zh: key), "Fallback must equal pure English for \(key)")
        }
        XCTAssertEqual(store.selectedLanguageDisplayLabel, "System")

        // 2. Manual selection of uncached `fr` hitting unreachable URL -> 100% silent English fallback, zero toast
        store.setPreference("fr")
        await store.waitForDynamicPackLoad()
        XCTAssertNil(store.loadingLanguageCode)
        XCTAssertNil(vm.activeToast, "Manual pack load failure MUST be 100% silent with zero error toast")
        XCTAssertEqual(V1Copy.t(store, "首页"), "Home")
        XCTAssertEqual(V1Copy.t(store, "设置"), "Settings")
        XCTAssertEqual(store.ui("nav.home"), "Home")
        XCTAssertFalse(V1Copy.containsHan(V1Copy.t(store, "开放接入")))
    }

    func testSupersedingRapidSelectionCancelsPreviousLoadCleanly() async throws {
        let repoPacks = try XCTUnwrap(DynamicI18nPackStore.discoverRepoPacksDirectory())
        let cacheDir = FileManager.default.temporaryDirectory.appendingPathComponent("flx-dyn-race-\(UUID().uuidString)", isDirectory: true)
        addTeardownBlock { try? FileManager.default.removeItem(at: cacheDir) }

        let packStore = DynamicI18nPackStore(cacheDirectory: cacheDir, baseURLs: [repoPacks.absoluteString])
        let store = GlobalLocaleStore(
            defaults: makeDefaults(),
            preferredLanguages: ["zh-Hans"],
            deferArchiveLoad: true,
            packStore: packStore
        )
        store.setPreference("fr")
        store.setPreference("ko")
        await store.waitForDynamicPackLoad()
        XCTAssertNil(store.loadingLanguageCode)
        XCTAssertEqual(store.activeCanonicalLanguageCode, "ko")
        XCTAssertEqual(V1Copy.t(store, "首页"), "홈")
        XCTAssertEqual(V1Copy.t(store, "设置"), "설정")
    }
}
