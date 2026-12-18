// SPDX-License-Identifier: Apache-2.0

import Darwin
import Foundation
import XCTest
@testable import FlxClientCore

private actor Wave66SidebarTransport: FlxRpcTransport {
    var overrides: [String: IcebergOverrideMeta] = [:]

    func setOverrides(_ next: [String: IcebergOverrideMeta]) { overrides = next }

    func call(method: String, params: JSONValue, locale: String?) async -> ResponseEnvelope {
        let facts: JSONValue
        switch method {
        case "config.schema":
            facts = .object([
                "config_path": .string("/tmp/apps/flx/config.json"),
                "audit_path": .string("/tmp/apps/flx/audit.jsonl")
            ])
        case "config.get":
            facts = .object([
                "effective": .object(IcebergBuiltinSchema.defaultEffective),
                "pending_deadman": .array([])
            ])
        case "config.overrides":
            var ovObj: [String: JSONValue] = [:]
            for (k, m) in overrides {
                ovObj[k] = .object([
                    "value": m.value,
                    "updated_by": .string(m.updatedBy),
                    "reason": .string(m.reason),
                    "updated_at_ms": .int(Int64(m.updatedAtMs)),
                    "tx_id": .string(m.txId)
                ])
            }
            facts = .object(["overrides": .object(ovObj)])
        case "config.reset":
            if let k = params["key"]?.stringValue { overrides.removeValue(forKey: k) } else { overrides.removeAll() }
            facts = .object(["reset_count": .int(1)])
        default:
            facts = .object([:])
        }
        return ResponseEnvelope(
            ok: true, code: .ok, stepId: method, retryable: false, facts: facts,
            activeLocale: locale ?? "en", direction: .ltr, messageKey: "ok",
            params: [:], message: "ok", nextAction: nil, diagnostic: nil
        )
    }
}

final class Wave66UnifiedSettingsSidebarTests: XCTestCase {
    private func makeIsolatedDefaults() -> UserDefaults {
        let suite = "dev.flx.tests.wave66b.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite) ?? .standard
        defaults.removePersistentDomain(forName: suite)
        return defaults
    }

