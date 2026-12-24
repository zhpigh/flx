// SPDX-License-Identifier: Apache-2.0

import Foundation
import XCTest
@testable import FlxClientCore

private final class Wave83DailyDriverTransport: FlxRpcTransport, @unchecked Sendable {
    struct RecordedCall: Sendable { let method: String; let params: JSONValue }
    private let lock = NSLock()
    var calls: [RecordedCall] = []
    var stateVersion: UInt64 = 1
    var selectedOutbound: String = "auto:fastest"
    var nodes: [[String: JSONValue]] = []
    var latencyResponses: [[NodeLatencyResult]] = []
    var subFetchFacts: JSONValue?
    var subFetchError: String?
    var l1ObservabilityEnvelope: ResponseEnvelope?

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
            let (ver, sel, cnt) = lock.withLock { (stateVersion, selectedOutbound, nodes.count) }
            return okEnv(method, .object([
                "state_version": .int(Int64(ver)), "mode": .string("rule"), "selected_outbound": .string(sel),
                "theme": .string("dark"), "effective_theme": .string("dark"), "locale": .string("zh-CN"),
                "active_locale": .string("zh-Hans"), "fake_ip": .bool(true), "sniffing": .bool(true),
                "kill_switch": .bool(false), "node_count": .int(Int64(cnt)), "active_leases": .int(0),
                "active_isolated_proxies": .int(0), "sysproxy_enabled": .bool(true)
            ]))
        case "nodes.list":
            return okEnv(method, .object(["nodes": .array(lock.withLock { nodes }.map { .object($0) })]))
        case "sub.list":
            return okEnv(method, .object(["subscriptions": .array([])]))
        case "sub.fetch":
            let (facts, err) = lock.withLock { (subFetchFacts, subFetchError) }
            if let err {
                return ResponseEnvelope(
                    ok: false, code: .invalidArgument, stepId: method, retryable: false, facts: .object([:]),
                    activeLocale: "zh-Hans", direction: .ltr, messageKey: "err.invalid_argument",
                    params: [:], message: err, nextAction: nil, diagnostic: nil
                )
            }
            return okEnv(method, facts ?? .object([
                "group": .string("EdgeSub"), "imported_count": .int(6), "skipped_count": .int(2), "total_nodes": .int(8),
                "warnings": .array([.string("skipped https://secret.provider.example/sub?token=TOPSECRET123 line 4"), .string("invalid port on line 7")]),
                "state_version": .int(2)
            ]))
        case "nodes.test_latency":
            let (ver, results): (UInt64, [NodeLatencyResult]) = lock.withLock {
                (stateVersion, latencyResponses.isEmpty ? [] : latencyResponses.removeFirst())
            }
            let encoded: [JSONValue] = results.map { item in
                var obj: [String: JSONValue] = ["name": .string(item.name), "host": .string(item.host), "port": .int(Int64(item.port)), "reachable": .bool(item.reachable)]
                if let rtt = item.rttMs { obj["rtt_ms"] = .int(Int64(rtt)) }
                return .object(obj)
            }
            return okEnv(method, .object([
                "state_version": .int(Int64(ver)), "results": .array(encoded),
                "tested_count": .int(Int64(results.count)), "reachable_count": .int(Int64(results.filter(\.reachable).count))
            ]))
        case "conn.list":
            return okEnv(method, .object([
                "state_version": .int(1), "state": .string("active"), "count": .int(0), "total_matched": .int(0),
                "active_count": .int(0), "closed_history_count": .int(0), "connections": .array([])
            ]))
        case "conn.stats":
            return okEnv(method, .object([
                "state_version": .int(1), "active_count": .int(0), "closed_history_count": .int(0),
                "max_active_conns": .int(512), "max_history_conns": .int(1024), "total_opened": .int(0),
                "total_closed": .int(0), "total_upload_bytes": .int(0), "total_download_bytes": .int(0), "by_outbound": .object([:])
            ]))
        case "network.roam_status":
            return okEnv(method, .object([
                "state_version": .int(1), "roam_epoch": .int(0), "roam_count": .int(0), "suppressed_debounces": .int(0),
                "in_flight": .bool(false), "closed_conns": .int(0), "closed_tunnels": .int(0), "refreshed_circles": .array([]),
                "refreshed_peers": .int(0), "skipped_revoked_peers": .int(0), "ladder_reset": .bool(false),
                "ladder_scopes_refreshed": .int(0), "circle_probe_timestamps_ms": .object([:])
            ]))
        case "l1.observability":
            if let env = lock.withLock({ l1ObservabilityEnvelope }) { return env }
            return ResponseEnvelope(
                ok: false, code: .notFound, stepId: method, retryable: false, facts: .object([:]),
                activeLocale: "zh-Hans", direction: .ltr, messageKey: "err.not_found",
                params: [:], message: "method not found", nextAction: nil, diagnostic: nil
            )
        default:
            return okEnv(method, .object([:]))
        }
    }
}

