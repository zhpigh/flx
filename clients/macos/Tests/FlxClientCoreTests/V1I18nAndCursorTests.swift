// SPDX-License-Identifier: Apache-2.0

import Foundation
import XCTest
@testable import FlxClientCore

private final class V1LocaleAuditMockTransport: FlxRpcTransport, @unchecked Sendable {
    private let lock = NSLock()
    private var recordedMethods: [String] = []

    var methods: [String] { lock.withLock { recordedMethods } }

    func call(method: String, params: JSONValue, locale: String?) async -> ResponseEnvelope {
        lock.withLock { recordedMethods.append(method) }
        return ResponseEnvelope(
            ok: true, code: .ok, stepId: method, retryable: false, facts: .object([:]),
            activeLocale: locale ?? "en", direction: .ltr, messageKey: "ok",
            params: [:], message: "OK", nextAction: nil, diagnostic: nil
        )
    }
}

@MainActor
final class V1I18nAndCursorTests: XCTestCase {
    func testV1CopySwitchesAllScreensAcrossZhEnJaTwAndBack() {
        let defaults = UserDefaults(suiteName: "flx.v1.i18n.test.\(UUID().uuidString)") ?? .standard
        let store = GlobalLocaleStore(defaults: defaults, preferredLanguages: ["zh-Hans"], deferArchiveLoad: true)

        let screenChecks: [(zh: String, en: String, ja: String)] = [
            // Sidebar & Settings 6 tabs
            ("首页", "Home", "ホーム"),
            ("代理", "Proxy", "プロキシ"),
            ("组网", "Mesh", "メッシュ"),
            ("反馈", "Feedback", "フィードバック"),
            ("设置", "Settings", "設定"),
            ("返回", "Back", "戻る"),
            ("通用", "General", "一般"),
            ("开放接入", "Open Access", "オープンアクセス"),
            ("系统权限", "Permissions", "システム権限"),
            ("操作日志", "Activity Log", "操作ログ"),
            ("高级", "Advanced", "詳細"),
            ("关于", "About", "このアプリについて"),
            // Home Overview & Topology
            ("总览", "Overview", "概要"),
            ("拓扑", "Topology", "トポロジー"),
            ("代理已开启", "Proxy Enabled", "プロキシ有効"),
            ("系统代理", "System Proxy", "システムプロキシ"),
            ("虚拟网卡", "Virtual NIC", "仮想NIC (TUN)"),
            ("全部测速", "Test All", "すべて計測"),
            // Proxy Nodes & Rules
            ("节点", "Nodes", "ノード"),
            ("规则", "Rules", "ルール"),
            ("全部订阅", "All Subscriptions", "全サブスク"),
            ("默认排序", "Default Order", "標準順"),
            ("超时", "Timeout", "タイムアウト"),
            ("兜底规则", "Fallback Rule", "フォールバック"),
            // Mesh
            ("全部设备", "All Devices", "全デバイス"),
            ("配对新设备", "Pair New Device", "デバイスをペアリング"),
            ("隐身模式", "Stealth Mode", "ステルスモード"),
            // Feedback & Menubar
            ("反馈与建议", "Feedback & Suggestions", "フィードバックと提案"),
            ("打开主窗口", "Open Main Window", "メインウィンドウを開く"),
            ("出口节点", "Exit Node", "出口ノード"),
        ]

        store.setPreference("zh-CN")
        for check in screenChecks {
            XCTAssertEqual(V1Copy.t(store, check.zh), check.zh, "zh-CN mismatch for \(check.zh)")
        }

        store.setPreference("en")
        XCTAssertEqual(store.activeCanonicalLanguageCode, "en")
        for check in screenChecks {
            let resolved = V1Copy.t(store, check.zh)
            XCTAssertEqual(resolved, check.en, "en mismatch for \(check.zh)")
            XCTAssertFalse(V1Copy.containsHan(resolved), "en leaked Chinese for \(check.zh): \(resolved)")
        }

        store.setPreference("ja")
        XCTAssertEqual(store.activeCanonicalLanguageCode, "ja")
        for check in screenChecks {
            XCTAssertEqual(V1Copy.t(store, check.zh), check.ja, "ja mismatch for \(check.zh)")
        }

        store.setPreference("zh-TW")
        XCTAssertEqual(store.activeCanonicalLanguageCode, "zh-TW")
        XCTAssertEqual(V1Copy.t(store, "首页"), "首頁")
        XCTAssertEqual(V1Copy.t(store, "设置"), "設定")

        store.setPreference("zh-CN")
        XCTAssertEqual(store.activeCanonicalLanguageCode, "zh-CN")
        XCTAssertEqual(V1Copy.t(store, "首页"), "首页")
    }

