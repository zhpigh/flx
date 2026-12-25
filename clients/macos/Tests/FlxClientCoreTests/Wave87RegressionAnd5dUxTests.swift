// SPDX-License-Identifier: Apache-2.0

import Foundation
import XCTest
@testable import FlxClientCore

private final class Wave87RegressionTransport: FlxRpcTransport, @unchecked Sendable {
    private let lock = NSLock()
    var stateVersion: UInt64 = 1
    var wireLocale: String = "zh-CN"
    var wireActiveLocale: String = "zh-Hans"
    var selectedOutbound: String = "auto:fastest"
    var nodes: [[String: JSONValue]] = []
    var rules: [[String: JSONValue]] = []
    var latencyResponses: [[NodeLatencyResult]] = []
    var geoStatusEnvelope: ResponseEnvelope?

    private func ok(_ method: String, _ facts: JSONValue, locale: String = "zh-Hans") -> ResponseEnvelope {
        ResponseEnvelope(
            ok: true, code: .ok, stepId: method, retryable: false, facts: facts,
            activeLocale: locale, direction: locale == "ar" ? .rtl : .ltr,
            messageKey: "ok", params: [:], message: "OK", nextAction: nil, diagnostic: nil
        )
    }

    func call(method: String, params: JSONValue, locale: String?) async -> ResponseEnvelope {
        switch method {
        case "status":
            let snap = lock.withLock { (stateVersion, wireLocale, wireActiveLocale, selectedOutbound, nodes.count) }
            return ok(method, .object([
                "state_version": .int(Int64(snap.0)), "mode": .string("rule"),
                "selected_outbound": .string(snap.3), "theme": .string("dark"),
                "effective_theme": .string("dark"), "locale": .string(snap.1),
                "active_locale": .string(snap.2), "fake_ip": .bool(true),
                "sniffing": .bool(true), "kill_switch": .bool(false),
                "node_count": .int(Int64(snap.4)), "active_leases": .int(0),
                "active_isolated_proxies": .int(0), "sysproxy_enabled": .bool(true)
            ]), locale: snap.2)
        case "nodes.list":
            return ok(method, .object(["nodes": .array(lock.withLock { nodes }.map { .object($0) })]))
        case "nodes.test_latency":
            let (ver, batch): (UInt64, [NodeLatencyResult]) = lock.withLock {
                (stateVersion, latencyResponses.isEmpty ? [] : latencyResponses.removeFirst())
            }
            let encoded: [JSONValue] = batch.map { item in
                var obj: [String: JSONValue] = [
                    "name": .string(item.name), "host": .string(item.host),
                    "port": .int(Int64(item.port)), "reachable": .bool(item.reachable)
                ]
                if let rtt = item.rttMs { obj["rtt_ms"] = .int(Int64(rtt)) }
                return .object(obj)
            }
            return ok(method, .object([
                "state_version": .int(Int64(ver)), "results": .array(encoded),
                "tested_count": .int(Int64(batch.count)),
                "reachable_count": .int(Int64(batch.filter(\.reachable).count))
            ]))
        case "rules.list":
            let (ver, list) = lock.withLock { (stateVersion, rules) }
            return ok(method, .object([
                "state_version": .int(Int64(ver)), "rules": .array(list.map { .object($0) }),
                "node_policies": .object([:]), "service_packs": .array([]),
                "region_groups": .array([.object([
                    "target": .string("auto:fastest"), "region": .string("FASTEST"),
                    "node_count": .int(2), "reachable_count": .int(2),
                    "fastest_node": .string("United States 01"), "fastest_rtt_ms": .int(29),
                    "candidates": .array([.string("United States 01")])
                ])])
            ]))
        case "rules.set":
            let cond = params["condition"]
            let cType = cond?["type"]?.stringValue ?? "domain_suffix"
            let cVal: String = {
                switch cType {
                case "service_pack": return cond?["id"]?.stringValue ?? ""
                case "app_process": return cond?["name_or_bundle"]?.stringValue ?? ""
                case "ip_cidr": return cond?["cidr"]?.stringValue ?? ""
                case "api_endpoint": return cond?["host"]?.stringValue ?? ""
                case "process_and_target":
                    return "\(cond?["process"]?.stringValue ?? "") -> \(cond?["target_host"]?.stringValue ?? "")"
                default: return cond?["domain"]?.stringValue ?? ""
                }
            }()
            let outbound = params["outbound"]?.stringValue ?? "auto:fastest"
            let enabled = params["enabled"]?.boolValue ?? true
            let (ver, rid, list): (UInt64, String, [[String: JSONValue]]) = lock.withLock {
                stateVersion += 1
                let id = params["id"]?.stringValue ?? "r-\(rules.count + 1)"
                var row: [String: JSONValue] = [
                    "id": .string(id), "enabled": .bool(enabled),
                    "condition_type": .string(cType), "condition_value": .string(cVal), "outbound": .string(outbound)
                ]
                if let host = cond?["host"]?.stringValue { row["host"] = .string(host) }
                if let port = cond?["port"] { row["port"] = port }
                if let path = cond?["path_prefix"]?.stringValue { row["path_prefix"] = .string(path) }
                if let proc = cond?["process"]?.stringValue { row["process"] = .string(proc) }
                if let th = cond?["target_host"]?.stringValue { row["target_host"] = .string(th) }
                if let inc = cond?["include_children"]?.boolValue { row["include_children"] = .bool(inc) }
                if let note = params["note"]?.stringValue { row["note"] = .string(note) }
                if let idx = rules.firstIndex(where: { $0["id"]?.stringValue == id }) { rules[idx] = row }
                else { rules.append(row) }
                return (stateVersion, id, rules)
            }
            return ok(method, .object([
                "state_version": .int(Int64(ver)), "action": .string("upsert"),
                "rule_id": .string(rid), "rules_count": .int(Int64(list.count)),
                "persisted": .bool(true), "rules": .array(list.map { .object($0) }), "node_policies": .object([:])
            ]))
        case "rules.geosite_status":
            if let env = lock.withLock({ geoStatusEnvelope }) { return env }
            return ResponseEnvelope(
                ok: false, code: .notFound, stepId: method, retryable: false, facts: .object([:]),
                activeLocale: "zh-Hans", direction: .ltr, messageKey: "err.not_found",
                params: [:], message: "method not found", nextAction: nil, diagnostic: nil
            )
        default:
            return ok(method, .object([:]))
        }
    }
}