final class Wave83DailyDriverUxTests: XCTestCase {
    private func makeDefaults() -> UserDefaults {
        let suite = "dev.flx.tests.wave83.\(UUID().uuidString)"
        let d = UserDefaults(suiteName: suite) ?? .standard
        d.removePersistentDomain(forName: suite)
        return d
    }

    @MainActor
    private func makeLocale(_ code: String) -> GlobalLocaleStore {
        let ls = GlobalLocaleStore(defaults: makeDefaults(), preferredLanguages: [code], initialPreference: code)
        ls.setPreference(code)
        return ls
    }

    private func macosRoot() -> URL {
        URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
    }

    // B1: Deep-link unwrapping (clash/clashx/clash-verge/shadowrocket/sub + malformed fallbacks) & desensitized summary
    @MainActor
    func testDeepLinkUnwrappingAndDesensitizedImportSummary() async throws {
        let targetUrl = "https://sub.edge.example/api/v1/client?token=abc123&flag=meta"
        let encodedUrl = "https%3A%2F%2Fsub.edge.example%2Fapi%2Fv1%2Fclient%3Ftoken%3Dabc123%26flag%3Dmeta"

        // 1. clash:// / clashx:// / clash-verge:// with surrounding whitespace/newlines & optional name
        XCTAssertEqual(
            SubscriptionImportHelper.prepareInput("  \n clash://install-config?url=\(encodedUrl)&name=AsiaEdge \r\n "),
            .subscriptionUrl(url: targetUrl, groupHint: "AsiaEdge", unwrappedFromDeepLink: true)
        )
        XCTAssertEqual(
            SubscriptionImportHelper.prepareInput("clashx://install-config?url=\(encodedUrl)"),
            .subscriptionUrl(url: targetUrl, groupHint: nil, unwrappedFromDeepLink: true)
        )
        XCTAssertEqual(
            SubscriptionImportHelper.prepareInput("CLASH-VERGE://install-config?url=\(encodedUrl)"),
            .subscriptionUrl(url: targetUrl, groupHint: nil, unwrappedFromDeepLink: true)
        )

        // 2. sub:// Base64 (standard + URL-safe unpadded + #remark) & shadowrocket://add/sub://...
        let stdB64 = Data(targetUrl.utf8).base64EncodedString()
        let urlSafeUnpadded = stdB64
            .replacingOccurrences(of: "+", with: "-")
            .replacingOccurrences(of: "/", with: "_")
            .replacingOccurrences(of: "=", with: "")
        XCTAssertEqual(
            SubscriptionImportHelper.prepareInput("  sub://\(urlSafeUnpadded)#TokyoLine \n"),
            .subscriptionUrl(url: targetUrl, groupHint: "TokyoLine", unwrappedFromDeepLink: true)
        )
        XCTAssertEqual(
            SubscriptionImportHelper.prepareInput("shadowrocket://add/sub://\(stdB64)?remarks=MySub"),
            .subscriptionUrl(url: targetUrl, groupHint: "MySub", unwrappedFromDeepLink: true)
        )
        XCTAssertEqual(
            SubscriptionImportHelper.prepareInput("shadowrocket://add/vless://uuid@edge.example:443#JP"),
            .rawPayload(payload: "vless://uuid@edge.example:443#JP", unwrappedFromDeepLink: true)
        )

        // 3. Malformed / unsafe deep links fail closed safely
        for bad in [
            "clash://install-config?foo=bar",
            "clash://install-config?url=javascript:alert(1)",
            "clash://install-config?url=file:///etc/passwd",
            "sub://***not-base64***",
            "sub://",
            "shadowrocket://add/",
            "shadowrocket://add/ftp://unsafe.example/file"
        ] {
            XCTAssertEqual(SubscriptionImportHelper.prepareInput(bad), .invalidDeepLink, "Must reject: \(bad)")
        }

        // 4. Desensitized import summary & ViewModel submitAddInput E2E
        let zh = makeLocale("zh-Hans")
        let en = makeLocale("en")
        let zhSummary = SubscriptionImportHelper.formatImportSummary(importedCount: 10, skippedCount: 2, warningCount: 2, localeStore: zh)
        XCTAssertEqual(zhSummary, "已导入 10 个节点 · 跳过 2 条无效线路")
        let enSummary = SubscriptionImportHelper.formatImportSummary(importedCount: 10, skippedCount: 0, warningCount: 3, localeStore: en)
        XCTAssertEqual(enSummary, "Imported 10 node(s) · Skipped 3 invalid")

        let transport = Wave83DailyDriverTransport()
        let vm = AppViewModel(transport: transport, localeStore: zh, nodeOverrideDefaults: makeDefaults())
        await vm.submitAddInput("  shadowrocket://add/sub://\(stdB64)#EdgeSub \n")
        let fetchCall = try XCTUnwrap(transport.recordedCalls().first { $0.method == "sub.fetch" })
        XCTAssertEqual(fetchCall.params["url"], .string(targetUrl))
        XCTAssertEqual(fetchCall.params["group"], .string("EdgeSub"))
        let toastMsg = try XCTUnwrap(vm.activeToast?.message)
        XCTAssertEqual(toastMsg, "已导入 6 个节点 · 跳过 2 条无效线路")
        XCTAssertFalse(toastMsg.contains("TOPSECRET123"))
        XCTAssertFalse(toastMsg.contains("secret.provider.example"))

        // Error redaction never leaks raw subscription token
        transport.subFetchError = "fetch failed for https://user:pw@sub.edge.example/sub?token=SECRET999"
        await vm.submitAddInput(targetUrl)
        let redactedErr = try XCTUnwrap(vm.lastAddError)
        XCTAssertFalse(redactedErr.contains("SECRET999"))
        XCTAssertFalse(redactedErr.contains("sub.edge.example"))
    }

