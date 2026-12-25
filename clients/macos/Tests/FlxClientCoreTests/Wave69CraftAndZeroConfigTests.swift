// SPDX-License-Identifier: Apache-2.0

import Foundation
import XCTest
@testable import FlxClientCore

private actor Wave69MockTransport: FlxRpcTransport {
    private(set) var calls: [(method: String, params: JSONValue)] = []
    private var rules: [[String: JSONValue]] = []

    func call(method: String, params: JSONValue, locale: String?) async -> ResponseEnvelope {
        calls.append((method, params))
        let facts: JSONValue
        switch method {
        case "rules.set":
            if let cond = params["condition"], let condType = cond["type"]?.stringValue {
                let val = cond["id"]?.stringValue ?? cond["domain"]?.stringValue ?? ""
                let out = params["outbound"]?.stringValue ?? "direct"
                let rid = "rule-\(val)"
                rules.removeAll { $0["id"]?.stringValue == rid }
                rules.append([
                    "id": .string(rid),
                    "enabled": .bool(true),
                    "condition_type": .string(condType),
                    "condition_value": .string(val),
                    "outbound": .string(out)
                ])
                facts = .object([
                    "state_version": .int(Int64(rules.count)),
                    "action": .string("upsert"),
                    "rule_id": .string(rid),
                    "rules_count": .int(Int64(rules.count)),
                    "persisted": .bool(true),
                    "rules": .array(rules.map { .object($0) }),
                    "node_policies": .object([:])
                ])
            } else {
                facts = .object([
                    "state_version": .int(Int64(rules.count)),
                    "action": .string("upsert"),
                    "rules_count": .int(Int64(rules.count)),
                    "persisted": .bool(true),
                    "rules": .array(rules.map { .object($0) }),
                    "node_policies": .object([:])
                ])
            }
        case "rules.list":
            facts = .object([
                "state_version": .int(Int64(rules.count)),
                "rules": .array(rules.map { .object($0) }),
                "service_packs": .array([]),
                "region_groups": .array([]),
                "node_policies": .object([:])
            ])
        case "pair.create":
            facts = .object([
                "pair_code": .string("FLX-6969"),
                "expires_at_ms": .int(1_900_000_000_000),
                "relay_url": .string("https://relay.flx.local")
            ])
        default:
            facts = .object([:])
        }
        return ResponseEnvelope(
            ok: true, code: .ok, stepId: method, retryable: false, facts: facts,
            activeLocale: locale ?? "zh-Hans", direction: .ltr, messageKey: "ok",
            params: [:], message: "ok", nextAction: nil, diagnostic: nil
        )
    }
}

final class Wave69CraftAndZeroConfigTests: XCTestCase {
    private func makeDefaults() -> UserDefaults {
        let suite = "dev.flx.tests.wave69.\(UUID().uuidString)"
        let d = UserDefaults(suiteName: suite) ?? .standard
        d.removePersistentDomain(forName: suite)
        return d
    }

    @MainActor
    private func makeLocale(_ code: String) -> GlobalLocaleStore {
        let d = makeDefaults()
        let ls = GlobalLocaleStore(defaults: d, preferredLanguages: [code], initialPreference: code)
        ls.setPreference(code)
        return ls
    }

    private func macosRoot() -> URL {
        URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
    }

    // 1. "已自定义 (L2)" completely removed from Settings UI, schema, and 6-locale catalog
    func testCustomizedL2CompletelyRemovedFromUIAndCopy() throws {
        XCTAssertFalse(SettingsSection.allCases.map(\.rawValue).contains("customized"))
        XCTAssertFalse(UiCopyCatalog.allEnglishKeys.contains("iceberg.nav.customized"))
        for (loc, table) in UiCopyCatalog.allTablesForAudit {
            for (k, v) in table {
                XCTAssertFalse(v.contains("已自定义"), "Forbidden '已自定义' in \(loc)[\(k)]")
            }
        }
        let root = macosRoot()
        let settingsSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/SettingsView.swift"), encoding: .utf8)
        XCTAssertFalse(settingsSrc.contains("customizedCount"), "Settings sidebar must not show customizedCount badge")
        XCTAssertFalse(settingsSrc.contains("customizedSection"), "SettingsView must not render L2 customizedSection")

        let icebergSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/IcebergSettingsViews.swift"), encoding: .utf8)
        XCTAssertFalse(icebergSrc.contains("customizedSection"), "IcebergSettingsViews must not define customizedSection")
        XCTAssertFalse(icebergSrc.contains("iceberg.nav.customized"))

        let schemaSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxClientCore/Wave54ConfigSchema.swift"), encoding: .utf8)
        XCTAssertFalse(schemaSrc.contains("iceberg.nav.customized"))
    }

