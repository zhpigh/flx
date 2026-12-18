// SPDX-License-Identifier: Apache-2.0

import Foundation
import XCTest
@testable import FlxClientCore

private struct Wave76NoopTransport: FlxRpcTransport {
    func call(method: String, params: JSONValue, locale: String?) async -> ResponseEnvelope {
        ResponseEnvelope(
            ok: true, code: .ok, stepId: method, retryable: false, facts: .object([:]),
            activeLocale: locale ?? "zh-Hans", direction: .ltr, messageKey: "ok",
            params: [:], message: "ok", nextAction: nil, diagnostic: nil
        )
    }
}

final class Wave76LuxLiveQaTests: XCTestCase {
    private func makeDefaults() -> UserDefaults {
        let suite = "dev.flx.tests.wave76.\(UUID().uuidString)"
        let d = UserDefaults(suiteName: suite) ?? .standard
        d.removePersistentDomain(forName: suite)
        return d
    }

    private func macosRoot() -> URL {
        URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
    }

    // 1. P1 #1: Obsidian #0A0A0A stage preserved, soft 0.5pt hairlines, unboxed micro-luminance Home quick nodes
    func testHomeMicroLuminanceAndSoftDarkBordersPreserveObsidianStage() throws {
        let root = macosRoot()
        let paletteSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/FlxThemePalette+SwiftUI.swift"), encoding: .utf8)
        guard let darkRange = paletteSrc.range(of: "static let dark = FlxCraftPalette("),
              let lightRange = paletteSrc.range(of: "static let light = FlxCraftPalette(") else {
            XCTFail("Missing dark/light palette blocks"); return
        }
        let darkBlock = String(paletteSrc[darkRange.lowerBound..<lightRange.lowerBound])
        XCTAssertTrue(darkBlock.contains("stage: Color(hex: 0x0A0A0A)"), "Dark stage must stay #0A0A0A")
        XCTAssertTrue(darkBlock.contains("cardBorder: Color.white.opacity(0.06)"), "Dark card borders must stay whisper-thin")
        XCTAssertTrue(darkBlock.contains("tileSelectedBorder: Color.white.opacity(0.11)"), "Selected tile border must stay within 0.08-0.12")
        XCTAssertTrue(darkBlock.contains("textSecondary: Color(hex: 0xA3A3A3)"), "Dark secondary ink must be lifted and crisp")

        let homeSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/HomeOverviewView.swift"), encoding: .utf8)
        XCTAssertTrue(homeSrc.contains("Color(hex: 0x151515)"), "Quick-node tiles must use micro-luminance elevated surface")
        XCTAssertTrue(homeSrc.contains("p.tileSelectedFill"))
        XCTAssertTrue(homeSrc.contains("p.tileSelectedBorder"))
    }

    // 2. P1 #2: Strategy B switch ON (#EFEFEF/#0A0A0A) + dark OFF soft gray knob (#9A9A9A), zero hollow app square, zero .app suffix
    func testSwitchDarkOffSoftGrayKnobZeroHollowAppIconAndZeroDotAppSuffix() throws {
        let root = macosRoot()
        let controlsSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/CraftControls.swift"), encoding: .utf8)
        XCTAssertTrue(controlsSrc.contains("Color(hex: 0xEFEFEF)"), "Dark ON track must be #EFEFEF")
        XCTAssertTrue(controlsSrc.contains("Color(hex: 0x0A0A0A)"), "Dark ON knob must be #0A0A0A")
        XCTAssertTrue(controlsSrc.contains("Color(hex: 0x2A2A2A)"), "Dark OFF track must be #2A2A2A")
        XCTAssertTrue(controlsSrc.contains("Color(hex: 0x9A9A9A)"), "Dark OFF knob must be soft gray #9A9A9A across all switches")
        XCTAssertFalse(controlsSrc.contains(": (palette.isDark ? Color(hex: 0xEFEFEF) : Color.white)"), "Dark OFF knob must never use bright #EFEFEF")

        let testerSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/RuleTesterCardView.swift"), encoding: .utf8)
        XCTAssertFalse(testerSrc.contains("flxIcon(\"app\""), "All Apps dropdown must not render a hollow square icon")

        let locales = ["en", "zh-Hans", "zh-Hant", "ja", "de", "ar"]
        for key in ["rules.drag_hint", "rules.drop_hint", "rules.empty_hint"] {
            for loc in locales {
                let text = UiCopyCatalog.translate(key: key, chain: [loc])
                XCTAssertFalse(text.lowercased().contains(".app"), "Engineering suffix '.app' leaked in \(loc)[\(key)]: \(text)")
            }
        }
        XCTAssertTrue(UiCopyCatalog.translate(key: "rules.drag_hint", chain: ["zh-Hans"]).contains("拖入任意应用即可快速建立规则"))
        XCTAssertTrue(UiCopyCatalog.translate(key: "rules.drag_hint", chain: ["en"]).contains("Drop any app to create a rule"))
    }

