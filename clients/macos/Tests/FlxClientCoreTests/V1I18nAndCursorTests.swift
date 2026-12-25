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
    private func makeRepoPackStore() throws -> DynamicI18nPackStore {
        let repoPacksURL = try XCTUnwrap(DynamicI18nPackStore.discoverRepoPacksDirectory())
        let cacheDir = FileManager.default.temporaryDirectory.appendingPathComponent("flx-v1-i18n-\(UUID().uuidString)", isDirectory: true)
        addTeardownBlock { try? FileManager.default.removeItem(at: cacheDir) }
        return DynamicI18nPackStore(cacheDirectory: cacheDir, baseURLs: [repoPacksURL.absoluteString])
    }

    func testV1CopySwitchesAllScreensAcrossZhEnJaTwAndBack() async throws {
        let packStore = try makeRepoPackStore()
        _ = await packStore.fetchPack(code: "ja")
        _ = await packStore.fetchPack(code: "zh-TW")
        let defaults = UserDefaults(suiteName: "flx.v1.i18n.test.\(UUID().uuidString)") ?? .standard
        let store = GlobalLocaleStore(defaults: defaults, preferredLanguages: ["zh-Hans"], deferArchiveLoad: true, packStore: packStore)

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
            ("默认局域网", "Default LAN", "デフォルトLAN"),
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
        // Wave 2A canonical Stage-1 terms dynamically served from design/i18n/packs/ja.json
        XCTAssertEqual(V1Copy.t(store, "添加设备"), "デバイスを追加")
        XCTAssertEqual(V1Copy.t(store, "尚未连接其他设备"), "接続済みデバイスなし")
        XCTAssertEqual(V1Copy.t(store, "分享链接"), "リンクを共有")
        XCTAssertEqual(V1Copy.t(store, "配对短码"), "ショートコード")
        XCTAssertEqual(V1Copy.t(store, "连接设备"), "デバイスに接続")

        store.setPreference("zh-TW")
        XCTAssertEqual(store.activeCanonicalLanguageCode, "zh-TW")
        XCTAssertEqual(V1Copy.t(store, "首页"), "首頁")
        XCTAssertEqual(V1Copy.t(store, "设置"), "設定")
        XCTAssertEqual(V1Copy.t(store, "添加设备"), "添加裝置")

        store.setPreference("zh-CN")
        XCTAssertEqual(store.activeCanonicalLanguageCode, "zh-CN")
        XCTAssertEqual(V1Copy.t(store, "首页"), "首页")
    }

    func testV1CopyZeroChineseLeakageAndNativeCoverageAcrossAll29Languages() async throws {
        let packStore = try makeRepoPackStore()
        let keys = V1Copy.allKeys
        XCTAssertGreaterThan(keys.count, 500, "V1Copy should cover all V1 UI copy keys")
        XCTAssertEqual(V1Copy.bundledLocaleCodes, ["en"], "Built-in compiled V1Copy MUST contain only zh-CN keys + en")
        XCTAssertEqual(UiCopyCatalog.bundledLocaleCodes, ["en", "zh-Hans"], "Built-in compiled UiCopyCatalog MUST contain only en + zh-Hans")

        for code in V1Copy.supportedConcreteCodes where !DynamicI18nPackStore.isBuiltin(code) {
            let loaded = await packStore.fetchPack(code: code)
            XCTAssertTrue(loaded, "Failed to dynamically load pack for \(code)")
        }

        let hanAllowed = Set(["zh-CN", "zh-TW", "ja"])
        for code in V1Copy.supportedConcreteCodes {
            for key in keys {
                let resolved = V1Copy.resolve(code: code, zh: key, packStore: packStore)
                XCTAssertFalse(resolved.isEmpty, "Empty \(code) translation for \(key)")
                if !hanAllowed.contains(code) {
                    XCTAssertFalse(V1Copy.containsHan(resolved), "\(code) leaked CJK for \(key): \(resolved)")
                }
            }
        }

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
            XCTAssertEqual(V1Copy.resolve(code: check.code, zh: "首页", packStore: packStore), check.home, "home mismatch for \(check.code)")
            XCTAssertEqual(V1Copy.resolve(code: check.code, zh: "设置", packStore: packStore), check.settings, "settings mismatch for \(check.code)")
            XCTAssertEqual(V1Copy.resolve(code: check.code, zh: "通用", packStore: packStore), check.general, "general mismatch for \(check.code)")
        }
    }

    func testV1CopyFormattingInterpolation() async throws {
        let packStore = try makeRepoPackStore()
        _ = await packStore.fetchPack(code: "ja")
        let defaults = UserDefaults(suiteName: "flx.v1.fmt.test.\(UUID().uuidString)") ?? .standard
        let store = GlobalLocaleStore(defaults: defaults, preferredLanguages: ["en"], deferArchiveLoad: true, packStore: packStore)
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
        XCTAssertEqual(V1Copy.resolve(code: "en", zh: "主题：{0}"), "Theme: {0}")

        // Verify sidebar (expanded + collapsed) and menubar footer quick theme switcher wiring
        XCTAssertTrue(mainSrc.contains("flxThemeSegmentedPill("), "Expanded sidebar must render flxThemeSegmentedPill")
        XCTAssertTrue(mainSrc.contains("flxThemeModeIcon(cur, size: 17, strokeWidth: 1.3"), "Collapsed sidebar must render frameless 17pt theme cycle icon")
        XCTAssertTrue(mainSrc.contains("flxNextThemePreference("), "Collapsed sidebar button must cycle system -> light -> dark")
        let mbSrc = try String(contentsOf: macosRoot.appendingPathComponent("Sources/FlxMacApp/MenuBarPopoverView.swift"), encoding: .utf8)
        XCTAssertTrue(mbSrc.contains("flxThemeSegmentedPill(") && mbSrc.contains(".flxFrame(width: 92)"), "Menubar footer must render 92pt quick theme switcher")

        // Verify draggable sidebar resizer, Topology pan/drag/wheel, Cmd+\, Cmd+1..9, and root Esc wiring
        let resizerSrc = try String(contentsOf: macosRoot.appendingPathComponent("Sources/FlxMacApp/FlxSidebarResizer.swift"), encoding: .utf8)
        XCTAssertTrue(resizerSrc.contains(".flxCursor(.resizeLeftRight)"), "Sidebar resizer must use resizeLeftRight cursor")
        XCTAssertTrue(resizerSrc.contains("TapGesture(count: 2)"), "Sidebar resizer must support double-click reset")
        XCTAssertTrue(resizerSrc.contains("FlxTopoWheelMonitor") && resizerSrc.contains("addLocalMonitorForEvents"))
        XCTAssertFalse(resizerSrc.contains("addGlobalMonitorForEvents"), "Must NEVER use global monitor")
        XCTAssertTrue(mainSrc.contains("flxMainSidebarResizer(") && mainSrc.contains("flxHandleMainEscapeKey("))
        XCTAssertTrue(settingsSrc.contains("flxSettingsSidebarResizer("))
        let appSrc = try String(contentsOf: macosRoot.appendingPathComponent("Sources/FlxMacApp/FlxMacApp.swift"), encoding: .utf8)
        XCTAssertTrue(appSrc.contains(".keyboardShortcut(\"\\\\\", modifiers: [.command])"), "Must bind Cmd+\\ to toggle sidebar")
        let cmdkSrc = try String(contentsOf: macosRoot.appendingPathComponent("Sources/FlxMacApp/IcebergCommandPaletteView.swift"), encoding: .utf8)
        XCTAssertTrue(cmdkSrc.contains("moveSelection(-1)") && cmdkSrc.contains("moveSelection(1)") && cmdkSrc.contains("(1...9)"))
        let topoSrc = try String(contentsOf: macosRoot.appendingPathComponent("Sources/FlxMacApp/HomeTopologyView.swift"), encoding: .utf8)
        XCTAssertTrue(topoSrc.contains("FlxTopologyTransform") && topoSrc.contains("FlxTopoWheelMonitor") && topoSrc.contains("nodeDragGesture"))
    }

    func testSidebarResizeClampingCollapseResetAndPersistence() {
        let suiteName = "flx.sidebar.resize.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suiteName)!
        defer { defaults.removePersistentDomain(forName: suiteName) }

        XCTAssertEqual(FlxSidebarLayoutStore.loadMainWidth(defaults: defaults), 156)
        XCTAssertFalse(FlxSidebarLayoutStore.loadMainCollapsed(defaults: defaults))

        // Drag wider -> clamps at 260
        let wide = FlxSidebarLayoutStore.computeDrag(startWidth: 156, deltaX: 200, isRTL: false, allowCollapse: true, fallbackExpandedWidth: 156)
        XCTAssertEqual(wide.width, 260)
        XCTAssertFalse(wide.collapsed)

        // Drag narrower above threshold -> clamps at 136
        let narrow = FlxSidebarLayoutStore.computeDrag(startWidth: 156, deltaX: -40, isRTL: false, allowCollapse: true, fallbackExpandedWidth: 156)
        XCTAssertEqual(narrow.width, 136)
        XCTAssertFalse(narrow.collapsed)

        // Drag below 100pt threshold -> collapses to 72pt while preserving last expanded width
        let collapsed = FlxSidebarLayoutStore.computeDrag(startWidth: 156, deltaX: -80, isRTL: false, allowCollapse: true, fallbackExpandedWidth: 184)
        XCTAssertTrue(collapsed.collapsed)
        XCTAssertEqual(collapsed.width, 184)

        // Drag right from collapsed 72pt past threshold -> re-expands smoothly
        let reExpanded = FlxSidebarLayoutStore.computeDrag(startWidth: 72, deltaX: 90, isRTL: false, allowCollapse: true, fallbackExpandedWidth: 184)
        XCTAssertFalse(reExpanded.collapsed)
        XCTAssertEqual(reExpanded.width, 162)

        // RTL reverses delta polarity
        let rtlDrag = FlxSidebarLayoutStore.computeDrag(startWidth: 156, deltaX: -44, isRTL: true, allowCollapse: false, fallbackExpandedWidth: 156)
        XCTAssertEqual(rtlDrag.width, 200)

        // Persistence & double-click reset
        FlxSidebarLayoutStore.saveMainWidth(220, defaults: defaults)
        FlxSidebarLayoutStore.saveMainCollapsed(true, defaults: defaults)
        XCTAssertEqual(FlxSidebarLayoutStore.loadMainWidth(defaults: defaults), 220)
        XCTAssertTrue(FlxSidebarLayoutStore.loadMainCollapsed(defaults: defaults))
        let reset = FlxSidebarLayoutStore.resetMain(defaults: defaults)
        XCTAssertEqual(reset.width, 156)
        XCTAssertFalse(reset.collapsed)
        XCTAssertEqual(FlxSidebarLayoutStore.loadMainWidth(defaults: defaults), 156)
        XCTAssertFalse(FlxSidebarLayoutStore.loadMainCollapsed(defaults: defaults))

        // Settings sidebar persistence & reset (no collapse)
        FlxSidebarLayoutStore.saveSettingsWidth(240, defaults: defaults)
        XCTAssertEqual(FlxSidebarLayoutStore.loadSettingsWidth(isRTL: false, defaults: defaults), 240)
        XCTAssertEqual(FlxSidebarLayoutStore.resetSettings(isRTL: false, defaults: defaults), 156)
        XCTAssertEqual(FlxSidebarLayoutStore.loadSettingsWidth(isRTL: false, defaults: defaults), 156)
    }

    func testTopologyPanZoomNodeDragAndFullReset() {
        var topo = FlxTopologyTransform()
        XCTAssertTrue(topo.isDefault)
        XCTAssertEqual(topo.zoomPct, 100)

        // Zoom clamping 50...200
        topo.zoomBy(150)
        XCTAssertEqual(topo.zoomPct, 200)
        topo.zoomBy(-200)
        XCTAssertEqual(topo.zoomPct, 50)
        topo.zoomBy(50)
        XCTAssertEqual(topo.zoomPct, 100)

        // Wheel zoom & trackpad pinch magnification
        topo.zoomByWheelDelta(-40)
        XCTAssertGreaterThan(topo.zoomPct, 100)
        let afterWheel = topo.zoomPct
        topo.zoomByMagnification(0.2)
        XCTAssertGreaterThan(topo.zoomPct, afterWheel)

        // Pan & scale-compensated node drag
        topo.setPan(start: .zero, delta: CGSize(width: 48, height: -24))
        XCTAssertEqual(topo.panOffset, CGSize(width: 48, height: -24))
        topo.zoomPct = 200
        topo.setNodeOffset(key: "self", start: .zero, screenDelta: CGSize(width: 80, height: -40))
        XCTAssertEqual(topo.offset(for: "self").width, 40, accuracy: 0.01)
        XCTAssertEqual(topo.offset(for: "self").height, -20, accuracy: 0.01)
        XCTAssertFalse(topo.isDefault)

        // Reset restores zoom=100, pan=zero, and clears all node offsets
        topo.reset()
        XCTAssertTrue(topo.isDefault)
        XCTAssertEqual(topo.zoomPct, 100)
        XCTAssertEqual(topo.panOffset, .zero)
        XCTAssertTrue(topo.nodeOffsets.isEmpty)
    }

    func testThemeTooltipsZeroChineseLeakAcrossAllNonChineseLocalesAndReactiveHelpRefresh() async throws {
        let packStore = try makeRepoPackStore()
        let defaults = UserDefaults(suiteName: "flx.theme.tip.test.\(UUID().uuidString)") ?? .standard
        let store = GlobalLocaleStore(defaults: defaults, preferredLanguages: ["zh-Hans"], deferArchiveLoad: true, packStore: packStore)
        let expectedSystemTips: [(code: String, expected: String)] = [
            ("zh-CN", "主题：系统"),
            ("zh-TW", "主題：系統"),
            ("en", "Theme: System"),
            ("ja", "テーマ：システム"),
            ("ko", "테마: 시스템"),
            ("fr", "Thème : Système"),
            ("de", "Design: System"),
            ("es", "Tema: Sistema"),
            ("pt", "Tema: Sistema"),
            ("ru", "Тема: Система"),
            ("ar", "المظهر: النظام"),
            ("hi", "थीम: सिस्टम"),
        ]
        let nonChineseCodes = Set(["en", "ja", "ko", "fr", "de", "es", "pt", "ru", "ar", "hi"])
        let nonHanCodes = Set(["en", "ko", "fr", "de", "es", "pt", "ru", "ar", "hi"])
        for check in expectedSystemTips {
            store.setPreference(check.code)
            await store.waitForDynamicPackLoad()
            let sysTip = V1Copy.f(store, "主题：{0}", V1Copy.t(store, "系统"))
            XCTAssertEqual(sysTip, check.expected, "Theme tooltip mismatch for \(check.code)")
            for modeKey in ["系统", "浅色", "深色"] {
                let tip = V1Copy.f(store, "主题：{0}", V1Copy.t(store, modeKey))
                if nonChineseCodes.contains(check.code) {
                    XCTAssertFalse(tip.contains("主题"), "Leaked Simplified Chinese 主题 in \(check.code): \(tip)")
                }
                if nonHanCodes.contains(check.code) {
                    XCTAssertFalse(V1Copy.containsHan(tip), "Leaked Han char in \(check.code): \(tip)")
                }
            }
        }
        let macosRoot = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        let helpersSrc = try String(contentsOf: macosRoot.appendingPathComponent("Sources/FlxMacApp/FlxViewHelpers.swift"), encoding: .utf8)
        XCTAssertTrue(
            helpersSrc.contains("v.help(Text(verbatim: text)).id(text)"),
            "_flxHelp must bind Text(verbatim:) + .id(text) so macOS NSToolTipTag refreshes live on locale switch"
        )
    }
}
