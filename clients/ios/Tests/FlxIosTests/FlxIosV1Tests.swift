// SPDX-License-Identifier: Apache-2.0

import Foundation
import XCTest
@testable import FlxIosModels

final class FlxIosV1Tests: XCTestCase {
    func testV1ReleaseScopeDefaultsAndNavigationContract() {
        let store = FlxIosV1Store()
        XCTAssertFalse(store.scope.showBuiltinAi)
        XCTAssertFalse(store.scope.showLiveConns)
        XCTAssertFalse(store.scope.showV2Devices)
        XCTAssertFalse(store.scope.showTrafficTakeoverToggle)
        XCTAssertTrue(store.scope.openAccessHttpOnly)

        XCTAssertEqual(FlxV1NavItem.desktopPrimary, [.home, .proxy, .mesh])
        XCTAssertEqual(FlxV1NavItem.desktopFooter, [.feedback, .settings])
        XCTAssertEqual(FlxV1NavItem.mobileTabs, [.home, .proxy, .mesh, .feedback, .settings])
        XCTAssertEqual(FlxV1SettingsTab.allCases.count, 6)
    }

    func testHomeSummaryGridHasFourUniformThreeLineCells() {
        let vm = FlxIosViewModel()
        let v1 = FlxIosV1Store()
        let cells = v1.buildHomeSummaryCells(viewModel: vm)
        XCTAssertEqual(cells.count, 4)
        for cell in cells {
            XCTAssertFalse(cell.line1Label.isEmpty)
            XCTAssertFalse(cell.line2Value.isEmpty)
            XCTAssertFalse(cell.line3Detail.isEmpty)
        }
    }

    func testZeroTabFeedbackDraftAndAttachmentCap() {
        var draft = FlxZeroTabFeedbackDraft()
        XCTAssertFalse(draft.canSubmit)
        for i in 1...6 {
            draft.addAttachment("shot-\(i).png")
        }
        XCTAssertEqual(draft.attachments.count, FlxZeroTabFeedbackDraft.maxAttachments)
        XCTAssertTrue(draft.canSubmit)
    }

    func testV1RpcPayloadsForRuleSetsSubFetchMeshStealthBackupAndOpenAccess() {
        let rs = FlxRemoteRuleSet(id: "rs-1", name: "Game", url: "https://example.com/game.mrs", outbound: "proxy")
        let rsUpsert = FlxIosRpcBuilder.rulesetUpsert(rs)
        XCTAssertTrue(rsUpsert.contains("\"ruleset.upsert\""))
        XCTAssertTrue(rsUpsert.contains("\"https:\\/\\/example.com\\/game.mrs\"") || rsUpsert.contains("example.com/game.mrs"))
        XCTAssertTrue(FlxIosRpcBuilder.rulesetList().contains("\"ruleset.list\""))
        XCTAssertTrue(FlxIosRpcBuilder.rulesetRemove(id: "rs-1").contains("\"ruleset.remove\""))
        XCTAssertTrue(FlxIosRpcBuilder.rulesetRefresh(id: "rs-1").contains("\"ruleset.refresh\""))

        let subFetch = FlxIosRpcBuilder.subFetch(url: "https://sub.example/a", name: "Main", fetchVia: .proxy, userAgent: .clash)
        XCTAssertTrue(subFetch.contains("\"sub.fetch\""))
        XCTAssertTrue(subFetch.contains("\"fetch_via\":\"proxy\""))
        XCTAssertTrue(subFetch.contains("\"user_agent\":\"clash\""))

        var selfCfg = FlxMeshSelfDeviceConfig()
        selfCfg.shieldsUp = true
        selfCfg.allowExitNode = true
        selfCfg.subnetSharingEnabled = true
        let devUpd = FlxIosRpcBuilder.meshDeviceUpdate(selfCfg)
        XCTAssertTrue(devUpd.contains("\"mesh.device_update\""))
        XCTAssertTrue(devUpd.contains("\"shields_up\":true"))
        XCTAssertTrue(devUpd.contains("\"allow_exit_node\":true"))
        XCTAssertTrue(FlxIosRpcBuilder.meshSubnetList().contains("\"mesh.subnet_list\""))
        XCTAssertTrue(FlxIosRpcBuilder.meshRelaySet(relayUrl: "https://relay.example").contains("\"mesh.relay_set\""))

        let bExp = FlxIosRpcBuilder.backupExport(passphrase: "secret", outputPath: "/tmp/a.flxbackup")
        XCTAssertTrue(bExp.contains("\"backup.export\""))
        XCTAssertTrue(bExp.contains("a.flxbackup"))
        XCTAssertTrue(bExp.contains("\"path\""))
        XCTAssertTrue(FlxIosRpcBuilder.backupImport(passphrase: "secret", inputPath: "/tmp/a.flxbackup").contains("\"backup.import\""))
        XCTAssertTrue(FlxIosRpcBuilder.configReset().contains("\"config.reset\""))

        var oa = FlxOpenAccessMobileConfig()
        oa.httpEnabled = true
        oa.httpLanCircles = ["personal"]
        let oaSet = FlxIosRpcBuilder.openAccessSet(oa)
        XCTAssertTrue(oaSet.contains("\"open_access.set\""))
        XCTAssertTrue(oaSet.contains("\"stdio_enabled\":false"))
        XCTAssertTrue(oaSet.contains("\"http_enabled\":true"))
    }

    func testMobileChromeColorsAndThemeLabelsContract() {
        XCTAssertEqual(FlxV1ThemeChromeContract.mobileChromeBgLight, "#FFFFFF")
        XCTAssertEqual(FlxV1ThemeChromeContract.mobileChromeBgDark, "#131313")
        XCTAssertEqual(FlxV1ThemeChromeContract.systemBarBgLight, "#FFFFFF")
        XCTAssertEqual(FlxV1ThemeChromeContract.systemBarBgDark, "#131313")
        XCTAssertEqual(FlxV1ThemeChromeContract.canvasBgLight, "#ECECEC")
        XCTAssertEqual(FlxV1ThemeChromeContract.canvasBgDark, "#0A0A0A")
        XCTAssertEqual(FlxV1ThemeChromeContract.themeLabelsZh, ["系统", "浅色", "深色"])
        XCTAssertEqual(FlxV1ThemeChromeContract.themeTooltipsZh, ["主题：系统", "主题：浅色", "主题：深色"])
        XCTAssertEqual(FlxV1ThemeChromeContract.themeLabelsEn, ["System", "Light", "Dark"])
        XCTAssertEqual(FlxV1ThemeChromeContract.themeTooltipsEn, ["Theme: System", "Theme: Light", "Theme: Dark"])
        XCTAssertEqual(FlxV1ThemeChromeContract.localizedThemeTooltip(themeId: "system", locale: "zh-Hans"), "主题：系统")
        XCTAssertEqual(FlxV1ThemeChromeContract.localizedThemeTooltip(themeId: "system", locale: "en"), "Theme: System")
        XCTAssertEqual(FlxV1ThemeChromeContract.localizedThemeTooltip(themeId: "light", locale: "en-US"), "Theme: Light")
        XCTAssertEqual(FlxV1ThemeChromeContract.localizedThemeTooltip(themeId: "dark", locale: "ja"), "テーマ：ダーク")
        XCTAssertFalse(FlxV1ThemeChromeContract.localizedThemeTooltip(themeId: "system", locale: "en").contains("主题："))
        XCTAssertFalse(FlxV1ThemeChromeContract.themeLabelsZh.contains("跟随系统"))
        XCTAssertFalse(FlxV1ThemeChromeContract.sidebarDividerAboveThemeSwitcher)
    }
}
