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

    func testV1CopyZeroChineseLeakageAndNativeCoverageAcrossAll12Languages() {
        let keys = V1Copy.allKeys
        XCTAssertGreaterThan(keys.count, 400, "V1Copy should cover all V1 UI copy keys")

        let nonHanCodes = ["en", "ko", "fr", "de", "es", "pt", "ru", "ar", "hi"]
        for code in V1Copy.supportedConcreteCodes {
            for key in keys {
                let resolved = V1Copy.resolve(code: code, zh: key)
                XCTAssertFalse(resolved.isEmpty, "Empty \(code) translation for \(key)")
                if nonHanCodes.contains(code) {
                    XCTAssertFalse(V1Copy.containsHan(resolved), "\(code) leaked CJK for \(key): \(resolved)")
                }
            }
        }

        // Verify non-English native translations exist for every offered dropdown language
        let navChecks: [(code: String, home: String, settings: String, general: String)] = [
            ("zh-CN", "首页", "设置", "通用"),
            ("zh-TW", "首頁", "設定", "一般"),
            ("en", "Home", "Settings", "General"),
            ("ja", "ホーム", "設定", "一般"),
            ("ko", "홈", "설정", "일반"),
            ("fr", "Accueil", "Réglages", "Général"),
            ("de", "Start", "Einstellungen", "Allgemein"),
            ("es", "Inicio", "Ajustes", "General"),
            ("pt", "Início", "Ajustes", "Geral"),
            ("ru", "Главная", "Настройки", "Общие"),
            ("ar", "الرئيسية", "الإعدادات", "عام"),
            ("hi", "होम", "सेटिंग्स", "सामान्य"),
        ]
        for check in navChecks {
            XCTAssertEqual(V1Copy.resolve(code: check.code, zh: "首页"), check.home, "home mismatch for \(check.code)")
            XCTAssertEqual(V1Copy.resolve(code: check.code, zh: "设置"), check.settings, "settings mismatch for \(check.code)")
            XCTAssertEqual(V1Copy.resolve(code: check.code, zh: "通用"), check.general, "general mismatch for \(check.code)")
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

    func testAppKitCursorModifierUsesTrackingAreaAndResetCursorRectsWithNilHitTest() throws {
        let macosRoot = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
        let src = try String(contentsOf: macosRoot.appendingPathComponent("Sources/FlxMacApp/FlxCursorModifier.swift"), encoding: .utf8)
        XCTAssertTrue(src.contains("NSTrackingArea("), "Must install NSTrackingArea for reliable hover cursor inside NSHostingView")
        XCTAssertTrue(src.contains(".mouseEnteredAndExited"), "Tracking area must track mouseEnteredAndExited")
        XCTAssertTrue(src.contains(".mouseMoved"), "Tracking area must track mouseMoved")
        XCTAssertTrue(src.contains(".cursorUpdate"), "Tracking area must track cursorUpdate")
        XCTAssertTrue(src.contains(".activeAlways"), "Tracking area must be activeAlways")
        XCTAssertTrue(src.contains(".inVisibleRect"), "Tracking area must use inVisibleRect")
        XCTAssertTrue(src.contains("override func mouseEntered(with event: NSEvent)"), "Must override mouseEntered")
        XCTAssertTrue(src.contains("override func mouseMoved(with event: NSEvent)"), "Must override mouseMoved")
        XCTAssertTrue(src.contains("override func cursorUpdate(with event: NSEvent)"), "Must override cursorUpdate")
        XCTAssertTrue(src.contains("override func mouseExited(with event: NSEvent)"), "Must override mouseExited")
        XCTAssertTrue(src.contains("override func resetCursorRects()"), "Must keep native AppKit resetCursorRects()")
        XCTAssertTrue(src.contains("addCursorRect(bounds, cursor: cursor)"), "Must register cursor rect on bounds")
        XCTAssertTrue(src.contains("override func hitTest(_ point: NSPoint) -> NSView? { nil }"), "Must return nil from hitTest so clicks are never intercepted")
        XCTAssertFalse(src.contains("NSCursor.push") || src.contains(".push()"), "Must never corrupt NSCursor push/pop stack")

        // Verify exact flx-design.html vector icons are defined and wired into both sidebars
        let iconsSrc = try String(contentsOf: macosRoot.appendingPathComponent("Sources/FlxMacApp/FlxDesignIcons.swift"), encoding: .utf8)
        for token in ["drawNavHome", "drawNavProxy", "drawNavMesh", "drawNavFeedback", "drawNavSettings", "drawSettingsGeneral", "drawSettingsCliMcp", "drawSettingsPermissions", "drawSettingsLogs", "drawSettingsAdvanced", "drawSettingsAbout"] {
            XCTAssertTrue(iconsSrc.contains(token), "Missing exact design icon renderer \(token)")
        }
        let mainSrc = try String(contentsOf: macosRoot.appendingPathComponent("Sources/FlxMacApp/MainControlWindow.swift"), encoding: .utf8)
        XCTAssertTrue(mainSrc.contains("flxDesignIcon("), "Main sidebar must render exact design icons")
        let settingsSrc = try String(contentsOf: macosRoot.appendingPathComponent("Sources/FlxMacApp/SettingsView.swift"), encoding: .utf8)
        XCTAssertTrue(settingsSrc.contains("flxDesignIcon("), "Settings sidebar must render exact design icons")
        let popupSrc = try String(contentsOf: macosRoot.appendingPathComponent("Sources/FlxMacApp/SilentLanguagePopUpButton.swift"), encoding: .utf8)
        XCTAssertTrue(popupSrc.contains("NSMenuDelegate") && popupSrc.contains("guard !coordinator.isMenuOpen else { return }"), "Language popup must never replace NSMenu while open")
        let actionIconsSrc = try String(contentsOf: macosRoot.appendingPathComponent("Sources/FlxMacApp/FlxActionIcons.swift"), encoding: .utf8)
        for token in ["drawSpeed", "drawSetExit", "drawRefresh", "drawProbe", "drawFallbackPin", "drawQrScan", "drawDevLaptop", "flxThemeModeIcon"] {
            XCTAssertTrue(actionIconsSrc.contains(token), "Missing exact action/device/theme icon renderer \(token)")
        }

        // Verify zero 跟随系统 in V1 copy & General appearance settings, and localized 主题：{0} across all 12 locales
        XCTAssertFalse(V1Copy.allKeys.contains("跟随系统"), "跟随系统 must be removed from V1Copy")
        let advSrc = try String(contentsOf: macosRoot.appendingPathComponent("Sources/FlxMacApp/V1AdvancedAndAboutViews.swift"), encoding: .utf8)
        XCTAssertFalse(advSrc.contains("跟随系统"), "Settings General appearance must use 系统 instead of 跟随系统")
        XCTAssertTrue(advSrc.contains("labels: [L(\"系统\"), L(\"浅色\"), L(\"深色\")]"))
        XCTAssertEqual(V1Copy.resolve(code: "zh-CN", zh: "主题：{0}"), "主题：{0}")
        XCTAssertEqual(V1Copy.resolve(code: "zh-TW", zh: "主题：{0}"), "主題：{0}")
        XCTAssertEqual(V1Copy.resolve(code: "en", zh: "主题：{0}"), "Theme: {0}")
        XCTAssertEqual(V1Copy.resolve(code: "ja", zh: "主题：{0}"), "テーマ：{0}")

        // Verify sidebar (expanded + collapsed) and menubar footer quick theme switcher wiring
        XCTAssertTrue(mainSrc.contains("flxThemeSegmentedPill("), "Expanded sidebar must render flxThemeSegmentedPill")
        XCTAssertTrue(mainSrc.contains("flxThemeModeIcon(cur, size: 17, strokeWidth: 1.4"), "Collapsed sidebar must render frameless 17pt theme cycle icon")
        XCTAssertTrue(mainSrc.contains("flxNextThemePreference("), "Collapsed sidebar button must cycle system -> light -> dark")
        let mbSrc = try String(contentsOf: macosRoot.appendingPathComponent("Sources/FlxMacApp/MenuBarPopoverView.swift"), encoding: .utf8)
        XCTAssertTrue(mbSrc.contains("flxThemeSegmentedPill(") && mbSrc.contains(".flxFrame(width: 92)"), "Menubar footer must render 92pt quick theme switcher")
    }
}