    // B2: Zero fake 0 ms latency guard, smooth auto-select failover, & all-timed-out detection
    @MainActor
    func testZeroFakeZeroMsGuardAndAutoSelectFailover() async throws {
        XCTAssertEqual(NodeLatencyGuard.normalize(rttMs: nil), .untested)
        XCTAssertEqual(NodeLatencyGuard.normalize(rttMs: 0), .untested)
        XCTAssertEqual(NodeLatencyGuard.normalize(rttMs: 42, isTimedOut: true), .timeout)
        XCTAssertEqual(NodeLatencyGuard.normalize(rttMs: 28), .measured(28))

        XCTAssertEqual(NodeLatencyGuard.formatText(for: .measured(0), timeoutLabel: "超时"), "—")
        XCTAssertEqual(NodeLatencyGuard.formatText(for: .untested, timeoutLabel: "超时"), "—")
        XCTAssertEqual(NodeLatencyGuard.formatText(for: .timeout, timeoutLabel: "超时"), "超时")
        XCTAssertEqual(NodeLatencyGuard.formatText(for: .measured(28), timeoutLabel: "超时"), "28 ms")

        XCTAssertEqual(NodeLatencyGuard.semanticTier(for: .measured(0)), .untested)
        XCTAssertEqual(NodeLatencyGuard.semanticTier(for: .untested), .untested)
        XCTAssertEqual(NodeLatencyGuard.semanticTier(for: .measured(45)), .fast)
        XCTAssertEqual(NodeLatencyGuard.semanticTier(for: .measured(150)), .moderate)
        XCTAssertEqual(NodeLatencyGuard.semanticTier(for: .measured(280)), .slow)
        XCTAssertEqual(NodeLatencyGuard.semanticTier(for: .timeout), .timeout)
        XCTAssertNil(NodeLatencyGuard.formatOptionalPositiveRtt(nil))
        XCTAssertNil(NodeLatencyGuard.formatOptionalPositiveRtt(0))
        XCTAssertEqual(NodeLatencyGuard.formatOptionalPositiveRtt(19), "19 ms")

        let transport = Wave83DailyDriverTransport()
        transport.selectedOutbound = "auto:fastest"
        transport.nodes = [
            ["name": .string("JP-01"), "protocol": .string("vless"), "server": .string("jp.internal"), "port": .int(443), "last_rtt_ms": .int(45)],
            ["name": .string("SG-02"), "protocol": .string("hy2"), "server": .string("sg.internal"), "port": .int(443), "last_rtt_ms": .int(0)]
        ]
        let vm = AppViewModel(transport: transport, localeStore: makeLocale("zh-Hans"), nodeOverrideDefaults: makeDefaults())
        await vm.refreshIfChanged(force: true)
        XCTAssertEqual(vm.autoSelectFastestNode?.name, "JP-01")
        XCTAssertFalse(vm.allRoutableNodesTimedOut)

        // Failover: JP-01 times out while SG-02 succeeds at 31 ms -> autoSelectFastestNode switches cleanly
        transport.latencyResponses = [[
            NodeLatencyResult(name: "JP-01", host: "jp.internal", port: 443, reachable: false, rttMs: nil),
            NodeLatencyResult(name: "SG-02", host: "sg.internal", port: 443, reachable: true, rttMs: 31)
        ]]
        await vm.testLatency()
        XCTAssertEqual(vm.autoSelectFastestNode?.name, "SG-02")
        XCTAssertEqual(vm.latencyDisplay(for: try XCTUnwrap(vm.autoSelectFastestNode)), .measured(31))
        XCTAssertFalse(vm.allRoutableNodesTimedOut)

        // Polling stale nodes.list must NOT resurrect timed-out JP-01
        transport.stateVersion = 2
        await vm.refreshIfChanged(force: true)
        let jpNode = try XCTUnwrap(vm.nodes.first { $0.name == "JP-01" })
        XCTAssertEqual(vm.latencyDisplay(for: jpNode), .timeout)

        // All nodes timed out -> allRoutableNodesTimedOut becomes true
        transport.latencyResponses = [[
            NodeLatencyResult(name: "JP-01", host: "jp.internal", port: 443, reachable: false, rttMs: nil),
            NodeLatencyResult(name: "SG-02", host: "sg.internal", port: 443, reachable: false, rttMs: nil)
        ]]
        await vm.testLatency()
        XCTAssertTrue(vm.allRoutableNodesTimedOut)
    }