    // 2. Dark Settings sidebar & Home quick-node selection use restrained neutral gray (zero white flashlight bar)
    //    AND left sidebar toggle button stays permanently anchored at top in both expanded & collapsed states.
    func testSoftDarkSelectionTokensPureNeutralLightAndTopAnchoredSidebarToggle() throws {
        let root = macosRoot()
        let paletteSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/FlxThemePalette+SwiftUI.swift"), encoding: .utf8)
        guard let darkRange = paletteSrc.range(of: "static let dark = FlxCraftPalette("),
              let lightRange = paletteSrc.range(of: "static let light = FlxCraftPalette("),
              let resolveRange = paletteSrc.range(of: "static func resolve(") else {
            XCTFail("Missing palette definitions"); return
        }
        let darkBlock = String(paletteSrc[darkRange.lowerBound..<lightRange.lowerBound])
        let lightBlock = String(paletteSrc[lightRange.lowerBound..<resolveRange.lowerBound])

        let hexRe = try NSRegularExpression(pattern: "0x([0-9A-Fa-f]{6})")
        for token in ["sidebarSelectedFill:", "tileSelectedFill:"] {
            guard let line = darkBlock.split(separator: "\n").first(where: { $0.contains(token) }),
                  let m = hexRe.firstMatch(in: String(line), range: NSRange(String(line).startIndex..., in: String(line))),
                  let r = Range(m.range(at: 1), in: String(line)),
                  let val = UInt32(String(line)[r], radix: 16) else {
                XCTFail("Missing dark hex token \(token)"); continue
            }
            let red = Int((val >> 16) & 0xFF), green = Int((val >> 8) & 0xFF), blue = Int(val & 0xFF)
            XCTAssertEqual(red, green, "Dark \(token) must be pure neutral R==G")
            XCTAssertEqual(green, blue, "Dark \(token) must be pure neutral G==B")
            XCTAssertLessThanOrEqual(red, 0x3A, "Dark \(token) luminance must be soft charcoal, never blinding white")
        }

        XCTAssertTrue(lightBlock.contains("sidebarSelectedFill: Color.black.opacity(0.068)"))
        for token in ["sidebarSelectedText:", "tileSelectedFill:"] {
            guard let line = lightBlock.split(separator: "\n").first(where: { $0.contains(token) }),
                  let m = hexRe.firstMatch(in: String(line), range: NSRange(String(line).startIndex..., in: String(line))),
                  let r = Range(m.range(at: 1), in: String(line)),
                  let val = UInt32(String(line)[r], radix: 16) else {
                XCTFail("Missing light hex token \(token)"); continue
            }
            let red = Int((val >> 16) & 0xFF), green = Int((val >> 8) & 0xFF), blue = Int(val & 0xFF)
            XCTAssertEqual(red, green, "Light \(token) must stay crisp neutral-zinc R==G")
            XCTAssertLessThanOrEqual(abs(blue - red), 10, "Light \(token) must keep subtle Swiss-zinc chroma |B-R| <= 10")
        }
        XCTAssertTrue(lightBlock.contains("tileSelectedBorder: Color.black.opacity(0.185)"))

        let settingsSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/SettingsView.swift"), encoding: .utf8)
        XCTAssertTrue(settingsSrc.contains("p.sidebarSelectedFill"))
        XCTAssertTrue(settingsSrc.contains("p.sidebarSelectedText"))
        XCTAssertFalse(settingsSrc.contains("p.chipActiveFill"), "Settings sidebar must not use glaring chipActiveFill")

        let homeSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/HomeOverviewView.swift"), encoding: .utf8)
        XCTAssertTrue(homeSrc.contains("craftElevatedCard(palette: p, cornerRadius: 10)"))
        XCTAssertFalse(homeSrc.contains("p.chipActiveFill"), "Home must not invert to glaring chipActiveFill")

        let mainSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/MainControlWindow.swift"), encoding: .utf8)
        XCTAssertFalse(mainSrc.contains("bottomItems.append(railToggleButton"), "Sidebar toggle must NEVER jump to bottom when collapsed")
        XCTAssertFalse(mainSrc.contains("railToggleButton,\n            FlxBrandMark("), "Expanded sidebar must NOT place collapse toggle to the left of brand logo")
        XCTAssertTrue(
            mainSrc.contains("FlxBrandMark(size: 24, isDark: palette.isDark).flxAny(),\n                flxText(localeStore.ui(\"app.title\"), 13.5, .semibold, palette.textPrimary).flxTrack(-0.25),\n                flxSpacer(0),\n                railToggleButton"),
            "Expanded sidebar header must place [brand flx] on the left + Spacer + collapse toggle on the far right"
        )
        XCTAssertTrue(
            mainSrc.contains("isRailCollapsed\n            ? railToggleButton\n                .flxFlexFrame(maxWidth: .infinity, alignment: .center)"),
            "Collapsed sidebar header must anchor a single centered expand toggle at top with no side-by-side icons"
        )
        XCTAssertFalse(mainSrc.contains("ScrollView(.horizontal)"), "Left sidebar must never introduce a horizontal scrollbar")
    }