    private func makeTempDir() throws -> URL {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("flx-w66b-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        addTeardownBlock { try? FileManager.default.removeItem(at: dir) }
        return dir
    }

    private func posixMode(of path: String) -> mode_t? {
        var st = stat()
        guard Darwin.lstat(path, &st) == 0 else { return nil }
        return st.st_mode & 0o777
    }

    // 1. Exact 7-section fixed sidebar order, L2 Customized auto-hide at 0 & show at >0, auto-fallback to General on reset to 0
    @MainActor
    func testSevenSectionOrderCustomizedVisibilityAndZeroFallbackToGeneral() async {
        XCTAssertEqual(
            SettingsSection.allCases,
            [.general, .aiModels, .permissions, .feedback, .product, .customized, .advanced],
            "Settings sidebar must enforce the 6-app unified 7-section order"
        )

        let transport = Wave66SidebarTransport()
        let vm = AppViewModel(transport: transport, nodeOverrideDefaults: makeIsolatedDefaults())

        // Cold start: 0 overrides -> Customized is hidden, Advanced starts collapsed, active section is General
        XCTAssertEqual(vm.activeSettingsSection, .general)
        XCTAssertFalse(vm.advancedExpanded)
        XCTAssertEqual(vm.icebergState.customizedCount, 0)
        XCTAssertEqual(
            vm.visibleSettingsSections,
            [.general, .aiModels, .permissions, .feedback, .product, .advanced],
            "Customized must be completely hidden when customizedCount == 0"
        )

        // Attempting to select .customized while count == 0 safely falls back to .general
        vm.selectSettingsSection(.customized)
        XCTAssertEqual(vm.activeSettingsSection, .general)

        // When overrides > 0, Customized appears in slot 6 right before Advanced and can be selected
        await transport.setOverrides([
            "routing.mode": IcebergOverrideMeta(value: .string("global"), updatedBy: "human:macos", reason: "test", updatedAtMs: 1_797_600_000_000, txId: "tx-1")
        ])
        await vm.refreshIcebergConfig()
        XCTAssertEqual(vm.icebergState.customizedCount, 1)
        XCTAssertEqual(
            vm.visibleSettingsSections,
            [.general, .aiModels, .permissions, .feedback, .product, .customized, .advanced]
        )

        vm.selectSettingsSection(.customized)
        XCTAssertEqual(vm.activeSettingsSection, .customized)

        // Resetting last override to 0 automatically hides Customized and returns active section to General (zero empty page)
        await vm.requestIcebergReset(key: "routing.mode")
        XCTAssertEqual(vm.icebergState.customizedCount, 0)
        XCTAssertFalse(vm.visibleSettingsSections.contains(.customized))
        XCTAssertEqual(vm.activeSettingsSection, .general, "Resetting to 0 overrides must fall back to General")
    }

    // 2. External deep links & collapsible Advanced sidebar interaction
    @MainActor
    func testExternalDeepLinksAndAdvancedSidebarCollapseToggle() {
        let vm = AppViewModel(transport: Wave66SidebarTransport(), nodeOverrideDefaults: makeIsolatedDefaults())

        vm.openSettings(section: .aiModels)
        XCTAssertEqual(vm.activePage, .settings)
        XCTAssertEqual(vm.activeSettingsSection, .aiModels)

        vm.openSettings(section: .permissions)
        XCTAssertEqual(vm.activeSettingsSection, .permissions)

        vm.openSettings(section: .feedback)
        XCTAssertEqual(vm.activeSettingsSection, .feedback)

        // Clicking Advanced activates & expands it; clicking again collapses while keeping section clean
        XCTAssertFalse(vm.advancedExpanded)
        vm.toggleAdvancedSidebarSection()
        XCTAssertEqual(vm.activeSettingsSection, .advanced)
        XCTAssertTrue(vm.advancedExpanded)
        vm.toggleAdvancedSidebarSection()
        XCTAssertFalse(vm.advancedExpanded)

        // Deep-link directly to Activity Log inside Advanced
        vm.openSettings(section: .advanced, showAuditLog: true)
        XCTAssertEqual(vm.activePage, .settings)
        XCTAssertEqual(vm.activeSettingsSection, .advanced)
        XCTAssertTrue(vm.advancedExpanded)
        XCTAssertTrue(vm.icebergState.isAuditPanelExpanded)
    }

    // 3. Strict 0600 file & 0700 dir permissions on apps/flx/config.json, zero mutation of prefs.json or sibling apps
    func testAppsFlxConfigJsonEnforcesStrict0600AndIsolation() throws {
        let root = try makeTempDir()
        let appsDir = root.appendingPathComponent("apps", isDirectory: true)
        let flxDir = appsDir.appendingPathComponent("flx", isDirectory: true)
        let flxCfg = flxDir.appendingPathComponent("config.json")
        let prefsJson = root.appendingPathComponent("prefs.json")

        let store = SovereignPrefsStore(fileURL: flxCfg)
        XCTAssertTrue(store.write(language: "zh-Hans", theme: .dark, nowMs: 1_797_600_000_123))
        XCTAssertEqual(posixMode(of: flxDir.path), 0o700, "apps/flx dir must be strictly 0700")
        XCTAssertEqual(posixMode(of: flxCfg.path), 0o600, "apps/flx/config.json must be strictly 0600")
        XCTAssertFalse(FileManager.default.fileExists(atPath: prefsJson.path), "Must never auto-create shared prefs.json")
    }

    // 4. Static audit: SettingsView uses 2-column fixed sidebar (not single-column stack), 6-locale nav keys complete,
    //    zero Swift force unwraps, zero native List/Picker/Toggle blue highlights, all Sources <= 400 lines.
    func testSidebarStructureSixLocaleNavKeysAndZeroForceUnwraps() throws {
        let locales = ["en", "zh-Hans", "zh-Hant", "ja", "de", "ar"]
        for section in SettingsSection.allCases {
            for loc in locales {
                XCTAssertTrue(UiCopyCatalog.hasDirectTranslation(key: section.titleKey, locale: loc), "Missing \(loc)[\(section.titleKey)]")
                XCTAssertFalse(UiCopyCatalog.translate(key: section.titleKey, chain: [loc]).trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
        }
        for loc in locales {
            XCTAssertTrue(UiCopyCatalog.hasDirectTranslation(key: "iceberg.adv.more_options", locale: loc))
        }

        let macosRoot = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
        let settingsPath = macosRoot.appendingPathComponent("Sources/FlxMacApp/SettingsView.swift")
        let settingsSrc = try String(contentsOf: settingsPath, encoding: .utf8)
        XCTAssertTrue(settingsSrc.contains("settingsSidebar("), "SettingsView must render left fixed sidebar")
        XCTAssertTrue(settingsSrc.contains("rightContentStage("), "SettingsView must render independent right content stage")
        XCTAssertTrue(settingsSrc.contains("sidebarWidth: CGFloat = 196"), "Sidebar width must stay in 184-204pt unified range")
        XCTAssertTrue(settingsSrc.contains("p.chipActiveFill"), "Selected sidebar item must use Strategy B monochrome fill")
        let nativeListRe = try NSRegularExpression(pattern: #"\bList\s*\("#)
        XCTAssertNil(
            nativeListRe.firstMatch(in: settingsSrc, range: NSRange(settingsSrc.startIndex..., in: settingsSrc)),
            "Settings sidebar must never use system-blue List"
        )

        let forcePattern = try NSRegularExpression(pattern: #"([A-Za-z0-9_)\]]|\?)!(?!=)"#)
        let sourcesDir = macosRoot.appendingPathComponent("Sources")
        let enumerator = FileManager.default.enumerator(at: sourcesDir, includingPropertiesForKeys: nil)
        while let url = enumerator?.nextObject() as? URL {
            guard url.pathExtension == "swift" else { continue }
            let content = try String(contentsOf: url, encoding: .utf8)
            let lines = content.split(separator: "\n", omittingEmptySubsequences: false)
            XCTAssertLessThanOrEqual(lines.count, 400, "\(url.lastPathComponent) exceeds 400-line cap (\(lines.count))")
            for (idx, line) in lines.enumerated() {
                let code = String(line).components(separatedBy: "//").first ?? ""
                let ns = code as NSString
                let hit = forcePattern.firstMatch(in: code, range: NSRange(location: 0, length: ns.length))
                XCTAssertNil(hit, "Forbidden Swift force unwrap in \(url.lastPathComponent):\(idx + 1)")
            }
        }
    }
}