    // B3: l1.observability forward-compatible decoding, 0-tunnel hiding, & legacy daemon silent degradation
    @MainActor
    func testL1ObservabilityDecodingZeroTunnelHidingAndLegacyFallback() async throws {
        let zh = makeLocale("zh-Hans")

        // 1. Flat snake_case payload with active tunnels > 0
        let flatFacts: JSONValue = .object([
            "active_tunnels": .int(3),
            "up_bps": .int(1536),
            "down_bps": .int(2_621_440),
            "dns_cache_hit_rate_pct": .double(94.2)
        ])
        let flat = try XCTUnwrap(L1ObservabilitySnapshot.decode(from: flatFacts))
        XCTAssertTrue(flat.shouldDisplaySummaryStrip)
        XCTAssertEqual(flat.activeTunnels, 3)
        XCTAssertEqual(
            flat.formattedSummaryLine(localeStore: zh),
            "活跃隧道 3 条 · 实时吞吐 ↑1.5 KB/s ↓2.5 MB/s · DNS 缓存命中率 94.2%"
        )

        // 2. Nested grouped payload computing DNS hit rate from hits/misses
        let nestedFacts: JSONValue = .object([
            "tunnels": .object(["active_count": .int(2)]),
            "throughput": .object(["tx_bps": .int(512), "rx_bps": .int(4096)]),
            "dns_cache": .object(["hits": .int(9), "misses": .int(1)])
        ])
        let nested = try XCTUnwrap(L1ObservabilitySnapshot.decode(from: nestedFacts))
        XCTAssertTrue(nested.shouldDisplaySummaryStrip)
        XCTAssertEqual(nested.activeTunnels, 2)
        XCTAssertEqual(nested.formattedDnsHitRateText, "90%")

        // 2b. Exact Wave 83A daemon l1.observability shape (tunnels + connections.up_bps/down_bps + dns.cache_hits/misses)
        let daemonFacts: JSONValue = .object([
            "state_version": .int(7), "mode": .string("rule"),
            "tunnels": .object(["active_count": .int(3), "total_active_conns": .int(4), "total_bytes_tx": .int(1024), "total_bytes_rx": .int(8192)]),
            "connections": .object(["active_count": .int(4), "up_bps": .int(2048), "down_bps": .int(1_048_576)]),
            "dns": .object(["cache_entries": .int(5), "cache_hits": .int(19), "cache_misses": .int(1)])
        ])
        let daemonSnap = try XCTUnwrap(L1ObservabilitySnapshot.decode(from: daemonFacts))
        XCTAssertEqual(daemonSnap, L1ObservabilitySnapshot(activeTunnels: 3, upBps: 2048, downBps: 1_048_576, dnsCacheHitRatePct: 95.0))
        XCTAssertEqual(daemonSnap.formattedSummaryLine(localeStore: zh), "活跃隧道 3 条 · 实时吞吐 ↑2.0 KB/s ↓1.0 MB/s · DNS 缓存命中率 95%")

        // 3. active_tunnels == 0 -> strictly hidden (zero noise)
        let zeroFacts: JSONValue = .object([
            "active_tunnels": .int(0),
            "up_bps": .int(0),
            "down_bps": .int(0),
            "dns_cache_hit_rate_pct": .double(80.0)
        ])
        let zeroSnap = try XCTUnwrap(L1ObservabilitySnapshot.decode(from: zeroFacts))
        XCTAssertFalse(zeroSnap.shouldDisplaySummaryStrip)
        XCTAssertNil(zeroSnap.formattedSummaryLine(localeStore: zh))
        XCTAssertNil(L1ObservabilitySnapshot.decode(from: .object([:])))

        // 4. Legacy daemon without l1.observability degrades silently without error banner
        let transport = Wave83DailyDriverTransport()
        let vm = AppViewModel(transport: transport, localeStore: zh, nodeOverrideDefaults: makeDefaults())
        vm.connectionPhase = .connected
        let okLegacy = await vm.refreshLiveConnectionsSnapshot()
        XCTAssertTrue(okLegacy)
        XCTAssertNil(vm.liveConnState.l1Observability)
        XCTAssertNil(vm.liveConnState.statusBanner)
        XCTAssertFalse(vm.liveConnState.isStatusBannerError)

        // 5. Daemon supporting l1.observability populates liveConnState.l1Observability
        transport.l1ObservabilityEnvelope = ResponseEnvelope(
            ok: true, code: .ok, stepId: "l1.observability", retryable: false,
            facts: flatFacts, activeLocale: "zh-Hans", direction: .ltr,
            messageKey: "ok", params: [:], message: "OK", nextAction: nil, diagnostic: nil
        )
        let okLive = await vm.refreshLiveConnectionsSnapshot()
        XCTAssertTrue(okLive)
        XCTAssertEqual(vm.liveConnState.l1Observability?.activeTunnels, 3)
        XCTAssertEqual(vm.liveConnState.l1Observability?.shouldDisplaySummaryStrip, true)
    }