    // 3. #073 + Owner #3: NodeDisplayFormatter cleans 12@exclavevpn & recovers localized region names from Regional Indicator flags
    @MainActor
    func testNodeDisplayFormatterCleansExclavevpnAndRecoversFlagRegions() {
        let zh = makeLocale("zh-Hans")
        let en = makeLocale("en")

        // Raw <digits>@<provider> without flag
        XCTAssertEqual(NodeDisplayFormatter.humanizedNodeLabel(rawName: "12@exclavevpn", fallbackIndex: 1, localeStore: zh), "优选线路 1")
        XCTAssertEqual(NodeDisplayFormatter.humanizedNodeLabel(rawName: "12@exclavevpn", fallbackIndex: 2, localeStore: zh), "优选线路 2")
        XCTAssertEqual(NodeDisplayFormatter.humanizedNodeLabel(rawName: "12@exclavevpn", fallbackIndex: 1, localeStore: en), "Preferred Route 1")
        XCTAssertEqual(NodeDisplayFormatter.humanizedNodeLabel(rawName: "12@exclavevpn", protocolName: "vless", localeStore: zh), "VLESS 优选线路")

        // Regional Indicator flags: never leave a bare flag or bare flag + digits
        let nlFlag = "\u{1F1F3}\u{1F1F1}"
        let deFlag = "\u{1F1E9}\u{1F1EA}"
        let usFlag = "\u{1F1FA}\u{1F1F8}"
        let jpFlag = "\u{1F1EF}\u{1F1F5}"
        let sgFlag = "\u{1F1F8}\u{1F1EC}"

        XCTAssertEqual(NodeDisplayFormatter.extractFlagRegionCode(from: "\(nlFlag) 11@shadowsockskeys"), "NL")
        XCTAssertEqual(NodeDisplayFormatter.extractFlagRegionCode(from: "\(deFlag) 12@exclavevpn"), "DE")

        XCTAssertEqual(NodeDisplayFormatter.humanizedNodeLabel(rawName: nlFlag, localeStore: zh), "荷兰")
        XCTAssertEqual(NodeDisplayFormatter.humanizedNodeLabel(rawName: nlFlag, localeStore: en), "Netherlands")
        XCTAssertEqual(NodeDisplayFormatter.humanizedNodeLabel(rawName: "\(nlFlag) 11@shadowsockskeys", localeStore: zh), "荷兰 11")
        XCTAssertEqual(NodeDisplayFormatter.humanizedNodeLabel(rawName: "\(nlFlag)11@shadowsockskeys", localeStore: en), "Netherlands 11")
        XCTAssertEqual(NodeDisplayFormatter.humanizedNodeLabel(rawName: "\(deFlag) 12@exclavevpn", localeStore: zh), "德国 12")
        XCTAssertEqual(NodeDisplayFormatter.humanizedNodeLabel(rawName: "\(deFlag) 12@exclavevpn", localeStore: en), "Germany 12")
        XCTAssertEqual(NodeDisplayFormatter.humanizedNodeLabel(rawName: "\(deFlag) 12", localeStore: zh), "德国 12")
        XCTAssertEqual(NodeDisplayFormatter.humanizedNodeLabel(rawName: "\(usFlag) 03", localeStore: zh), "美国 3")
        XCTAssertEqual(NodeDisplayFormatter.humanizedNodeLabel(rawName: "\(sgFlag) @exclavevpn", localeStore: zh), "新加坡")
        XCTAssertEqual(NodeDisplayFormatter.humanizedNodeLabel(rawName: "\(jpFlag) 东京 01", localeStore: zh), "东京 01")
    }