final class Wave87RegressionAnd5dUxTests: XCTestCase {
    private func makeDefaults() -> UserDefaults {
        let suite = "dev.flx.tests.wave87.\(UUID().uuidString)"
        let d = UserDefaults(suiteName: suite) ?? .standard
        d.removePersistentDomain(forName: suite)
        return d
    }

    private func macosRoot() -> URL {
        URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
    }

    private func containsHanScalar(_ text: String) -> Bool {
        text.unicodeScalars.contains { (0x4E00...0x9FFF).contains($0.value) }
    }

    // 1. 30-option hot switch (< 16ms, zero residual across zh-CN/en/ja/ar RTL) & external flxctl locale sync
    @MainActor
    func testThirteenLocaleHotSwitchLatencyZeroResidualAndExternalSync() async throws {
        XCTAssertEqual(SovereignLanguages.standardCodes.count, 30)
        XCTAssertEqual(SovereignLanguages.standardCodes.prefix(4), ["system", "zh-CN", "zh-TW", "en"])
        XCTAssertEqual(SovereignLanguages.standardCodes.last, "el")
        let repoPacksURL = try XCTUnwrap(DynamicI18nPackStore.discoverRepoPacksDirectory())
        let cacheDir = FileManager.default.temporaryDirectory.appendingPathComponent("flx-w87-i18n-\(UUID().uuidString)", isDirectory: true)
        addTeardownBlock { try? FileManager.default.removeItem(at: cacheDir) }
        let packStore = DynamicI18nPackStore(cacheDirectory: cacheDir, baseURLs: [repoPacksURL.absoluteString])
        _ = await packStore.fetchPack(code: "ja"); _ = await packStore.fetchPack(code: "ar")
        let store = GlobalLocaleStore(defaults: makeDefaults(), preferredLanguages: ["zh-Hans-CN"], deferArchiveLoad: true, initialPreference: "zh-CN", packStore: packStore)
        XCTAssertEqual(store.canonicalSelectorOptions.count, 30)
        XCTAssertEqual(store.canonicalSelectorOptions.map(\.code), SovereignLanguages.standardCodes)

        _ = store.ui("nav.home") // warm up compressed catalog once
        let coreKeys = [
            "nav.home", "nav.nodes", "nav.rules", "nav.mesh", "nav.settings",
            "rules.page_title", "rules.add_btn", "rules.target.direct", "rules.target.reject", "rules.target.auto_fastest"
        ]
        let transitions: [(code: String, dir: TextDirection, title: String, forbidHan: Bool)] = [
            ("zh-CN", .ltr, "分流规则", false),
            ("en", .ltr, "Routing Rules", true),
            ("ja", .ltr, UiCopyCatalog.translate(key: "rules.page_title", chain: ["ja"], packStore: packStore), false),
            ("ar", .rtl, UiCopyCatalog.translate(key: "rules.page_title", chain: ["ar"], packStore: packStore), true),
            ("zh-CN", .ltr, "分流规则", false)
        ]

        var prevSnapshot: [String: String] = [:]
        for step in transitions {
            let t0 = CFAbsoluteTimeGetCurrent()
            store.setPreference(step.code)
            let rendered = Dictionary(uniqueKeysWithValues: coreKeys.map { ($0, store.ui($0)) })
            let elapsedMs = (CFAbsoluteTimeGetCurrent() - t0) * 1000.0

            XCTAssertLessThan(elapsedMs, 16.0, "Hot switch to \(step.code) took \(elapsedMs) ms (>= 16ms)")
            XCTAssertEqual(store.canonicalLanguageCode, step.code)
            XCTAssertEqual(store.direction, step.dir)
            XCTAssertEqual(rendered["rules.page_title"], step.title)
            for key in coreKeys {
                let val = try XCTUnwrap(rendered[key])
                XCTAssertFalse(val.isEmpty)
                XCTAssertNotEqual(val, key)
                if step.forbidHan { XCTAssertFalse(containsHanScalar(val), "Residual Han in \(step.code)[\(key)]: \(val)") }
            }
            if !prevSnapshot.isEmpty {
                XCTAssertNotEqual(rendered["nav.rules"], prevSnapshot["nav.rules"])
                XCTAssertNotEqual(rendered["rules.add_btn"], prevSnapshot["rules.add_btn"])
            }
            prevSnapshot = rendered
        }

        // External `flxctl locale` sync via daemon status + isolated sovereign.prefs.v1 file
        let tmpDir = FileManager.default.temporaryDirectory.appendingPathComponent("flx-w87-\(UUID().uuidString)", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: tmpDir) }
        let prefsStore = SovereignPrefsStore(fileURL: tmpDir.appendingPathComponent("config.json"))
        let transport = Wave87RegressionTransport()
        let vm = AppViewModel(transport: transport, localeStore: store, nodeOverrideDefaults: makeDefaults(), sovereignPrefsStore: prefsStore)