    func testV1CopyZeroChineseLeakageInEnglishAndKoreanAcrossAllKeys() {
        let keys = V1Copy.allKeys
        XCTAssertGreaterThan(keys.count, 180, "V1Copy should cover all V1 UI copy keys")

        for key in keys {
            let en = V1Copy.resolve(code: "en", zh: key)
            let ko = V1Copy.resolve(code: "ko", zh: key)
            let ja = V1Copy.resolve(code: "ja", zh: key)
            XCTAssertFalse(en.isEmpty, "Empty en translation for \(key)")
            XCTAssertFalse(ja.isEmpty, "Empty ja translation for \(key)")
            XCTAssertFalse(V1Copy.containsHan(en), "English leaked CJK for \(key): \(en)")
            XCTAssertFalse(V1Copy.containsHan(ko), "Korean fallback leaked CJK for \(key): \(ko)")
        }
    }

    func testV1CopyFormattingInterpolation() {
        let defaults = UserDefaults(suiteName: "flx.v1.fmt.test.\(UUID().uuidString)") ?? .standard
        let store = GlobalLocaleStore(defaults: defaults, preferredLanguages: ["en"], deferArchiveLoad: true)
        store.setPreference("en")

        XCTAssertEqual(V1Copy.f(store, "{0} 节点", "42"), "42 nodes")
        XCTAssertEqual(V1Copy.f(store, "已用 {0}/{1} GB", "12.5", "500"), "Used 12.5/500 GB")
        XCTAssertEqual(V1Copy.f(store, "已复制 IP：{0}", "100.64.1.1"), "Copied IP: 100.64.1.1")

        store.setPreference("ja")
        XCTAssertEqual(V1Copy.f(store, "{0} 节点", "42"), "42 ノード")
    }

    func testViewModelLocaleSwitchAndSettingsCommandPalette() async {
        let mock = V1LocaleAuditMockTransport()
        let defaults = UserDefaults(suiteName: "flx.v1.vm.test.\(UUID().uuidString)") ?? .standard
        let localeStore = GlobalLocaleStore(defaults: defaults, preferredLanguages: ["zh-Hans"], deferArchiveLoad: true)
        let vm = AppViewModel(transport: mock, localeStore: localeStore)

        XCTAssertEqual(V1Copy.t(localeStore, "首页"), "首页")
        await vm.setLocalePreference("en")
        XCTAssertEqual(localeStore.canonicalLanguageCode, "en")
        XCTAssertEqual(V1Copy.t(localeStore, "首页"), "Home")
        XCTAssertEqual(V1Copy.t(localeStore, "设置"), "Settings")
        XCTAssertTrue(mock.methods.contains("config.set") || mock.methods.contains("preferences.set"))

        // Verify pushed Settings + Cmd+K command palette state toggles cleanly
        vm.openSettings(section: SettingsSection.general)
        XCTAssertTrue(vm.v1State.isSettingsPushed)
        vm.openCommandPalette()
        XCTAssertTrue(vm.icebergState.isCommandPalettePresented)
        vm.closeCommandPalette()
        XCTAssertFalse(vm.icebergState.isCommandPalettePresented)
        vm.closePushedSettings()
        XCTAssertFalse(vm.v1State.isSettingsPushed)
    }

    func testAppKitCursorModifierExistsAndUsesResetCursorRectsWithNilHitTest() throws {
        let fileUrl = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .appendingPathComponent("Sources/FlxMacApp/FlxCursorModifier.swift")
        let src = try String(contentsOf: fileUrl, encoding: .utf8)
        XCTAssertTrue(src.contains("override func resetCursorRects()"), "Must use native AppKit resetCursorRects()")
        XCTAssertTrue(src.contains("addCursorRect(bounds, cursor: cursor)"), "Must register cursor rect on bounds")
        XCTAssertTrue(src.contains("override func hitTest(_ point: NSPoint) -> NSView? { nil }"), "Must return nil from hitTest so clicks are never intercepted")
        XCTAssertFalse(src.contains("NSCursor.push") || src.contains(".push()"), "Must never corrupt NSCursor push/pop stack")
    }
}