    // 3. P1 #3: Single primary CTA on Mesh page + zero example.com placeholders in copy & sources
    func testSingleMeshPrimaryCtaAndZeroExampleComPlaceholders() throws {
        let root = macosRoot()
        let devicesSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/DevicesView.swift"), encoding: .utf8)
        XCTAssertFalse(devicesSrc.contains("CraftPrimaryButton("), "Middle column of DevicesView must not duplicate solid-inverted primary CTA")

        let cardsSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/DevicesWave18Cards.swift"), encoding: .utf8)
        XCTAssertTrue(cardsSrc.contains("devices.pair_my_device_cta"), "Right main stage keeps the single primary pairing CTA")

        let locales = ["en", "zh-Hans", "zh-Hant", "ja", "de", "ar"]
        for loc in locales {
            let ph = UiCopyCatalog.translate(key: "mesh.route_placeholder", chain: [loc])
            XCTAssertTrue(ph.contains("github.com"), "Expected realistic github.com placeholder in \(loc): \(ph)")
            XCTAssertFalse(ph.lowercased().contains("example.com"), "Forbidden example.com in \(loc): \(ph)")
        }
        for (loc, table) in UiCopyCatalog.allTablesForAudit {
            for (k, v) in table {
                XCTAssertFalse(v.lowercased().contains("example.com"), "Forbidden example.com in \(loc)[\(k)]: \(v)")
            }
        }

        let sourcesDir = root.appendingPathComponent("Sources")
        let enumerator = FileManager.default.enumerator(at: sourcesDir, includingPropertiesForKeys: nil)
        while let url = enumerator?.nextObject() as? URL {
            guard url.pathExtension == "swift" else { continue }
            let src = try String(contentsOf: url, encoding: .utf8)
            XCTAssertFalse(src.lowercased().contains("example.com"), "Forbidden example.com in \(url.lastPathComponent)")
        }
    }

    // 4. P1 #4: Hide protocol jargon from node rows, remove duplicate Live Connections button,
    //           non-locking Live Connections panel auto-dismisses on Settings / sidebar nav, tightened Settings height
    @MainActor
    func testNodeRowsCleanLiveConnectionsAutoDismissAndSettingsWindowHeight() throws {
        let root = macosRoot()

        let rowsSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/NodeListRows.swift"), encoding: .utf8)
        XCTAssertFalse(rowsSrc.contains("protocolShortBadge"), "Node list rows must hide raw protocol jargon (belongs in Inspector)")

        let globalCardSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/ConnectGlobalControlCard.swift"), encoding: .utf8)
        XCTAssertFalse(globalCardSrc.contains("protocolShortBadge"), "Global exit summary must hide raw protocol jargon")

        let inspectorDrawerSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/ConnectNodeInspectorDrawer.swift"), encoding: .utf8)
        XCTAssertTrue(inspectorDrawerSrc.contains("protocolShortBadge"), "Right Node Details inspector must retain protocol info")

        let tabsSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/ConnectInspectorTabsView.swift"), encoding: .utf8)
        XCTAssertFalse(tabsSrc.contains("liveconn.open_entry"), "Connections|Repair tab bar must not duplicate Live Connections button")

        let mainSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/MainControlWindow.swift"), encoding: .utf8)
        XCTAssertFalse(mainSrc.contains(".sheet(isPresented: liveConnectionsPresented"), "LiveConnections must not use window-locking modal .sheet")
        XCTAssertTrue(mainSrc.contains("if viewModel.liveConnState.isSheetPresented"), "LiveConnections must render non-modally in right stage")

        let appSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/FlxMacApp.swift"), encoding: .utf8)
        XCTAssertTrue(appSrc.contains(".defaultSize(width: 760, height: 520)"), "Settings window height must be tightened to 520pt")

        // Behavioral verification: opening Live Connections then opening Settings or switching page auto-closes Live Connections
        let vm = AppViewModel(transport: Wave76NoopTransport(), nodeOverrideDefaults: makeDefaults())
        var settingsOpened = 0
        vm.icebergState.onOpenSettingsWindow = { settingsOpened += 1 }

        vm.openLiveConnectionsSheet()
        XCTAssertTrue(vm.liveConnState.isSheetPresented)

        vm.openSettings(section: .general)
        XCTAssertFalse(vm.liveConnState.isSheetPresented, "Opening Settings must auto-dismiss Live Connections panel")
        XCTAssertEqual(settingsOpened, 1)
        XCTAssertTrue(vm.icebergState.isSettingsWindowPresented)

        vm.openLiveConnectionsSheet()
        XCTAssertTrue(vm.liveConnState.isSheetPresented)

        vm.selectPage(.rules)
        XCTAssertFalse(vm.liveConnState.isSheetPresented, "Switching sidebar page must auto-dismiss Live Connections panel")
        XCTAssertEqual(vm.activePage, .rules)

        // Switching back to the same underlying page while Live Connections is open also dismisses it
        vm.openLiveConnectionsSheet()
        XCTAssertTrue(vm.liveConnState.isSheetPresented)
        vm.selectPage(.rules)
        XCTAssertFalse(vm.liveConnState.isSheetPresented)
    }