        await vm.refreshIfChanged(force: true)
        XCTAssertEqual(vm.localeStore.canonicalLanguageCode, "zh-CN")

        transport.wireLocale = "ja"; transport.wireActiveLocale = "ja"
        await vm.refreshIfChanged(force: false)
        XCTAssertEqual(vm.localeStore.canonicalLanguageCode, "ja")
        XCTAssertEqual(vm.localeStore.direction, .ltr)
        XCTAssertEqual(vm.localeStore.ui("nav.rules"), UiCopyCatalog.translate(key: "nav.rules", chain: ["ja"]))
        XCTAssertEqual(prefsStore.reloadNow().language, "ja")

        transport.wireLocale = "ar"; transport.wireActiveLocale = "ar"
        await vm.refreshIfChanged(force: false)
        XCTAssertEqual(vm.localeStore.canonicalLanguageCode, "ar")
        XCTAssertEqual(vm.localeStore.direction, .rtl)

        vm.applyExternalSovereignPrefs(SovereignPrefs(language: "en", theme: "dark"))
        XCTAssertEqual(vm.localeStore.canonicalLanguageCode, "en")
        XCTAssertEqual(vm.localeStore.direction, .ltr)
        XCTAssertEqual(vm.localeStore.ui("rules.page_title"), "Routing Rules")
    }

    // 2. Real latency echo: untested -> "—", real probe -> positive ms (never 0 ms), timeout -> soft timeout
    @MainActor
    func testLatencyRealEchoZeroFakeZeroMsAndSoftTimeout() async throws {
        let store = GlobalLocaleStore(defaults: makeDefaults(), preferredLanguages: ["zh-Hans"], initialPreference: "zh-CN")
        let transport = Wave87RegressionTransport()
        transport.nodes = [
            ["name": .string("Untested-JP"), "protocol": .string("vless"), "server": .string("jp.internal"), "port": .int(443)],
            ["name": .string("ZeroBug-SG"), "protocol": .string("hy2"), "server": .string("sg.internal"), "port": .int(443), "last_rtt_ms": .int(0)],
            ["name": .string("Timeout-US"), "protocol": .string("trojan"), "server": .string("us.internal"), "port": .int(443), "last_rtt_ms": .int(25)]
        ]
        let vm = AppViewModel(transport: transport, localeStore: store, nodeOverrideDefaults: makeDefaults())
        await vm.refreshIfChanged(force: true)

        let untested = try XCTUnwrap(vm.nodes.first { $0.name == "Untested-JP" })
        let zeroNode = try XCTUnwrap(vm.nodes.first { $0.name == "ZeroBug-SG" })
        let usNode = try XCTUnwrap(vm.nodes.first { $0.name == "Timeout-US" })
        XCTAssertEqual(vm.latencyDisplay(for: untested), .untested)
        XCTAssertEqual(vm.latencyDisplay(for: zeroNode), .untested)
        XCTAssertEqual(NodeLatencyGuard.formatText(for: vm.latencyDisplay(for: zeroNode), timeoutLabel: store.ui("nodes.timeout")), "—")
        XCTAssertEqual(NodeLatencyGuard.semanticTier(for: .measured(0)), .untested)

        transport.latencyResponses = [[
            NodeLatencyResult(name: "Untested-JP", host: "jp.internal", port: 443, reachable: true, rttMs: 34),
            NodeLatencyResult(name: "ZeroBug-SG", host: "sg.internal", port: 443, reachable: true, rttMs: 0),
            NodeLatencyResult(name: "Timeout-US", host: "us.internal", port: 443, reachable: false, rttMs: nil)
        ]]
        await vm.testLatency()

        XCTAssertEqual(vm.latencyDisplay(for: untested), .measured(34))
        XCTAssertEqual(vm.latencyDisplay(for: zeroNode), .measured(1))
        XCTAssertEqual(vm.latencyDisplay(for: usNode), .timeout)
        XCTAssertEqual(NodeLatencyGuard.formatText(for: .measured(34), timeoutLabel: store.ui("nodes.timeout")), "34 ms")
        XCTAssertEqual(NodeLatencyGuard.formatText(for: .measured(1), timeoutLabel: store.ui("nodes.timeout")), "1 ms")
        XCTAssertEqual(NodeLatencyGuard.formatText(for: .timeout, timeoutLabel: store.ui("nodes.timeout")), store.ui("nodes.timeout"))
        XCTAssertEqual(NodeLatencyGuard.semanticTier(for: .measured(34)), .fast)
        XCTAssertEqual(NodeLatencyGuard.semanticTier(for: .timeout), .timeout)

        transport.stateVersion += 1
        await vm.refreshIfChanged(force: true)
        XCTAssertEqual(vm.latencyDisplay(for: usNode), .timeout)

        let paletteSrc = try String(contentsOf: macosRoot().appendingPathComponent("Sources/FlxMacApp/FlxThemePalette+SwiftUI.swift"), encoding: .utf8)
        XCTAssertTrue(paletteSrc.contains("case .timeout:\n        return palette.timeoutText"))
        XCTAssertTrue(paletteSrc.contains("return ms > 0 ? \"\\(ms) ms\" : \"—\""))
    }

    // 3. Mesh zero-device clean single-focus state & owner Home/Rail redlines
    @MainActor
    func testMeshZeroDeviceCleanSingleFocusAndMinimalHomeRedlines() throws {
        let vm = AppViewModel(
            transport: Wave87RegressionTransport(),
            localeStore: GlobalLocaleStore(defaults: makeDefaults(), preferredLanguages: ["zh-Hans"], initialPreference: "zh-CN"),
            nodeOverrideDefaults: makeDefaults()
        )
        XCTAssertTrue(vm.unifiedMeshDevices.isEmpty)
        XCTAssertTrue(vm.activeCircleMeshDevices.isEmpty)
        XCTAssertTrue(vm.pendingPairRequests.isEmpty)
        XCTAssertEqual(AppPage.sidebarPrimaryPages, [.home, .connect, .devices])

        let root = macosRoot()
        let devicesSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/DevicesView.swift"), encoding: .utf8)
        let emptyIdx = try XCTUnwrap(devicesSrc.range(of: "if devices.isEmpty && viewModel.pendingPairRequests.isEmpty")?.lowerBound)
        let splitIdx = try XCTUnwrap(devicesSrc.range(of: "CraftResizableSplitDivider")?.lowerBound)
        XCTAssertLessThan(emptyIdx, splitIdx, "Zero-device guard must short-circuit before 2-column split")
        XCTAssertTrue(devicesSrc.contains("DevicesZeroEmptyStateView("))

        let cardsSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/DevicesWave18Cards.swift"), encoding: .utf8)
        let zeroStart = try XCTUnwrap(cardsSrc.range(of: "func DevicesZeroEmptyStateView(")?.lowerBound)
        let zeroBody = String(cardsSrc[zeroStart...])
        XCTAssertTrue(zeroBody.contains("devices.empty_title"))
        XCTAssertTrue(zeroBody.contains("devices.empty_hint"))
        XCTAssertTrue(zeroBody.contains("devices.pair_scan_cta"))
        XCTAssertTrue(zeroBody.contains("devices.enter_code_btn"))
        XCTAssertFalse(zeroBody.contains("devices.pair_my_device_cta"))

        let homeSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/HomeOverviewView.swift"), encoding: .utf8)
        XCTAssertFalse(homeSrc.contains("quickNodesCard"))
        XCTAssertTrue(homeSrc.contains("HomeHeroControlCard("))
        XCTAssertTrue(homeSrc.contains("proxyCard"))
        XCTAssertTrue(homeSrc.contains("meshCard"))
    }

    // 4. 5D M:N multi-outbound binding, .flx MagicDNS rule formatting, GeoPack status & 12-locale parity
    @MainActor
    func testFiveDimMultiOutboundMnBindingMagicDnsGeoStatusAndStaticRedlines() async throws {
        let zh = GlobalLocaleStore(defaults: makeDefaults(), preferredLanguages: ["zh-Hans"], initialPreference: "zh-CN")
        let transport = Wave87RegressionTransport()
        transport.nodes = [
            ["name": .string("[www.v2nodes.com] vless-JP-08"), "protocol": .string("vless"), "server": .string("jp.internal"), "port": .int(443), "last_rtt_ms": .int(28)],
            ["name": .string("United States 01"), "protocol": .string("trojan"), "server": .string("us.internal"), "port": .int(443), "last_rtt_ms": .int(115)],
            ["name": .string("Tokyo-Dedicated"), "protocol": .string("hy2"), "server": .string("tyo.internal"), "port": .int(443), "last_rtt_ms": .int(41)],
            ["name": .string("Hong Kong 01"), "protocol": .string("ss"), "server": .string("hk.internal"), "port": .int(443), "last_rtt_ms": .int(0)]
        ]
        let vm = AppViewModel(transport: transport, localeStore: zh, nodeOverrideDefaults: makeDefaults())
        await vm.refreshIfChanged(force: true)
        await vm.setNodeOverridePolicy(.ruleOnly, for: "Tokyo-Dedicated")

        let ok1 = await vm.upsertRule(id: "mn-1", condition: .servicePack(id: "openai"), outbound: "United States 01")
        let ok2 = await vm.upsertRule(id: "mn-2", condition: .appProcess(nameOrBundle: "Cursor", includeChildren: true), outbound: "Tokyo-Dedicated")
        let ok3 = await vm.upsertRule(id: "mn-3", condition: .domainSuffix(domain: "nas.work.flx"), outbound: "direct")
        let ok4 = await vm.upsertRule(id: "mn-4", condition: .apiEndpoint(host: "api.github.com", port: 443, pathPrefix: "/v1"), outbound: "auto:fastest")
        let ok5 = await vm.upsertRule(id: "mn-5", condition: .processAndTarget(process: "Safari", targetHost: "ads.example.com"), outbound: "reject")
        XCTAssertTrue(ok1 && ok2 && ok3 && ok4 && ok5)
        XCTAssertEqual(vm.distinctEnabledRuleOutboundTargets.count, 5)

        let switched = await vm.updateRuleOutbound(id: "mn-1", outbound: "[www.v2nodes.com] vless-JP-08")
        XCTAssertTrue(switched)
        XCTAssertEqual(vm.userRules.first(where: { $0.id == "mn-1" })?.outbound, "[www.v2nodes.com] vless-JP-08")
        XCTAssertEqual(vm.humanizedRuleOutboundLabel(for: "[www.v2nodes.com] vless-JP-08"), "日本 8")

        let opts = vm.ruleOutboundMenuOptions(currentTarget: "Offline-Custom-Node", includeRttHint: true)
        XCTAssertEqual(opts.first?.wireTarget, "auto:fastest")
        XCTAssertEqual(opts.first?.rttText, "29 ms")
        let specificOpts = opts.filter { $0.category == .specificNode }
        XCTAssertEqual(specificOpts.first?.wireTarget, "[www.v2nodes.com] vless-JP-08")
        XCTAssertEqual(specificOpts.first?.displayLabel, "日本 8")
        XCTAssertEqual(specificOpts.first?.rttText, "28 ms")
        XCTAssertNil(try XCTUnwrap(specificOpts.first { $0.wireTarget == "Hong Kong 01" }).rttText)
        XCTAssertTrue(specificOpts.contains { $0.wireTarget == "Tokyo-Dedicated" })
        XCTAssertTrue(specificOpts.contains { $0.wireTarget == "Offline-Custom-Node" && $0.isSelected })

        // .flx MagicDNS recognition, circle extraction & formatting
        XCTAssertTrue(RuleTargetFormatter.isMagicDnsDomain("nas.flx"))
        XCTAssertTrue(RuleTargetFormatter.isMagicDnsDomain("https://NAS.Work.FLX:8443/status?token=secret"))
        XCTAssertTrue(RuleTargetFormatter.isMagicDnsDomain("*.personal.flx"))
        for bad in [".flx", "flx", "a..flx", "myflx.com", ""] { XCTAssertFalse(RuleTargetFormatter.isMagicDnsDomain(bad)) }
        XCTAssertEqual(RuleTargetFormatter.magicDnsCircleHint(for: "nas.work.flx"), "work")
        XCTAssertNil(RuleTargetFormatter.magicDnsCircleHint(for: "nas.flx"))

        let magicRule = UserRuleView(id: "m1", conditionType: "domain_suffix", conditionValue: "NAS.Work.FLX", outbound: "direct")
        XCTAssertTrue(RuleTargetFormatter.isMagicDnsRule(magicRule))
        XCTAssertEqual(RuleTargetFormatter.humanRuleTitle(for: magicRule, servicePacks: [], localeStore: zh), "nas.work.flx")
        XCTAssertEqual(RuleTargetFormatter.magicDnsSubtitle(for: magicRule, localeStore: zh), "畅联内网 · work.flx")
        let plainMagic = UserRuleView(id: "m2", conditionType: "domain_suffix", conditionValue: "nas.flx", outbound: "direct")
        XCTAssertEqual(RuleTargetFormatter.magicDnsSubtitle(for: plainMagic, localeStore: zh), "畅联内网域名 · .flx")

        // GeoSite/GeoIP hot-reload status + silent degradation on legacy daemon
        await vm.refreshGeoPackStatus()
        XCTAssertNil(vm.geoPackStatus)
        XCTAssertNil(vm.activeToast)

        transport.geoStatusEnvelope = ResponseEnvelope(
            ok: true, code: .ok, stepId: "rules.geosite_status", retryable: false,
            facts: .object([
                "state_version": .int(9),
                "geosite": .object([
                    "loaded": .bool(true), "source": .string("disk"), "pack_version": .string("2026.12"),
                    "geoip_cidr_count": .int(420), "geosite_domain_count": .int(1850),
                    "tags": .array([.string("CN"), .string("AI")]), "updated_at_unix_secs": .int(1_765_000_000),
                    "recovered_from_backup": .bool(false), "integrity_verified": .bool(true)
                ])
            ]),
            activeLocale: "zh-Hans", direction: .ltr, messageKey: "ok", params: [:], message: "OK", nextAction: nil, diagnostic: nil
        )
        await vm.refreshRules()
        let geo = try XCTUnwrap(vm.geoPackStatus)
        XCTAssertTrue(geo.shouldDisplayStatusHint && geo.isHotReloaded)
        XCTAssertEqual(geo.formattedStatusHint(localeStore: zh), "Geo 规则已热更 · 1850 域名 / 420 网段")

        let builtinGeo = GeoPackStatusSnapshot(loaded: true, source: "builtin", packVersion: "builtin-v1", geoipCidrCount: 14, geositeDomainCount: 10)
        XCTAssertEqual(builtinGeo.formattedStatusHint(localeStore: zh), "内置 Geo 规则 · 10 域名 / 14 网段")

        // 12-locale copy parity for all Wave 87 keys
        let all12 = ["en", "zh-Hans", "zh-Hant", "ja", "de", "ar", "ko", "fr", "es", "pt", "ru", "hi"]
        let w87Keys = UiCopyCatalogWave87.allEnglishKeys
        XCTAssertEqual(w87Keys.count, 7)
        for key in w87Keys {
            for loc in all12 {
                XCTAssertTrue(UiCopyCatalog.hasDirectTranslation(key: key, locale: loc), "Missing \(loc)[\(key)]")
                XCTAssertFalse(UiCopyCatalog.translate(key: key, chain: [loc]).trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
            for zhLoc in ["zh-Hans", "zh-Hant"] {
                let val = UiCopyCatalog.translate(key: key, chain: [zhLoc])
                XCTAssertFalse(val.contains("(") || val.contains(")") || val.contains(","), "Half-width punctuation in \(zhLoc)[\(key)]: \(val)")
            }
        }
    }
}
