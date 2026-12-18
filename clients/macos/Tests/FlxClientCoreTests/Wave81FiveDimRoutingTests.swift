// SPDX-License-Identifier: Apache-2.0

import Foundation
import XCTest
@testable import FlxClientCore

private final class Wave81RoutingTransport: FlxRpcTransport, @unchecked Sendable {
    struct RecordedCall: Sendable { let method: String; let params: JSONValue }
    private let lock = NSLock()
    var calls: [RecordedCall] = []
    var rules: [JSONValue] = []
    var nodes: [[String: JSONValue]] = []
    var latencyResponses: [[NodeLatencyResult]] = []
    var failLatencyRpc: Bool = false
    var stateVersion: UInt64 = 1

    func recordedCalls() -> [RecordedCall] { lock.withLock { calls } }

    private func okEnv(_ method: String, _ facts: JSONValue) -> ResponseEnvelope {
        ResponseEnvelope(
            ok: true, code: .ok, stepId: method, retryable: false, facts: facts,
            activeLocale: "zh-Hans", direction: .ltr, messageKey: "ok",
            params: [:], message: "OK", nextAction: nil, diagnostic: nil
        )
    }

    func call(method: String, params: JSONValue, locale: String?) async -> ResponseEnvelope {
        lock.withLock { calls.append(RecordedCall(method: method, params: params)) }
        switch method {
        case "status":
            let (ver, nodeCount) = lock.withLock { (stateVersion, nodes.count) }
            return okEnv(method, .object([
                "state_version": .int(Int64(ver)), "mode": .string("rule"),
                "selected_outbound": .string("JP-01"), "theme": .string("dark"),
                "effective_theme": .string("dark"), "locale": .string("zh-CN"),
                "active_locale": .string("zh-Hans"), "fake_ip": .bool(true),
                "sniffing": .bool(true), "kill_switch": .bool(false),
                "node_count": .int(Int64(nodeCount)), "active_leases": .int(0),
                "active_isolated_proxies": .int(0), "sysproxy_enabled": .bool(true)
            ]))
        case "nodes.list":
            let list = lock.withLock { nodes }
            return okEnv(method, .object(["nodes": .array(list.map { .object($0) })]))
        case "rules.list":
            let (ver, curRules) = lock.withLock { (stateVersion, rules) }
            return okEnv(method, .object([
                "state_version": .int(Int64(ver)),
                "rules": .array(curRules),
                "node_policies": .object([:]),
                "service_packs": .array([]),
                "region_groups": .array([])
            ]))
        case "rules.set":
            let cond = params["condition"]
            let cType = cond?["type"]?.stringValue ?? "domain_suffix"
            let cVal: String = {
                switch cType {
                case "app_process": return cond?["name_or_bundle"]?.stringValue ?? ""
                case "ip_cidr": return cond?["cidr"]?.stringValue ?? ""
                default: return cond?["domain"]?.stringValue ?? ""
                }
            }()
            let outbound = params["outbound"]?.stringValue ?? "auto:fastest"
            let includeChildren = cond?["include_children"]?.boolValue
            let note = params["note"]?.stringValue
            let (ver, newId, curRules): (UInt64, String, [JSONValue]) = lock.withLock {
                stateVersion += 1
                let rid = "rule-\(rules.count + 1)"
                var row: [String: JSONValue] = [
                    "id": .string(rid), "enabled": .bool(true),
                    "condition_type": .string(cType), "condition_value": .string(cVal),
                    "outbound": .string(outbound)
                ]
                if let includeChildren { row["include_children"] = .bool(includeChildren) }
                if let note { row["note"] = .string(note) }
                rules.append(.object(row))
                return (stateVersion, rid, rules)
            }
            return okEnv(method, .object([
                "state_version": .int(Int64(ver)), "action": .string("upsert"),
                "rule_id": .string(newId), "rules_count": .int(Int64(curRules.count)),
                "persisted": .bool(true), "rules": .array(curRules), "node_policies": .object([:])
            ]))
        case "rules.test":
            let target = params["target"]?.stringValue ?? ""
            let (ver, matched): (UInt64, JSONValue?) = lock.withLock {
                let hit = rules.first {
                    ($0["condition_type"]?.stringValue == "domain_suffix"
                        && $0["condition_value"]?.stringValue?.lowercased() == target.lowercased())
                }
                return (stateVersion, hit)
            }
            if let hit = matched, let rid = hit["id"]?.stringValue, let out = hit["outbound"]?.stringValue {
                return okEnv(method, .object([
                    "state_version": .int(Int64(ver)), "input_target": .string(target),
                    "canonical_host": .string(target), "mode": .string("rule"),
                    "matched_layer": .string("user_rule"), "matched_rule_id": .string(rid),
                    "matched_rule": .string(rid), "matched_source": .string("user_rule:domain_suffix"),
                    "target_policy": .string(out), "resolved_outbound": .string("JP-01"),
                    "fail_closed": .bool(false), "fallback_candidates": .array([])
                ]))
            }
            return okEnv(method, .object([
                "state_version": .int(Int64(ver)), "input_target": .string(target),
                "canonical_host": .string(target), "mode": .string("rule"),
                "matched_layer": .string("global_default"), "matched_rule": .string("default"),
                "matched_source": .string("default_outbound"), "target_policy": .string("auto:fastest"),
                "resolved_outbound": .string("JP-01"), "fail_closed": .bool(false),
                "fallback_candidates": .array([])
            ]))
        case "nodes.test_latency":
            let (shouldFail, results, ver): (Bool, [NodeLatencyResult], UInt64) = lock.withLock {
                let next = latencyResponses.isEmpty ? [] : latencyResponses.removeFirst()
                return (failLatencyRpc, next, stateVersion)
            }
            if shouldFail {
                return ResponseEnvelope(
                    ok: false, code: .internalError, stepId: method, retryable: true,
                    facts: .object([:]), activeLocale: "zh-Hans", direction: .ltr,
                    messageKey: "err.timeout", params: [:], message: "timeout",
                    nextAction: nil, diagnostic: nil
                )
            }
            let encoded: [JSONValue] = results.map { item in
                var obj: [String: JSONValue] = [
                    "name": .string(item.name), "host": .string(item.host),
                    "port": .int(Int64(item.port)), "reachable": .bool(item.reachable)
                ]
                if let rtt = item.rttMs { obj["rtt_ms"] = .int(Int64(rtt)) }
                return .object(obj)
            }
            return okEnv(method, .object([
                "state_version": .int(Int64(ver)), "results": .array(encoded),
                "tested_count": .int(Int64(results.count)),
                "reachable_count": .int(Int64(results.filter(\.reachable).count))
            ]))
        default:
            return okEnv(method, .object([:]))
        }
    }
}