    // B4: All 12 concrete locales copy parity, zero force unwraps, <= 400 lines, & owner UI redlines
    func testWave83TwelveLocaleCopyParityAndStaticRedlines() throws {
        let all12 = ["en", "zh-Hans", "zh-Hant", "ja", "de", "ar", "ko", "fr", "es", "pt", "ru", "hi"]
        let w83Keys = UiCopyCatalogWave83.allEnglishKeys
        XCTAssertEqual(w83Keys.count, 6, "Expected all 6 Wave 83 copy keys packed in FlxCopyBlob.c")
        let forbiddenSubstrings = ["clash", "mihomo", "shadowrocket", "surge", "sing-box", "v2ray", "tailscale", "daemon", "flx.sock"]
        let forbiddenWordPattern = try NSRegularExpression(pattern: #"\b(rpc|uds|mcp|json)\b"#, options: [.caseInsensitive])

        for key in w83Keys {
            for loc in all12 {
                XCTAssertTrue(UiCopyCatalog.hasDirectTranslation(key: key, locale: loc), "Missing \(loc)[\(key)]")
                let val = UiCopyCatalog.translate(key: key, chain: [loc]).trimmingCharacters(in: .whitespacesAndNewlines)
                XCTAssertFalse(val.isEmpty, "Empty \(loc)[\(key)]")
                let low = val.lowercased()
                for bad in forbiddenSubstrings {
                    XCTAssertFalse(low.contains(bad), "Forbidden token '\(bad)' in \(loc)[\(key)]: \(val)")
                }
                let nsVal = val as NSString
                XCTAssertNil(
                    forbiddenWordPattern.firstMatch(in: val, range: NSRange(location: 0, length: nsVal.length)),
                    "Forbidden jargon word in \(loc)[\(key)]: \(val)"
                )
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

        // Preserve owner UI redlines: LiveConnTunnelSummaryStrip uses tabular sans-serif (zero .monospaced)
        let stripSrc = try String(contentsOf: root.appendingPathComponent("Sources/FlxMacApp/LiveConnTunnelSummaryStrip.swift"), encoding: .utf8)
        XCTAssertFalse(stripSrc.contains(".monospaced"))
        XCTAssertTrue(stripSrc.contains("shouldDisplaySummaryStrip"))
    }
}