    // 4. #074: Hero master switch shows gentle inline feedback when missing nodes or network permission
    @MainActor
    func testHeroMasterSwitchGentleInlineFeedbackForMissingNodesAndPermission() async {
        let transport = Wave69MockTransport()
        let defaults = makeDefaults()
        let center = FlxPermissionCenter(
            probe: { $0 == .networkTakeover ? .notEnabled : .optional },
            defaults: defaults,
            openURL: { _ in true }
        )
        let vm = AppViewModel(
            transport: transport,
            localeStore: makeLocale("zh-Hans"),
            nodeOverrideDefaults: defaults,
            permissionCenter: center
        )

        // Case A: 0 routable nodes -> inline missingNodes hint, zero RPC calls
        vm.requestHeroMasterSwitchFromUI(true)
        XCTAssertEqual(vm.masterSwitchInlineHint, .missingNodes)
        XCTAssertFalse(vm.isAddSheetPresented)
        let callsAfterEmpty = await transport.calls.count
        XCTAssertEqual(callsAfterEmpty, 0)

        // Clicking inline CTA opens Add Node sheet and clears hint
        vm.performMasterSwitchInlineHintAction()
        XCTAssertNil(vm.masterSwitchInlineHint)
        XCTAssertTrue(vm.isAddSheetPresented)

        // Case B: Node present, networkTakeover not enabled & unacknowledged -> inline needsNetworkPermission hint
        vm.nodes = [OutboundNode(name: "东京 01", protocolName: "vless", server: "jp.example.com", port: 443)]
        vm.requestHeroMasterSwitchFromUI(true)
        XCTAssertEqual(vm.masterSwitchInlineHint, .needsNetworkPermission)

        // Clicking Authorize CTA clears hint and opens calm pre-prompt
        vm.performMasterSwitchInlineHintAction()
        XCTAssertNil(vm.masterSwitchInlineHint)
        XCTAssertEqual(center.activePrePrompt, .networkTakeover)

        // Toggling OFF always clears any hint
        vm.masterSwitchInlineHint = .missingNodes
        vm.requestHeroMasterSwitchFromUI(false)
        XCTAssertNil(vm.masterSwitchInlineHint)
    }

    // 5. #075: Zero-config Rules & Mesh 1-click guidance
    @MainActor
    func testZeroConfigRecommendedRulesAndQuickPairGuidance() async {
        let transport = Wave69MockTransport()
        let defaults = makeDefaults()
        let center = FlxPermissionCenter(probe: { _ in .enabled }, defaults: defaults, openURL: { _ in true })
        let vm = AppViewModel(
            transport: transport,
            localeStore: makeLocale("zh-Hans"),
            nodeOverrideDefaults: defaults,
            permissionCenter: center
        )

        XCTAssertTrue(vm.userRules.isEmpty)
        let added = await vm.applyRecommendedSplitRules()
        XCTAssertEqual(added, AppViewModel.recommendedSplitRulePresets.count)
        XCTAssertEqual(vm.userRules.count, 3)
        XCTAssertTrue(vm.userRules.contains { $0.conditionValue == "china_direct" && $0.outbound == "direct" })
        XCTAssertTrue(vm.userRules.contains { $0.conditionValue == "sensitive_direct" && $0.outbound == "direct" })
        XCTAssertTrue(vm.userRules.contains { $0.conditionValue == "github" && $0.outbound == "auto:fastest" })

        // Re-running is idempotent (0 duplicates)
        let addedAgain = await vm.applyRecommendedSplitRules()
        XCTAssertEqual(addedAgain, 0)

        // 1-click quick pair guidance respects permission pre-prompt, then opens Pair sheet directly
        XCTAssertFalse(vm.isPairSheetPresented)
        vm.openQuickPairSheet(joinMode: false)
        if center.activePrePrompt == .localNetworkMesh {
            center.confirmPrePrompt()
        }
        XCTAssertTrue(vm.isPairSheetPresented)
        XCTAssertFalse(vm.pairSheetInitialJoinMode)
    }