final class Wave81FiveDimRoutingTests: XCTestCase {
    private func makeDefaults() -> UserDefaults {
        let suite = "dev.flx.tests.wave81.\(UUID().uuidString)"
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

    private func makeSyntheticApp(
        in dir: URL, folder: String, displayName: String?, executable: String?, bundleId: String?
    ) throws -> URL {
        let appURL = dir.appendingPathComponent(folder, isDirectory: true)
        let contents = appURL.appendingPathComponent("Contents", isDirectory: true)
        try FileManager.default.createDirectory(at: contents, withIntermediateDirectories: true)
        var plist: [String: Any] = [:]
        if let displayName { plist["CFBundleDisplayName"] = displayName }
        if let executable { plist["CFBundleExecutable"] = executable }
        if let bundleId { plist["CFBundleIdentifier"] = bundleId }
        let data = try PropertyListSerialization.data(fromPropertyList: plist, format: .xml, options: 0)
        try data.write(to: contents.appendingPathComponent("Info.plist"))
        return appURL
    }

    // 1. `.app` Bundle parsing, direct drop rule creation (includeChildren=true), & non-`.app` friendly rejection
    @MainActor
    func testDroppedAppBundleParsingAndFriendlyNonAppRejection() async throws {
        let tmpDir = FileManager.default.temporaryDirectory
            .appendingPathComponent("flx-w81-drop-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tmpDir, withIntermediateDirectories: true)
        addTeardownBlock { try? FileManager.default.removeItem(at: tmpDir) }

        let cursorURL = try makeSyntheticApp(
            in: tmpDir, folder: "Cursor.app", displayName: "Cursor",
            executable: "Cursor", bundleId: "com.todesktop.230313mzl4w4u92"
        )
        let meta = try XCTUnwrap(AppBundleInspector.inspectAppBundle(at: cursorURL))
        XCTAssertEqual(meta.displayName, "Cursor"); XCTAssertEqual(meta.executableName, "Cursor")
        XCTAssertEqual(meta.bundleId, "com.todesktop.230313mzl4w4u92")

        let txtFile = tmpDir.appendingPathComponent("notes.txt")
        try Data("hello".utf8).write(to: txtFile)
        let plainFolder = tmpDir.appendingPathComponent("Documents", isDirectory: true)
        try FileManager.default.createDirectory(at: plainFolder, withIntermediateDirectories: true)
        let fakeAppFile = tmpDir.appendingPathComponent("NotABundle.app")
        try Data("not a directory".utf8).write(to: fakeAppFile)

        XCTAssertNil(AppBundleInspector.inspectAppBundle(at: txtFile))
        XCTAssertNil(AppBundleInspector.inspectAppBundle(at: plainFolder))
        XCTAssertNil(AppBundleInspector.inspectAppBundle(at: fakeAppFile))

        let transport = Wave81RoutingTransport()
        let ls = GlobalLocaleStore(defaults: makeDefaults(), preferredLanguages: ["zh-Hans"], initialPreference: "zh-CN")
        let vm = AppViewModel(transport: transport, localeStore: ls, nodeOverrideDefaults: makeDefaults())

        let rejectedTxt = await vm.createRuleFromDroppedFileURL(txtFile)
        XCTAssertFalse(rejectedTxt); XCTAssertTrue(vm.isRuleFeedbackError)
        XCTAssertEqual(vm.ruleFeedbackMessage, "请拖入应用图标或 .app 程序")

        let acceptedApp = await vm.createRuleFromDroppedFileURL(cursorURL)
        XCTAssertTrue(acceptedApp); XCTAssertFalse(vm.isRuleFeedbackError)
        XCTAssertEqual(vm.ruleFeedbackMessage, "已添加 Cursor（含子进程）分流规则")
        XCTAssertEqual(vm.userRules.count, 1)
        XCTAssertEqual(vm.userRules.first?.conditionType, "app_process")
        XCTAssertEqual(vm.userRules.first?.conditionValue, "Cursor")
        XCTAssertEqual(vm.userRules.first?.includeChildren, true)

        let setCall = try XCTUnwrap(transport.recordedCalls().first { $0.method == "rules.set" })
        XCTAssertEqual(setCall.params["condition"]?["type"], .string("app_process"))
        XCTAssertEqual(setCall.params["condition"]?["name_or_bundle"], .string("Cursor"))
        XCTAssertEqual(setCall.params["condition"]?["include_children"], .bool(true))
    }

    // 2. Live Connections host port stripping & 1-click "Set as Rule" payload + inline banner
    @MainActor
    func testLiveConnectionPortStrippingAndOneClickSetAsRule() async throws {
        XCTAssertEqual(RuleTargetFormatter.liveConnectionRuleHost(from: "api.github.com:443"), "api.github.com")
        XCTAssertEqual(RuleTargetFormatter.liveConnectionRuleHost(from: "[2001:db8::1]:8443"), "2001:db8::1")
        XCTAssertEqual(RuleTargetFormatter.liveConnectionRuleHost(from: "user:secret@cdn.example.com:443?k=1"), "cdn.example.com")
        XCTAssertEqual(RuleTargetFormatter.liveConnectionRuleHost(from: "1.1.1.1:443"), "1.1.1.1")
        XCTAssertEqual(RuleTargetFormatter.liveConnectionRuleHost(from: "—"), "")

        let transport = Wave81RoutingTransport()
        let ls = GlobalLocaleStore(defaults: makeDefaults(), preferredLanguages: ["zh-Hans"], initialPreference: "zh-CN")
        let vm = AppViewModel(transport: transport, localeStore: ls, nodeOverrideDefaults: makeDefaults())

        let okDomain = await vm.createRuleFromLiveConnection(target: "api.github.com:443", outbound: "auto:JP")
        XCTAssertTrue(okDomain)
        XCTAssertFalse(vm.liveConnState.isStatusBannerError)
        XCTAssertEqual(vm.liveConnState.statusBanner, "已为 api.github.com 创建规则")

        let setCall = try XCTUnwrap(transport.recordedCalls().first { $0.method == "rules.set" })
        XCTAssertEqual(setCall.params["condition"]?["type"], .string("domain_suffix"))
        XCTAssertEqual(setCall.params["condition"]?["domain"], .string("api.github.com"))
        XCTAssertEqual(setCall.params["outbound"], .string("auto:JP"))

        let okIp = await vm.createRuleFromLiveConnection(target: "1.1.1.1:443", outbound: "direct")
        XCTAssertTrue(okIp)
        XCTAssertTrue(vm.userRules.contains { $0.conditionType == "ip_cidr" && $0.conditionValue == "1.1.1.1/32" })
    }

    // 3. Full URL clean domain extraction (zero query/credential leak) + 1-click "Create Rule for Domain"
    @MainActor
    func testFullUrlCleanDomainExtractionAndRuleTesterOneClickCreate() async throws {
        let parsed = try XCTUnwrap(RuleTargetFormatter.sanitizeRuleTestTarget(
            from: "https://alice:topsecret@api.github.com/repos/foo?token=bar&x=1#section"
        ))
        XCTAssertEqual(parsed.host, "api.github.com")
        XCTAssertEqual(parsed.port, 443)
        XCTAssertEqual(parsed.path, "/repos/foo")

        let withPort = try XCTUnwrap(RuleTargetFormatter.sanitizeRuleTestTarget(from: "http://example.org:8080/v1?secret=99"))
        XCTAssertEqual(withPort.host, "example.org")
        XCTAssertEqual(withPort.port, 8080)
        XCTAssertEqual(withPort.path, "/v1")

        let transport = Wave81RoutingTransport()
        let ls = GlobalLocaleStore(defaults: makeDefaults(), preferredLanguages: ["zh-Hans"], initialPreference: "zh-CN")
        let vm = AppViewModel(transport: transport, localeStore: ls, nodeOverrideDefaults: makeDefaults())

        await vm.testRule(target: "https://alice:secret@api.github.com/repos/foo?bar=1#frag")
        let testCall = try XCTUnwrap(transport.recordedCalls().first { $0.method == "rules.test" })
        XCTAssertEqual(testCall.params["target"], .string("api.github.com"))
        XCTAssertFalse((testCall.params["target"]?.stringValue ?? "").contains("bar=1"))
        XCTAssertFalse((testCall.params["target"]?.stringValue ?? "").contains("secret"))

        let res1 = try XCTUnwrap(vm.lastRuleTestResult)
        XCTAssertTrue(vm.canQuickCreateRuleForTestResult(res1))
        let verdict1 = vm.formatRuleTestVerdict(res1)
        XCTAssertFalse(verdict1.contains("default_outbound"))
        XCTAssertFalse(verdict1.contains("domain_suffix"))

        let created = await vm.createRuleFromTestResult(res1)
        XCTAssertTrue(created)
        XCTAssertEqual(vm.ruleFeedbackMessage, "已为 api.github.com 创建规则")
        let res2 = try XCTUnwrap(vm.lastRuleTestResult)
        XCTAssertFalse(vm.canQuickCreateRuleForTestResult(res2), "Button must hide once dedicated domain rule exists")
        let verdict2 = vm.formatRuleTestVerdict(res2)
        XCTAssertTrue(verdict2.contains("域名"))
        XCTAssertFalse(verdict2.contains("domain_suffix"))
    }

    // 4. Paired Mesh path/egress summaries & Speed Test zero-fake-state (no fake 0 ms, stale RTT overridden on timeout)
    @MainActor
    func testMeshPathEgressSummaryAndSpeedTestZeroFakeState() async throws {
        let transport = Wave81RoutingTransport()
        transport.nodes = [
            ["name": .string("JP-01"), "protocol": .string("vless"), "server": .string("jp.internal"), "port": .int(443), "last_rtt_ms": .int(45)],
            ["name": .string("US-01"), "protocol": .string("ss"), "server": .string("us.internal"), "port": .int(443), "last_rtt_ms": .int(0)]
        ]
        let ls = GlobalLocaleStore(defaults: makeDefaults(), preferredLanguages: ["zh-Hans"], initialPreference: "zh-CN")
        let vm = AppViewModel(transport: transport, localeStore: ls, nodeOverrideDefaults: makeDefaults())
        await vm.refreshIfChanged(force: true)

        let jp01 = try XCTUnwrap(vm.nodes.first { $0.name == "JP-01" })
        let us01 = try XCTUnwrap(vm.nodes.first { $0.name == "US-01" })
        XCTAssertEqual(vm.latencyDisplay(for: us01), .untested, "0 ms from daemon must never show as fake green 0 ms")

        // Reachable sub-ms probe clamps to >= 1 ms; unreachable overrides stale cached last_rtt_ms=45 to .timeout
        transport.latencyResponses = [[
            NodeLatencyResult(name: "JP-01", host: "jp.internal", port: 443, reachable: false, rttMs: nil),
            NodeLatencyResult(name: "US-01", host: "us.internal", port: 443, reachable: true, rttMs: 0)
        ]]
        await vm.testLatency()
        XCTAssertEqual(vm.latencyDisplay(for: jp01), .timeout, "Failed probe must override stale last_rtt_ms to .timeout")
        XCTAssertEqual(vm.latencyDisplay(for: us01), .measured(1), "Reachable sub-ms probe must clamp to >= 1 ms")

        // Paired Mesh path summary (direct with RTT, sub-ms clamp, relayed without RTT, graceful nil degradation)
        let directPeer = UnifiedMeshDevice(
            id: "peer-1", name: "Mac mini", virtualIp: "100.64.1.2", pubkeyFingerprint: "fp1",
            lifecycleState: .connected, linkTruth: .directVerified, lastRttMs: 12,
            isOwnDevice: true, isTrustedRecord: true, meshRecord: nil
        )
        let subMsPeer = UnifiedMeshDevice(
            id: "peer-2", name: "Studio", virtualIp: "100.64.1.3", pubkeyFingerprint: "fp2",
            lifecycleState: .connected, linkTruth: .directVerified, lastRttMs: 0,
            isOwnDevice: true, isTrustedRecord: true, meshRecord: nil
        )
        let relayedPeer = UnifiedMeshDevice(
            id: "peer-3", name: "iPhone", virtualIp: "100.64.1.4", pubkeyFingerprint: "fp3",
            lifecycleState: .connected, linkTruth: .relayedVerified, lastRttMs: nil,
            isOwnDevice: true, isTrustedRecord: true, meshRecord: nil
        )
        XCTAssertEqual(vm.meshDevicePathSummary(for: directPeer), "直连 · 12 ms")
        XCTAssertEqual(vm.meshDevicePathSummary(for: subMsPeer), "直连 · 1 ms")
        XCTAssertEqual(vm.meshDevicePathSummary(for: relayedPeer), "加密中继")

        // Egress summary gracefully degrades with nil liquidStatus / circles and updates cleanly when toggled off
        XCTAssertTrue(vm.meshCircleEgressSummary().contains("已开启"))
        vm.liquidStatus = LiquidStatusSnapshot(
            localNodeId: "local", shareEgress: .off, pairedNodesCount: 1, verifiedEgressCount: 0,
            activeEdgesCount: 0, activeRouteCacheCount: 0, activePinsCount: 0,
            hysteresisHolds: 0, routeSwitches: 0, endStateTruth: .degraded
        )
        XCTAssertEqual(vm.meshCircleEgressSummary(), "未开启借道")
    }

    // 5. All 12 concrete locales copy parity, 0 force unwraps, <= 400 lines, & Lux visual redlines
    func testWave81CopyParityZeroForceUnwrapsAndLineCap() throws {
        let all12 = ["en", "zh-Hans", "zh-Hant", "ja", "de", "ar", "ko", "fr", "es", "pt", "ru", "hi"]
        let w81Keys = UiCopyCatalogWave81.allEnglishKeys
        XCTAssertEqual(w81Keys.count, 13, "Expected all 13 Wave 81 copy keys packed in FlxCopyBlob.c")
        let forbidden = ["clash", "mihomo", "shadowrocket", "surge", "sing-box", "v2ray", "tailscale"]

        for key in w81Keys {
            for loc in all12 {
                XCTAssertTrue(UiCopyCatalog.hasDirectTranslation(key: key, locale: loc), "Missing \(loc)[\(key)]")
                let val = UiCopyCatalog.translate(key: key, chain: [loc]).trimmingCharacters(in: .whitespacesAndNewlines)
                XCTAssertFalse(val.isEmpty, "Empty \(loc)[\(key)]")
                let low = val.lowercased()
                for bad in forbidden { XCTAssertFalse(low.contains(bad), "Forbidden token '\(bad)' in \(loc)[\(key)]") }
                for scalar in val.unicodeScalars {
                    let cp = scalar.value
                    XCTAssertFalse((0x1F300...0x1FAFF).contains(cp) || (0x2600...0x27BF).contains(cp), "Emoji in \(loc)[\(key)]")
                }
            }
            for zh in ["zh-Hans", "zh-Hant"] {
                let val = UiCopyCatalog.translate(key: key, chain: [zh])
                XCTAssertFalse(val.contains("(") || val.contains(")"), "Half-width parens in \(zh)[\(key)]: \(val)")
                XCTAssertFalse(val.contains(","), "Half-width comma in \(zh)[\(key)]: \(val)")
            }
        }

        let root = macosRoot()
        let sourcesDir = root.appendingPathComponent("Sources")
        let forcePattern = try NSRegularExpression(pattern: #"([A-Za-z0-9_)\]]|\?)!(?!=)"#)
        let enumerator = FileManager.default.enumerator(at: sourcesDir, includingPropertiesForKeys: nil)
        while let url = enumerator?.nextObject() as? URL {
            guard url.pathExtension == "swift" else { continue }
            let content = try String(contentsOf: url, encoding: .utf8)
            let lines = content.split(separator: "\n", omittingEmptySubsequences: false)
            XCTAssertLessThanOrEqual(lines.count, 400, "\(url.lastPathComponent) exceeds 400 lines (\(lines.count))")
            for (idx, line) in lines.enumerated() {
                let code = String(line).components(separatedBy: "//").first ?? ""
                let ns = code as NSString
                XCTAssertNil(
                    forcePattern.firstMatch(in: code, range: NSRange(location: 0, length: ns.length)),
                    "Forbidden Swift force unwrap in \(url.lastPathComponent):\(idx + 1): \(line)"
                )
            }
        }

        // Preserve Wave 78 Lux invariants
        let testerSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/RuleTesterCardView.swift"), encoding: .utf8)
        XCTAssertTrue(testerSrc.contains("let unifiedBar ="))
        XCTAssertFalse(testerSrc.contains(".craftBoxSurface(fill: palette.inputFill"))
        let devicesSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/DevicesView.swift"), encoding: .utf8)
        XCTAssertTrue(devicesSrc.contains("DevicesZeroEmptyStateView("))
        XCTAssertFalse(devicesSrc.contains("DevicesPathProbeCard"))
    }
}
