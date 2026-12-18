// SPDX-License-Identifier: Apache-2.0

import Darwin
import Foundation
import XCTest
@testable import FlxClientCore

private actor NoopPrefsTransport: FlxRpcTransport {
    private(set) var prefCalls: Int = 0
    func call(method: String, params: JSONValue, locale: String?) async -> ResponseEnvelope {
        if method == "preferences.set" { prefCalls += 1 }
        return ResponseEnvelope(
            ok: true, code: .ok, stepId: method, retryable: false,
            facts: .object([:]), activeLocale: locale ?? "en", direction: .ltr,
            messageKey: "ok", params: [:], message: "ok", nextAction: nil, diagnostic: nil
        )
    }
}

final class Wave45SovereignPrefsTests: XCTestCase {
    private func makeTempDir() throws -> URL {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("flx-wave45-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        addTeardownBlock { try? FileManager.default.removeItem(at: dir) }
        return dir
    }

    private func makeIsolatedDefaults() -> UserDefaults {
        let suite = "dev.flx.tests.wave45.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defaults.removePersistentDomain(forName: suite)
        return defaults
    }

    private func posixMode(of path: String) -> mode_t? {
        var st = stat()
        guard Darwin.lstat(path, &st) == 0 else { return nil }
        return st.st_mode & 0o777
    }

    func testDefaultPathIsPhysicallyIsolatedToAppsFlxConfigJson() {
        let url = SovereignPrefsStore.defaultFileURL
        XCTAssertTrue(url.path.hasSuffix("/apps/flx/config.json"), "Expected per-app isolated apps/flx/config.json, got \(url.path)")
        XCTAssertFalse(url.lastPathComponent == "prefs.json", "Must never default to shared prefs.json")
    }

    func testPhysicalIsolationNeverTouchesPrefsJsonOrSiblingsUntilExplicitSync() throws {
        let root = try makeTempDir()
        let appsDir = root.appendingPathComponent("apps", isDirectory: true)
        let flxDir = appsDir.appendingPathComponent("flx", isDirectory: true)
        let oriDir = appsDir.appendingPathComponent("ori", isDirectory: true)
        let emoDir = appsDir.appendingPathComponent("emo", isDirectory: true)
        try FileManager.default.createDirectory(at: oriDir, withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: emoDir, withIntermediateDirectories: true)

        let oriSeed: [String: Any] = ["schema": "sovereign.app-config.v1", "app": "ori", "language": "en", "theme": "light", "ori_only_flag": 42]
        let oriURL = oriDir.appendingPathComponent("config.json")
        try JSONSerialization.data(withJSONObject: oriSeed, options: [.sortedKeys]).write(to: oriURL)

        let prefsLegacyURL = root.appendingPathComponent("prefs.json")
        let flxCfgURL = flxDir.appendingPathComponent("config.json")
        let store = SovereignPrefsStore(fileURL: flxCfgURL)

        // Writing flx must NOT create prefs.json and must NOT mutate ori/emo
        XCTAssertTrue(store.write(language: "ja", theme: .dark, nowMs: 1_797_480_010_000))
        XCTAssertTrue(FileManager.default.fileExists(atPath: flxCfgURL.path))
        XCTAssertFalse(FileManager.default.fileExists(atPath: prefsLegacyURL.path), "Must never auto-create shared prefs.json")

        let oriBefore = try XCTUnwrap(try JSONSerialization.jsonObject(with: Data(contentsOf: oriURL)) as? [String: Any])
        XCTAssertEqual(oriBefore["language"] as? String, "en", "Sibling ori must not be modified automatically")
        XCTAssertEqual(oriBefore["theme"] as? String, "light")
        XCTAssertFalse(FileManager.default.fileExists(atPath: emoDir.appendingPathComponent("config.json").path))

        // Only explicit user-triggered syncToOtherApps writes existing sibling apps/<app>/config.json
        let synced = store.syncToOtherApps(appsDirectory: appsDir, currentAppId: "flx", nowMs: 1_797_480_020_000)
        XCTAssertEqual(synced, ["emo", "ori"])
        XCTAssertFalse(FileManager.default.fileExists(atPath: prefsLegacyURL.path), "syncToOtherApps must still never create prefs.json")
        XCTAssertFalse(FileManager.default.fileExists(atPath: appsDir.appendingPathComponent("jvs").path), "Must never create non-existent sibling dirs")

        let oriAfter = try XCTUnwrap(try JSONSerialization.jsonObject(with: Data(contentsOf: oriURL)) as? [String: Any])
        XCTAssertEqual(oriAfter["language"] as? String, "ja")
        XCTAssertEqual(oriAfter["theme"] as? String, "dark")
        XCTAssertEqual((oriAfter["ori_only_flag"] as? NSNumber)?.intValue, 42, "Sibling unknown fields must be 100% preserved")
        XCTAssertEqual(oriAfter["schema"] as? String, "sovereign.app-config.v1")
    }

    func testMissingPrefsDefaultsToSystemAndDoesNotCreateFileOnRead() throws {
        let root = try makeTempDir()
        let prefsURL = root.appendingPathComponent("sovereign/apps/flx/config.json")
        let store = SovereignPrefsStore(fileURL: prefsURL)

        XCTAssertFalse(store.hasLoadedFile)
        XCTAssertEqual(store.current.schema, SovereignPrefs.schemaVersion)
        XCTAssertEqual(store.current.language, "system")
        XCTAssertEqual(store.current.theme, "system")
        XCTAssertEqual(store.current.themePreference, .system)
        XCTAssertFalse(FileManager.default.fileExists(atPath: prefsURL.path))
    }

    func testAtomicWriteEnforces0700And0600AndPreservesUnknownFields() throws {
        let root = try makeTempDir()
        let dirURL = root.appendingPathComponent("sovereign/apps/flx", isDirectory: true)
        let prefsURL = dirURL.appendingPathComponent("config.json")
        try FileManager.default.createDirectory(at: dirURL, withIntermediateDirectories: true)

        // Seed JSON with unknown forward-compatible fields
        let seed: [String: Any] = [
            "schema": "sovereign.prefs.v1",
            "language": "ja",
            "theme": "light",
            "updated_at_ms": 1_700_000_000_000,
            "sibling_feature_flag": true,
            "future_ext": ["channel": "beta", "count": 3],
            "custom_tag": "keep-me"
        ]
        let seedData = try JSONSerialization.data(withJSONObject: seed, options: [.sortedKeys])
        try seedData.write(to: prefsURL)

        let store = SovereignPrefsStore(fileURL: prefsURL)
        XCTAssertTrue(store.hasLoadedFile)
        XCTAssertEqual(store.current.language, "ja")
        XCTAssertEqual(store.current.theme, "light")

        XCTAssertTrue(store.write(language: "zh-Hans", theme: .dark, nowMs: 1_797_480_000_123))
        XCTAssertEqual(posixMode(of: dirURL.path), 0o700, "apps/flx directory must be 0700")
        XCTAssertEqual(posixMode(of: prefsURL.path), 0o600, "config.json must be 0600")

        // Verify zero leftover .tmp files (only config.json + 0600 flock lockfile)
        let dirEntries = try FileManager.default.contentsOfDirectory(atPath: dirURL.path).sorted()
        XCTAssertEqual(dirEntries, ["config.json", "config.json.lock"], "Atomic rename must leave no .tmp files behind")
        XCTAssertEqual(posixMode(of: dirURL.appendingPathComponent("config.json.lock").path), 0o600)

        // Verify unknown sibling fields are 100% preserved
        let raw = try Data(contentsOf: prefsURL)
        let parsed = try XCTUnwrap(try JSONSerialization.jsonObject(with: raw) as? [String: Any])
        XCTAssertEqual(parsed["schema"] as? String, "sovereign.prefs.v1")
        XCTAssertEqual(parsed["language"] as? String, "zh-Hans")
        XCTAssertEqual(parsed["theme"] as? String, "dark")
        XCTAssertEqual((parsed["updated_at_ms"] as? NSNumber)?.int64Value, 1_797_480_000_123)
        XCTAssertEqual(parsed["sibling_feature_flag"] as? Bool, true)
        XCTAssertEqual(parsed["custom_tag"] as? String, "keep-me")
        let nested = try XCTUnwrap(parsed["future_ext"] as? [String: Any])
        XCTAssertEqual(nested["channel"] as? String, "beta")
        XCTAssertEqual((nested["count"] as? NSNumber)?.intValue, 3)
    }

    @MainActor
    func testExternalAtomicReplaceHotSyncsAndSelfWriteDoesNotLoop() async throws {
        let root = try makeTempDir()
        let dirURL = root.appendingPathComponent("sovereign", isDirectory: true)
        let prefsURL = dirURL.appendingPathComponent("prefs.json")

        let store = SovereignPrefsStore(fileURL: prefsURL)
        XCTAssertTrue(store.write(language: "en", theme: .light, nowMs: 1_797_480_001_000))

        let defaults = makeIsolatedDefaults()
        let sysDefaults = makeIsolatedDefaults()
        sysDefaults.set("Dark", forKey: "AppleInterfaceStyle")
        let themeCtrl = ThemeController(defaults: defaults, systemAppearance: .dark, initialPreference: store.current.themePreference)
        let localeStore = GlobalLocaleStore(defaults: defaults, preferredLanguages: ["en-US"], initialPreference: store.current.language)
        let transport = NoopPrefsTransport()
        let vm = AppViewModel(
            transport: transport,
            themeController: themeCtrl,
            localeStore: localeStore,
            nodeOverrideDefaults: defaults,
            sovereignPrefsStore: store
        )

        var externalCallbacks: [SovereignPrefs] = []
        let gotExternal = expectation(description: "External atomic replace triggers hot sync")

        store.setOnExternalChange { prefs in
            externalCallbacks.append(prefs)
            vm.applyExternalSovereignPrefs(prefs)
            gotExternal.fulfill()
        }
        store.startWatching()
        defer { store.stopWatching() }

        // 1. Self-write via store.write must NOT trigger external callback (anti-loop)
        XCTAssertTrue(store.write(language: "de", theme: .dark, nowMs: 1_797_480_002_000))
        try await Task.sleep(nanoseconds: 150_000_000)
        XCTAssertTrue(externalCallbacks.isEmpty, "Self-write must not loop back into onExternalChange")

        // 2. External sibling atomic replace (tmp + rename) MUST trigger hot sync on MainActor
        let siblingTmp = dirURL.appendingPathComponent("sibling.tmp.999")
        let siblingPayload = """
        {"schema":"sovereign.prefs.v1","language":"ja","theme":"light","updated_at_ms":1797480003000,"sibling":"ori"}
        """
        try Data(siblingPayload.utf8).write(to: siblingTmp)
        XCTAssertEqual(Darwin.rename(siblingTmp.path, prefsURL.path), 0)

        await fulfillment(of: [gotExternal], timeout: 2.0)
        XCTAssertEqual(externalCallbacks.count, 1)
        XCTAssertEqual(externalCallbacks.first?.language, "ja")
        XCTAssertEqual(externalCallbacks.first?.theme, "light")
        XCTAssertEqual(themeCtrl.preference, .light)
        XCTAssertEqual(localeStore.preference, "ja")
        XCTAssertEqual(localeStore.activeLocale, "ja")

        // Wave 70: Dock icon immediately follows resolved app theme (.light) even when macOS system is Dark
        XCTAssertEqual(SystemAppearanceResolver.currentTheme(app: nil, defaults: sysDefaults), .dark)
        XCTAssertEqual(themeCtrl.resolvedTheme, .light)
        XCTAssertEqual(FlxRuntimeAppIconSync.shared.dockIconTheme, .light)
    }

    func testFailClosedOnInvalidJsonOversizedFileAndSymlink() throws {
        let root = try makeTempDir()
        let dirURL = root.appendingPathComponent("sovereign", isDirectory: true)
        try FileManager.default.createDirectory(at: dirURL, withIntermediateDirectories: true)

        // 1. Invalid JSON
        let badJsonURL = dirURL.appendingPathComponent("bad.json")
        try Data("{not-valid-json".utf8).write(to: badJsonURL)
        let badStore = SovereignPrefsStore(fileURL: badJsonURL)
        XCTAssertFalse(badStore.hasLoadedFile)
        XCTAssertEqual(badStore.current, .default)

        // 2. Oversized file (> 64 KiB)
        let bigURL = dirURL.appendingPathComponent("big.json")
        let bigPad = String(repeating: "a", count: SovereignPrefsStore.maxFileBytes + 256)
        let bigPayload = "{\"schema\":\"sovereign.prefs.v1\",\"language\":\"ja\",\"theme\":\"dark\",\"pad\":\"\(bigPad)\"}"
        try Data(bigPayload.utf8).write(to: bigURL)
        let bigStore = SovereignPrefsStore(fileURL: bigURL)
        XCTAssertFalse(bigStore.hasLoadedFile)
        XCTAssertEqual(bigStore.current, .default)

        // 3. Symlinked prefs.json must fail-closed on both read AND write
        let targetURL = root.appendingPathComponent("decoy.json")
        try Data("{\"schema\":\"sovereign.prefs.v1\",\"language\":\"fr\",\"theme\":\"dark\"}".utf8).write(to: targetURL)
        let symlinkURL = dirURL.appendingPathComponent("link-prefs.json")
        try FileManager.default.createSymbolicLink(at: symlinkURL, withDestinationURL: targetURL)

        let symStore = SovereignPrefsStore(fileURL: symlinkURL)
        XCTAssertFalse(symStore.hasLoadedFile, "Symlinked prefs.json must be rejected on read")
        XCTAssertEqual(symStore.current, .default)
        XCTAssertFalse(symStore.write(language: "de", theme: .light), "Symlinked prefs.json must be rejected on write")

        // 4. Symlinked parent directory must also fail-closed
        let realDir = root.appendingPathComponent("real-dir", isDirectory: true)
        try FileManager.default.createDirectory(at: realDir, withIntermediateDirectories: true)
        try Data("{\"schema\":\"sovereign.prefs.v1\",\"language\":\"ko\",\"theme\":\"dark\"}".utf8)
            .write(to: realDir.appendingPathComponent("prefs.json"))
        let symDir = root.appendingPathComponent("sym-sovereign")
        try FileManager.default.createSymbolicLink(at: symDir, withDestinationURL: realDir)

        let symDirStore = SovereignPrefsStore(fileURL: symDir.appendingPathComponent("prefs.json"))
        XCTAssertFalse(symDirStore.hasLoadedFile, "Symlinked parent directory must be rejected on read")
        XCTAssertEqual(symDirStore.current, .default)
        XCTAssertFalse(symDirStore.write(language: "es", theme: .light), "Symlinked parent directory must be rejected on write")
    }

    func testSixSectionUnifiedSettingsOrderAndWave45CopyParity() throws {
        let locales = ["en", "zh-Hans", "zh-Hant", "ja", "de", "ar"]
        let w45Keys = UiCopyCatalogWave45.allEnglishKeys
        XCTAssertGreaterThanOrEqual(w45Keys.count, 4)
        XCTAssertFalse(UiCopyCatalog.allEnglishKeys.contains("settings.coming_soon"))
        XCTAssertFalse(UiCopyCatalog.allEnglishKeys.contains("settings.ai_models_hint"))
        for locale in locales {
            for key in w45Keys {
                XCTAssertTrue(UiCopyCatalog.hasDirectTranslation(key: key, locale: locale), "Missing \(locale)[\(key)]")
                let text = UiCopyCatalog.translate(key: key, chain: [locale])
                XCTAssertFalse(text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
        }
        XCTAssertEqual(UiCopyCatalog.translate(key: "prefs.theme.system", chain: ["zh-Hans"]), "系统")
        XCTAssertEqual(UiCopyCatalog.translate(key: "prefs.theme.light", chain: ["zh-Hans"]), "浅色")
        XCTAssertEqual(UiCopyCatalog.translate(key: "prefs.theme.dark", chain: ["zh-Hans"]), "深色")

        let macosRoot = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
        let settingsSrc = try String(contentsOf: macosRoot.appendingPathComponent("Sources/FlxMacApp/SettingsView.swift"), encoding: .utf8)
        let markers = [
            "generalCard",
            "SettingsExtraSectionsUI.proxyRoutingSection(",
            "SettingsExtraSectionsUI.meshSection(",
            "aiModelsCard",
            "FlxPermissionsUI.settingsSection(",
            "IcebergSettingsUI.auditLogPanel(",
            "feedbackCard",
            "advancedCard",
            "IcebergSettingsUI.cmdKFooter("
        ]
        var cursor = settingsSrc.startIndex
        for marker in markers {
            guard let range = settingsSrc.range(of: marker, range: cursor..<settingsSrc.endIndex) else {
                XCTFail("Missing SettingsView section marker '\(marker)' in unified order")
                return
            }
            cursor = range.upperBound
        }
    }

    func testFifoPrefsFileFailsClosedWithoutBlocking() throws {
        let root = try makeTempDir()
        let dirURL = root.appendingPathComponent("sovereign", isDirectory: true)
        try FileManager.default.createDirectory(at: dirURL, withIntermediateDirectories: true)
        let fifoURL = dirURL.appendingPathComponent("prefs.json")
        XCTAssertEqual(Darwin.mkfifo(fifoURL.path, 0o600), 0, "mkfifo must succeed")

        let done = expectation(description: "Opening FIFO prefs.json returns non-blocking and fails closed")
        DispatchQueue.global(qos: .userInitiated).async {
            let store = SovereignPrefsStore(fileURL: fifoURL)
            XCTAssertFalse(store.hasLoadedFile)
            XCTAssertEqual(store.current, .default)
            XCTAssertEqual(store.reloadNow(), .default)
            done.fulfill()
        }
        wait(for: [done], timeout: 2.0)
    }

    func testDeinitOnWatchQueueDoesNotDeadlock() throws {
        let root = try makeTempDir()
        let prefsURL = root.appendingPathComponent("sovereign/prefs.json")

        final class Holder: @unchecked Sendable {
            var store: SovereignPrefsStore?
        }

        weak var weakStore: SovereignPrefsStore?
        let mainDropped = DispatchSemaphore(value: 0)
        let releasedOnWatchQueue = expectation(description: "Releasing last strong ref inside watchQueue must not deadlock")
        do {
            let store = SovereignPrefsStore(fileURL: prefsURL)
            weakStore = store
            XCTAssertTrue(store.write(language: "en", theme: .light, nowMs: 1_797_480_100_000))
            store.startWatching()
            let holder = Holder()
            holder.store = store
            store.dispatchOnWatchQueueForTest {
                mainDropped.wait()
                _ = holder.store?.current
                holder.store = nil
                releasedOnWatchQueue.fulfill()
            }
        }
        mainDropped.signal()
        wait(for: [releasedOnWatchQueue], timeout: 2.0)
        XCTAssertNil(weakStore, "SovereignPrefsStore must deallocate cleanly on watchQueue without deadlocking")
    }

    func testPartialWriteMergesConcurrentSiblingDiskFieldWithoutClobber() throws {
        let root = try makeTempDir()
        let dirURL = root.appendingPathComponent("sovereign", isDirectory: true)
        let prefsURL = dirURL.appendingPathComponent("prefs.json")

        let store = SovereignPrefsStore(fileURL: prefsURL)
        XCTAssertTrue(store.write(language: "en", theme: .light, nowMs: 1_797_480_200_000))
        XCTAssertEqual(posixMode(of: dirURL.path), 0o700)

        // Simulate a concurrent sibling app atomically updating theme to "dark" on disk
        // before our store's watcher debounce fires.
        let siblingTmp = dirURL.appendingPathComponent("sibling.tmp.1")
        let siblingPayload = """
        {"schema":"sovereign.prefs.v1","language":"en","theme":"dark","updated_at_ms":1797480200500,"sibling":"ori"}
        """
        try Data(siblingPayload.utf8).write(to: siblingTmp)
        XCTAssertEqual(Darwin.rename(siblingTmp.path, prefsURL.path), 0)

        // Partial write updating only language must preserve sibling's disk theme ("dark") instead of clobbering with stale in-memory "light".
        XCTAssertTrue(store.write(language: "ja", theme: nil, nowMs: 1_797_480_201_000))
        XCTAssertEqual(store.current.language, "ja")
        XCTAssertEqual(store.current.theme, "dark")
        XCTAssertEqual(posixMode(of: dirURL.path), 0o700)

        let raw = try Data(contentsOf: prefsURL)
        let parsed = try XCTUnwrap(try JSONSerialization.jsonObject(with: raw) as? [String: Any])
        XCTAssertEqual(parsed["language"] as? String, "ja")
        XCTAssertEqual(parsed["theme"] as? String, "dark")
        XCTAssertEqual(parsed["sibling"] as? String, "ori")
    }

    func testConfigFileDocFormatNeverResetsThemeOrLanguageToSystem() throws {
        let root = try makeTempDir()
        let appsDir = root.appendingPathComponent("apps", isDirectory: true)
        let flxCfg = appsDir.appendingPathComponent("flx/config.json")
        let oriDir = appsDir.appendingPathComponent("ori", isDirectory: true)
        try FileManager.default.createDirectory(at: oriDir, withIntermediateDirectories: true)
        let store = SovereignPrefsStore(fileURL: flxCfg)
        XCTAssertTrue(store.write(language: "zh-Hans", theme: .dark, nowMs: 1_797_480_300_000))
        let written = try XCTUnwrap(try JSONSerialization.jsonObject(with: Data(contentsOf: flxCfg)) as? [String: Any])
        let writtenVals = try XCTUnwrap(written["values"] as? [String: Any])
        XCTAssertEqual(writtenVals["general.language"] as? String, "zh-CN")
        XCTAssertEqual(writtenVals["general.theme"] as? String, "dark")
        let doc = "{\"schema\":\"sovereign.app-config.v1\",\"app\":\"flx\",\"updated_at_ms\":1797480301000,\"values\":{\"general.language\":\"zh-CN\",\"general.theme\":\"dark\",\"routing.mode\":\"global\"}}\n"
        try Data(doc.utf8).write(to: flxCfg)
        let reloaded = store.reloadNow()
        XCTAssertEqual(reloaded.theme, "dark"); XCTAssertEqual(reloaded.themePreference, .dark); XCTAssertEqual(reloaded.language, "zh-Hans")
        XCTAssertEqual(store.syncToOtherApps(appsDirectory: appsDir, currentAppId: "flx", nowMs: 1_797_480_302_000), ["ori"])
        let oriParsed = try XCTUnwrap(try JSONSerialization.jsonObject(with: Data(contentsOf: oriDir.appendingPathComponent("config.json"))) as? [String: Any])
        let oriVals = try XCTUnwrap(oriParsed["values"] as? [String: Any])
        XCTAssertEqual(oriVals["general.language"] as? String, "zh-CN"); XCTAssertEqual(oriVals["general.theme"] as? String, "dark")
    }
}