    // 6. Zero "↩ 发送 / ⇧↩ 换行" input hints, zero architecture jargon, 6-locale parity, zero force unwraps, <= 400 lines
    func testZeroSendHintsZeroArchitectureJargonSixLocaleParityAndCraftInvariants() throws {
        let forbiddenHints = ["↩ 发送", "⇧↩ 换行", "↵ 发送", "⇧↵ 换行", "Return to send", "Enter to send"]
        let forbiddenJargon = ["全系 6 应用", "全系 6 應用", "全系应用", "全系應用", "不联动他端", "本机主权", "本地优先", "产品专属", "all 6 apps"]

        for (loc, table) in UiCopyCatalog.allTablesForAudit {
            for (k, v) in table {
                for bad in forbiddenHints {
                    XCTAssertFalse(v.contains(bad), "Forbidden send hint '\(bad)' in \(loc)[\(k)]")
                }
                for jargon in forbiddenJargon {
                    XCTAssertFalse(v.lowercased().contains(jargon.lowercased()), "Forbidden architecture jargon '\(jargon)' in \(loc)[\(k)]")
                }
            }
        }

        let locales = ["en", "zh-Hans", "zh-Hant", "ja", "de", "ar"]
        let w69Keys = UiCopyCatalogWave69.allEnglishKeys
        XCTAssertGreaterThanOrEqual(w69Keys.count, 30)
        for loc in locales {
            for k in w69Keys {
                XCTAssertTrue(UiCopyCatalog.hasDirectTranslation(key: k, locale: loc), "Missing \(loc)[\(k)]")
                let val = UiCopyCatalog.translate(key: k, chain: [loc]).trimmingCharacters(in: .whitespacesAndNewlines)
                XCTAssertFalse(val.isEmpty, "Empty translation \(loc)[\(k)]")
                for scalar in val.unicodeScalars {
                    let cp = scalar.value
                    XCTAssertFalse((0x1F300...0x1FAFF).contains(cp) || (0x2600...0x27BF).contains(cp), "Forbidden emoji in \(loc)[\(k)]")
                }
            }
        }

        let forcePattern = try NSRegularExpression(pattern: #"([A-Za-z0-9_)\]]|\?)!(?!=)"#)
        let sourcesDir = macosRoot().appendingPathComponent("Sources")
        let enumerator = FileManager.default.enumerator(at: sourcesDir, includingPropertiesForKeys: nil)
        while let url = enumerator?.nextObject() as? URL {
            guard url.pathExtension == "swift" else { continue }
            let src = try String(contentsOf: url, encoding: .utf8)
            for bad in forbiddenHints {
                XCTAssertFalse(src.contains(bad), "Forbidden send hint '\(bad)' in \(url.lastPathComponent)")
            }
            let lines = src.split(separator: "\n", omittingEmptySubsequences: false)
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

        // Verify tabular numerals (.monospacedDigit) & accessibility hooks exist
        let helpersSrc = try String(contentsOf: macosRoot().appendingPathComponent("Sources/FlxMacApp/FlxViewHelpers.swift"), encoding: .utf8)
        XCTAssertTrue(helpersSrc.contains(".monospacedDigit()"))
        XCTAssertTrue(helpersSrc.contains(".accessibilityLabel("))
    }
}