    // 5. Hard invariants: zero Swift force unwraps, <= 400 lines per Swift source file
    func testZeroSwiftForceUnwrapsAndLineLimitAcrossAllSources() throws {
        let root = macosRoot()
        let forcePattern = try NSRegularExpression(pattern: #"([A-Za-z0-9_)\]]|\?)!(?!=)"#)
        let sourcesDir = root.appendingPathComponent("Sources")
        let enumerator = FileManager.default.enumerator(at: sourcesDir, includingPropertiesForKeys: nil)
        while let url = enumerator?.nextObject() as? URL {
            guard url.pathExtension == "swift" else { continue }
            let content = try String(contentsOf: url, encoding: .utf8)
            let lines = content.split(separator: "\n", omittingEmptySubsequences: false)
            XCTAssertLessThanOrEqual(lines.count, 400, "\(url.lastPathComponent) exceeds 400-line cap (\(lines.count))")
            for (idx, line) in lines.enumerated() {
                let code = String(line).components(separatedBy: "//").first ?? ""
                let ns = code as NSString
                XCTAssertNil(
                    forcePattern.firstMatch(in: code, range: NSRange(location: 0, length: ns.length)),
                    "Forbidden Swift force unwrap in \(url.lastPathComponent):\(idx + 1)"
                )
            }
        }
    }

    // 6. Wave 76B: Single unified Strategy B toggle across Rules, Devices, Home, and Settings
    //    (Dark ON: #EFEFEF track + #0A0A0A knob, Dark OFF: #2A2A2A + #9A9A9A,
    //     Light ON: #141414 + #FFFFFF, Light OFF: #D8D8D8 + #FFFFFF, zero native .toggleStyle(.switch))
    func testUnifiedStrategyBToggleAcrossRulesDevicesAndAllMacViews() throws {
        let root = macosRoot()
        let controlsSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/CraftControls.swift"), encoding: .utf8)
        XCTAssertTrue(controlsSrc.contains("? (palette.isDark ? Color(hex: 0xEFEFEF) : Color(hex: 0x141414))"), "ON track must be #EFEFEF in dark and #141414 in light")
        XCTAssertTrue(controlsSrc.contains(": (palette.isDark ? Color(hex: 0x2A2A2A) : Color(hex: 0xD8D8D8))"), "OFF track must be #2A2A2A in dark and #D8D8D8 in light")
        XCTAssertTrue(controlsSrc.contains("? (palette.isDark ? Color(hex: 0x0A0A0A) : Color.white)"), "ON knob must be #0A0A0A in dark and #FFFFFF in light")
        XCTAssertTrue(controlsSrc.contains(": (palette.isDark ? Color(hex: 0x9A9A9A) : Color.white)"), "OFF knob must be #9A9A9A in dark and #FFFFFF in light")
        XCTAssertTrue(controlsSrc.contains("let trackStroke: Color = (palette.isDark && !isOn) ? Color.white.opacity(0.08) : .clear"), "ON state must never draw a white outer ring")
        XCTAssertTrue(controlsSrc.contains("let knobShadow: Color = (palette.isDark && isOn) ? .clear : Color.black.opacity(0.14)"), "Dark ON knob must suppress shadow halo")
        XCTAssertFalse(controlsSrc.contains("Color(hex: 0x111111)"), "Dark ON knob must use #0A0A0A, not #111111")

        for relPath in [
            "Sources/FlxMacApp/RuleOutboundMenu.swift",
            "Sources/FlxMacApp/DevicesWave18Cards.swift",
            "Sources/FlxMacApp/DevicesCircleViews.swift",
            "Sources/FlxMacApp/HomeHeroControlCard.swift",
            "Sources/FlxMacApp/SettingsView.swift"
        ] {
            let src = try String(contentsOf: root.appendingPathComponent(relPath), encoding: .utf8)
            XCTAssertTrue(src.contains("CraftToggleSwitch("), "\(relPath) must use unified CraftToggleSwitch")
        }

        let nativeToggleRe = try NSRegularExpression(pattern: #"\bToggle\s*\("#)
        let macAppDir = root.appendingPathComponent("Sources/FlxMacApp")
        let enumerator = FileManager.default.enumerator(at: macAppDir, includingPropertiesForKeys: nil)
        var switchDefinitions: [String] = []
        while let url = enumerator?.nextObject() as? URL {
            guard url.pathExtension == "swift" else { continue }
            let src = try String(contentsOf: url, encoding: .utf8)
            let range = NSRange(location: 0, length: (src as NSString).length)
            XCTAssertNil(nativeToggleRe.firstMatch(in: src, range: range), "Forbidden native Toggle( in \(url.lastPathComponent)")
            XCTAssertFalse(src.contains(".toggleStyle("), "Forbidden .toggleStyle( in \(url.lastPathComponent)")
            XCTAssertFalse(src.contains("ToggleStyle"), "Forbidden secondary ToggleStyle in \(url.lastPathComponent)")
            if src.contains("func CraftToggleSwitch(") {
                switchDefinitions.append(url.lastPathComponent)
            }
        }
        XCTAssertEqual(switchDefinitions, ["CraftControls.swift"], "Exactly one Strategy B switch definition may exist")
    }
}
