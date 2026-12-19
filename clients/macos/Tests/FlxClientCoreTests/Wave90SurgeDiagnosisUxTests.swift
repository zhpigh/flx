// SPDX-License-Identifier: Apache-2.0

import Foundation
import XCTest
@testable import FlxClientCore

private final class Wave90DiagnosisTestTransport: FlxRpcTransport, @unchecked Sendable {
    struct RecordedCall: Sendable { let method: String; let params: JSONValue }
    private let lock = NSLock()
    var calls: [RecordedCall] = []
    var legacyDaemonMode: Bool = false
    var timelineFacts: JSONValue?
    var diagnoseFacts: JSONValue?
    var quickRuleFacts: JSONValue?
    var activeConnections: [JSONValue] = []

    func recordedCalls() -> [RecordedCall] { lock.withLock { calls } }

    private func env(ok: Bool, code: ResponseCode, method: String, facts: JSONValue, msg: String = "ok") -> ResponseEnvelope {
        ResponseEnvelope(
            ok: ok, code: code, stepId: method, retryable: false, facts: facts,
            activeLocale: "zh-Hans", direction: .ltr, messageKey: ok ? "ok" : "err.not_found",
            params: [:], message: msg, nextAction: nil, diagnostic: nil
        )
    }

    func call(method: String, params: JSONValue, locale: String?) async -> ResponseEnvelope {
        lock.withLock { calls.append(RecordedCall(method: method, params: params)) }
        let isLegacy = lock.withLock { legacyDaemonMode }
        switch method {
        case "conn.timeline":
            if isLegacy { return env(ok: false, code: .notFound, method: method, facts: .object([:]), msg: "unknown method: conn.timeline") }
            return env(ok: true, code: .ok, method: method, facts: lock.withLock { timelineFacts } ?? .object([:]))
        case "conn.diagnose":
            if isLegacy { return env(ok: false, code: .notFound, method: method, facts: .object([:]), msg: "unknown method: conn.diagnose") }
            return env(ok: true, code: .ok, method: method, facts: lock.withLock { diagnoseFacts } ?? .object([:]))
        case "conn.quick_rule":
            if isLegacy { return env(ok: false, code: .notFound, method: method, facts: .object([:]), msg: "unknown method: conn.quick_rule") }
            return env(ok: true, code: .ok, method: method, facts: lock.withLock { quickRuleFacts } ?? .object([:]))
        case "conn.list":
            let rows = lock.withLock { activeConnections }
            return env(ok: true, code: .ok, method: method, facts: .object([
                "state_version": .int(5), "state": .string("active"),
                "count": .int(Int64(rows.count)), "total_matched": .int(Int64(rows.count)),
                "active_count": .int(Int64(rows.count)), "closed_history_count": .int(0),
                "connections": .array(rows)
            ]))
        case "conn.stats":
            return env(ok: true, code: .ok, method: method, facts: .object([
                "state_version": .int(5), "active_count": .int(Int64(lock.withLock { activeConnections.count })),
                "closed_history_count": .int(0), "max_active_conns": .int(512), "max_history_conns": .int(1024),
                "total_opened": .int(3), "total_closed": .int(0),
                "total_upload_bytes": .int(1024), "total_download_bytes": .int(8192),
                "by_outbound": .object([:])
            ]))
        case "network.roam_status":
            return env(ok: true, code: .ok, method: method, facts: .object([
                "state_version": .int(5), "roam_epoch": .int(0), "roam_count": .int(0),
                "suppressed_debounces": .int(0), "in_flight": .bool(false), "closed_conns": .int(0),
                "closed_tunnels": .int(0), "refreshed_circles": .array([]), "refreshed_peers": .int(0),
                "skipped_revoked_peers": .int(0), "ladder_reset": .bool(false),
                "ladder_scopes_refreshed": .int(0), "circle_probe_timestamps_ms": .object([:])
            ]))
        default:
            return env(ok: false, code: .notFound, method: method, facts: .object([:]), msg: "unknown method")
        }
    }
}

final class Wave90SurgeDiagnosisUxTests: XCTestCase {
    private static let rpcMetaKeys: Set<String> = [
        "actor_kind", "actor_id", "client_plane", "qos_class", "trust", "locale"
    ]

    private func keysOf(_ val: JSONValue) -> Set<String> {
        guard case .object(let d) = val else { return [] }
        return Set(d.keys)
    }

    private func makeDefaults() -> UserDefaults {
        let suite = "dev.flx.tests.wave90.\(UUID().uuidString)"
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

    // 1. Grouping by App / Process / Domain & status filtering (both conn.timeline wire + local organizer)
    @MainActor
    func testTimelineGroupingByAppProcessDomainAndStatusFiltering() async throws {
        let transport = Wave90DiagnosisTestTransport()
        transport.timelineFacts = .object([
            "group_by": .string("app"),
            "filter": .string("all"),
            "total": .int(3),
            "counts": .object([
                "all": .int(3), "slow": .int(1), "blocked": .int(1), "proxy": .int(1), "direct": .int(1)
            ]),
            "groups": .array([
                .object([
                    "key": .string("Safari"),
                    "count": .int(2),
                    "slow_count": .int(1),
                    "blocked_count": .int(0),
                    "connections": .array([
                        .object([
                            "id": .string("c-1"), "host": .string("api.github.com"),
                            "process_name": .string("com.apple.WebKit.Networking"), "app_name": .string("Safari"),
                            "outbound": .string("JP-Tokyo-01"), "status": .string("slow"),
                            "dns_ms": .int(12), "connect_ms": .int(48), "tls_ms": .int(0),
                            "ttfb_ms": .int(610), "rtt_ms": .int(320),
                            "up_bytes": .int(1024), "down_bytes": .int(16384)
                        ]),
                        .object([
                            "id": .string("c-2"), "host": .string("www.apple.com"),
                            "process_name": .string("Safari"), "app_name": .string("Safari"),
                            "outbound": .string("direct"), "status": .string("active"),
                            "rtt_ms": .int(0), "up_bytes": .int(256), "down_bytes": .int(2048)
                        ])
                    ])
                ]),
                .object([
                    "key": .string("TrackerApp"),
                    "count": .int(1),
                    "slow_count": .int(0),
                    "blocked_count": .int(1),
                    "connections": .array([
                        .object([
                            "id": .string("c-3"), "host": .string("ads.tracker.example"),
                            "process_name": .string("tracker-helper"), "app_name": .string("TrackerApp"),
                            "outbound": .string("reject"), "status": .string("blocked"),
                            "up_bytes": .int(0), "down_bytes": .int(0)
                        ])
                    ])
                ])
            ])
        ])

        let store = GlobalLocaleStore(defaults: makeDefaults(), preferredLanguages: ["zh-Hans"], initialPreference: "zh-Hans")
        let vm = AppViewModel(transport: transport, localeStore: store, nodeOverrideDefaults: makeDefaults())
        vm.liveConnState.timelineGroupBy = .app

        let ok = await vm.refreshLiveConnTimeline()
        XCTAssertTrue(ok)
        let tl = vm.effectiveLiveConnTimeline
        XCTAssertEqual(tl.groupBy, .app)
        XCTAssertEqual(tl.counts.all, 3)
        XCTAssertEqual(tl.counts.slow, 1)
        XCTAssertEqual(tl.counts.blocked, 1)
        XCTAssertEqual(tl.counts.proxy, 1)
        XCTAssertEqual(tl.counts.direct, 1)
        XCTAssertEqual(tl.groups.map(\.key), ["Safari", "TrackerApp"])

        // Zero fake 0 ms on timeline items
        let safariConns = tl.groups[0].connections
        XCTAssertNil(safariConns[0].tlsMs, "0 ms tls_ms must normalize to nil")
        XCTAssertEqual(safariConns[0].formattedLatencyText, "320 ms")
        XCTAssertNil(safariConns[1].rttMs, "0 ms rtt_ms must normalize to nil")
        XCTAssertEqual(safariConns[1].formattedLatencyText, "—", "Unmeasured/0 ms must render neutral dash")

        // Search query filters within groups and prunes empty groups
        vm.setLiveConnSearchQuery("tracker")
        XCTAssertEqual(vm.effectiveLiveConnTimeline.groups.map(\.key), ["TrackerApp"])
        vm.setLiveConnSearchQuery("")

        // Local organizer grouping by App / Process / Domain and filtering by blocked/proxy/direct
        let localRecords = [
            LiveConnRecord(id: "r-1", network: "tcp", host: "api.github.com", port: 443, ruleType: "DOMAIN-SUFFIX", rulePayload: "github.com", outbound: "JP-01", processName: "git-remote-https", appName: "Terminal"),
            LiveConnRecord(id: "r-2", network: "tcp", host: "raw.github.com", port: 443, ruleType: "DOMAIN-SUFFIX", rulePayload: "github.com", outbound: "direct", processName: "curl", appName: "Terminal"),
            LiveConnRecord(id: "r-3", network: "tcp", host: "ads.doubleclick.net", port: 443, ruleType: "DOMAIN", rulePayload: "ads.doubleclick.net", outbound: "reject", processName: "WebKit", appName: "Safari")
        ]
        let byApp = LiveConnTimelineOrganizer.buildLocalSnapshot(records: localRecords, groupBy: .app, filter: .all)
        XCTAssertEqual(byApp.groups.map(\.key), ["Terminal", "Safari"])
        XCTAssertEqual(byApp.counts.proxy, 1)
        XCTAssertEqual(byApp.counts.direct, 1)
        XCTAssertEqual(byApp.counts.blocked, 1)

        let byProcess = LiveConnTimelineOrganizer.buildLocalSnapshot(records: localRecords, groupBy: .process, filter: .all)
        XCTAssertEqual(byProcess.groups.map(\.key), ["git-remote-https", "curl", "WebKit"])

        let byDomain = LiveConnTimelineOrganizer.buildLocalSnapshot(records: localRecords, groupBy: .domain, filter: .all)
        XCTAssertEqual(byDomain.groups.map(\.key), ["github.com", "doubleclick.net"])
        XCTAssertEqual(byDomain.groups[0].count, 2)

        let onlyBlocked = LiveConnTimelineOrganizer.buildLocalSnapshot(records: localRecords, groupBy: .domain, filter: .blocked)
        XCTAssertEqual(onlyBlocked.total, 1)
        XCTAssertEqual(onlyBlocked.groups.first?.connections.map(\.id), ["r-3"])

        let onlyDirect = LiveConnTimelineOrganizer.buildLocalSnapshot(records: localRecords, groupBy: .none, filter: .direct)
        XCTAssertEqual(onlyDirect.groups.first?.connections.map(\.id), ["r-2"])

        let onlyProxy = LiveConnTimelineOrganizer.buildLocalSnapshot(records: localRecords, groupBy: .none, filter: .proxy)
        XCTAssertEqual(onlyProxy.groups.first?.connections.map(\.id), ["r-1"])
    }

    // 2. conn.diagnose decoding (all 5 verdicts) & strict zero-fake-0ms guard
    @MainActor
    func testConnDiagnoseDecodeAllVerdictsAndZeroFakeZeroMsGuard() async throws {
        for rawVerdict in ["ok", "slow_exit", "blocked", "dns_split_mismatch", "timeout_or_rst"] {
            let report = try XCTUnwrap(LiveConnDiagnosisReport(json: .object([
                "verdict": .string(rawVerdict),
                "reason": .string("Measured route diagnosis"),
                "host": .string("api.openai.com"),
                "process_name": .string("Cursor"),
                "matched_rule": .string("DOMAIN-SUFFIX,openai.com"),
                "current_outbound": .string("JP-01"),
                "dns_ms": .int(0),
                "connect_ms": .int(35),
                "tls_ms": .null,
                "ttfb_ms": .int(0),
                "latency_ms": .int(420),
                "suggested_rule": .object([
                    "match_kind": .string("domain"),
                    "pattern": .string("openai.com"),
                    "action": .string("exit"),
                    "outbound": .string("SG-02"),
                    "include_child_processes": .bool(true)
                ])
            ])))
            XCTAssertEqual(report.verdict.rawValue, rawVerdict)
            XCTAssertNil(report.dnsMs, "0 ms dns_ms must normalize to nil")
            XCTAssertEqual(report.formattedDnsText, "—")
            XCTAssertEqual(report.formattedConnectText, "35 ms")
            XCTAssertNil(report.tlsMs)
            XCTAssertEqual(report.formattedTlsText, "—")
            XCTAssertNil(report.ttfbMs, "0 ms ttfb_ms must normalize to nil")
            XCTAssertEqual(report.formattedTtfbText, "—")
            XCTAssertEqual(report.formattedLatencyText, "420 ms")
            XCTAssertEqual(report.suggestedRule?.matchKind, .domain)
            XCTAssertEqual(report.suggestedRule?.action, .exit)
            XCTAssertEqual(report.suggestedRule?.outbound, "SG-02")
            XCTAssertEqual(report.suggestedRule?.includeChildProcesses, true)
        }

        // Strict zero-fake-0ms helper checks
        XCTAssertEqual(LiveConnLatencyText.format(nil), "—")
        XCTAssertEqual(LiveConnLatencyText.format(0), "—")
        XCTAssertEqual(LiveConnLatencyText.format(1), "1 ms")

        // Fail-closed: unknown verdict fails decoding
        XCTAssertNil(LiveConnDiagnosisReport(json: .object([
            "verdict": .string("unknown_bogus_verdict"),
            "host": .string("example.com"),
            "current_outbound": .string("direct")
        ])))
    }

    // 3. Strict deny_unknown RPC param verification + 1-click hot rule apply flow
    @MainActor
    func testQuickRulePayloadDenyUnknownAndOneClickHotApplyFlow() async throws {
        // Strict deny_unknown param keys check
        let tlAllowed: Set<String> = ["group_by", "filter", "limit"]
        let tlParams = Wave90RpcParams.connTimeline(groupBy: .domain, filter: .slow, limit: 999)
        XCTAssertTrue(keysOf(tlParams).isSubset(of: tlAllowed))
        XCTAssertEqual(tlParams["group_by"], .string("domain"))
        XCTAssertEqual(tlParams["filter"], .string("slow"))
        XCTAssertEqual(tlParams["limit"]?.uint64Value, 512)

        let diagAllowed: Set<String> = ["id", "host", "process_name"]
        let diagParams = Wave90RpcParams.connDiagnose(id: " conn-9 ", host: "  ", processName: "Safari")
        XCTAssertTrue(keysOf(diagParams).isSubset(of: diagAllowed))
        XCTAssertEqual(diagParams["id"], .string("conn-9"))
        XCTAssertNil(diagParams["host"], "Blank host must be omitted")
        XCTAssertEqual(diagParams["process_name"], .string("Safari"))

        let quickAllowed = Set(["match_kind", "pattern", "action", "outbound", "include_child_processes"]).union(Self.rpcMetaKeys)
        let suggestion = LiveConnQuickRuleSuggestion(
            matchKind: .app, pattern: "Safari", action: .exit, outbound: "HK-01", includeChildProcesses: true
        )
        let qrParams = Wave90RpcParams.connQuickRule(suggestion)
        XCTAssertTrue(keysOf(qrParams).isSubset(of: quickAllowed))
        XCTAssertNil(qrParams["reason"], "conn.quick_rule deny_unknown must not include 'reason'")
        XCTAssertEqual(qrParams["match_kind"], .string("app"))
        XCTAssertEqual(qrParams["pattern"], .string("Safari"))
        XCTAssertEqual(qrParams["action"], .string("exit"))
        XCTAssertEqual(qrParams["outbound"], .string("HK-01"))
        XCTAssertEqual(qrParams["include_child_processes"], .bool(true))

        // Blank outbound must be omitted
        let directSuggestion = LiveConnQuickRuleSuggestion(matchKind: .domain, pattern: "apple.com", action: .direct, outbound: "  ")
        XCTAssertNil(Wave90RpcParams.connQuickRule(directSuggestion)["outbound"])

        // End-to-end ViewModel diagnose -> 1-click hot apply -> refreshes list
        let transport = Wave90DiagnosisTestTransport()
        transport.diagnoseFacts = .object([
            "verdict": .string("slow_exit"),
            "reason": .string("Current exit TTFB exceeds threshold"),
            "host": .string("api.github.com"),
            "process_name": .string("Cursor"),
            "matched_rule": .string("FINAL"),
            "current_outbound": .string("US-Slow-09"),
            "dns_ms": .int(8),
            "connect_ms": .int(210),
            "tls_ms": .int(240),
            "ttfb_ms": .int(890),
            "latency_ms": .int(1348),
            "suggested_rule": .object([
                "match_kind": .string("domain"),
                "pattern": .string("github.com"),
                "action": .string("exit"),
                "outbound": .string("JP-Fast-01")
            ])
        ])
        transport.quickRuleFacts = .object([
            "applied": .bool(true),
            "rule_id": .string("qr-42"),
            "disconnected_count": .int(2)
        ])

        let store = GlobalLocaleStore(defaults: makeDefaults(), preferredLanguages: ["zh-Hans"], initialPreference: "zh-Hans")
        let vm = AppViewModel(transport: transport, localeStore: store, nodeOverrideDefaults: makeDefaults())

        let reportOpt = await vm.diagnoseLiveConnection(id: "conn-1", host: "api.github.com", processName: "Cursor")
        let report = try XCTUnwrap(reportOpt)
        XCTAssertEqual(report.verdict, .slowExit)
        XCTAssertEqual(vm.liveConnState.diagnosedConnId, "conn-1")
        XCTAssertEqual(vm.liveConnState.activeDiagnosis?.currentOutbound, "US-Slow-09")

        let quickRule = try XCTUnwrap(report.effectiveQuickRule)
        let appliedOpt = await vm.applyLiveConnQuickRule(quickRule)
        let applied = try XCTUnwrap(appliedOpt)
        XCTAssertTrue(applied.applied)
        XCTAssertEqual(applied.ruleId, "qr-42")
        XCTAssertEqual(applied.disconnectedCount, 2)
        XCTAssertNil(vm.liveConnState.activeDiagnosis, "Applying rule dismisses active diagnosis card")
        XCTAssertFalse(vm.liveConnState.isStatusBannerError)
        XCTAssertEqual(vm.liveConnState.statusBanner, "已生效规则：github.com，已重置 2 条连接")
        XCTAssertTrue(transport.recordedCalls().contains { $0.method == "conn.list" }, "Applying quick rule must refresh connections")
    }

    // 4. Legacy daemon NOT_FOUND graceful silent degradation (zero errors / zero toasts)
    @MainActor
    func testLegacyDaemonNotFoundSilentlyDegradesWithZeroErrors() async {
        let transport = Wave90DiagnosisTestTransport()
        transport.legacyDaemonMode = true
        transport.activeConnections = [
            .object([
                "id": .string("legacy-1"), "network": .string("tcp"),
                "host": .string("docs.swift.org"), "port": .int(443),
                "rule_type": .string("DOMAIN-SUFFIX"), "rule_payload": .string("swift.org"),
                "outbound": .string("JP-01"), "state": .string("active"),
                "upload_bytes": .int(512), "download_bytes": .int(4096),
                "started_at_ms": .int(1_797_552_300_000), "duration_ms": .int(5000)
            ])
        ]
        let store = GlobalLocaleStore(defaults: makeDefaults(), preferredLanguages: ["zh-Hans"], initialPreference: "zh-Hans")
        let vm = AppViewModel(transport: transport, localeStore: store, nodeOverrideDefaults: makeDefaults())

        let listOk = await vm.refreshLiveConnectionsSnapshot()
        XCTAssertTrue(listOk)
        XCTAssertFalse(vm.liveConnState.isTimelineSupported, "Legacy daemon NOT_FOUND marks timeline unsupported silently")
        XCTAssertNil(vm.liveConnState.timelineSnapshot)
        XCTAssertNil(vm.liveConnState.statusBanner)
        XCTAssertFalse(vm.liveConnState.isStatusBannerError)

        // Local grouping fallback still works over conn.list
        vm.setLiveConnTimelineGroupBy(.domain)
        let fallback = vm.effectiveLiveConnTimeline
        XCTAssertEqual(fallback.groups.map(\.key), ["swift.org"])
        XCTAssertEqual(fallback.counts.proxy, 1)

        // conn.diagnose NOT_FOUND silently degrades without error banner or toast
        let diag = await vm.diagnoseLiveConnection(id: "legacy-1", host: "docs.swift.org")
        XCTAssertNil(diag)
        XCTAssertFalse(vm.liveConnState.isDiagnoseSupported)
        XCTAssertNil(vm.liveConnState.statusBanner)
        XCTAssertFalse(vm.liveConnState.isStatusBannerError)
        XCTAssertNil(vm.activeToast)

        // conn.quick_rule NOT_FOUND silently degrades without red error banner
        let qr = await vm.applyLiveConnQuickRule(LiveConnQuickRuleSuggestion(matchKind: .domain, pattern: "swift.org", action: .direct))
        XCTAssertNil(qr)
        XCTAssertNil(vm.liveConnState.statusBanner)
        XCTAssertFalse(vm.liveConnState.isStatusBannerError)
        XCTAssertNil(vm.activeToast)
    }

    // 5. 12-locale copy parity & static redlines (<= 400 lines, 0 force unwraps, 0 .monospaced, Home 3-card & nav)
    @MainActor
    func testWave90TwelveLocaleCopyParityAndStaticRedlines() throws {
        let all12 = ["en", "zh-Hans", "zh-Hant", "ja", "ko", "fr", "de", "es", "pt", "ru", "ar", "hi"]
        let w90Keys = UiCopyCatalogWave90.allEnglishKeys
        XCTAssertEqual(w90Keys.count, 26, "Expected all 26 Wave 90C copy keys packed in FlxCopyBlob.c")

        let forbiddenTokens = ["surge", "clash", "mihomo", "shadowrocket", "sing-box", "v2ray", "tailscale", "daemon", "yaml"]
        let forbiddenWordPattern = try NSRegularExpression(pattern: #"\b(rpc|uds|mcp|json)\b"#, options: [.caseInsensitive])

        for key in w90Keys {
            for loc in all12 {
                XCTAssertTrue(UiCopyCatalog.hasDirectTranslation(key: key, locale: loc), "Missing \(loc)[\(key)]")
                let val = UiCopyCatalog.translate(key: key, chain: [loc], params: ["pattern": "github.com", "count": "2"])
                    .trimmingCharacters(in: .whitespacesAndNewlines)
                XCTAssertFalse(val.isEmpty, "Empty \(loc)[\(key)]")
                XCTAssertNotEqual(val, key, "Fallback raw key for \(loc)[\(key)]")
                XCTAssertFalse(val.contains("{pattern}") || val.contains("{count}"), "Uninterpolated placeholder in \(loc)[\(key)]")
                XCTAssertFalse(val.contains("FLX"), "Brand must be lowercase flx in \(loc)[\(key)]")
                let low = val.lowercased()
                for bad in forbiddenTokens {
                    XCTAssertFalse(low.contains(bad), "Forbidden token '\(bad)' in \(loc)[\(key)]: \(val)")
                }
                let nsVal = val as NSString
                XCTAssertNil(forbiddenWordPattern.firstMatch(in: val, range: NSRange(location: 0, length: nsVal.length)), "Forbidden jargon in \(loc)[\(key)]: \(val)")
                for scalar in val.unicodeScalars {
                    let cp = scalar.value
                    XCTAssertFalse((0x1F300...0x1FAFF).contains(cp) || (0x2600...0x27BF).contains(cp), "Forbidden emoji in \(loc)[\(key)]")
                }
            }
            for zh in ["zh-Hans", "zh-Hant"] {
                let raw = UiCopyCatalog.translate(key: key, chain: [zh])
                XCTAssertFalse(raw.contains("(") || raw.contains(")"), "Half-width parens in \(zh)[\(key)]: \(raw)")
                XCTAssertFalse(raw.contains(","), "Half-width comma in \(zh)[\(key)]: \(raw)")
                XCTAssertFalse(raw.contains("?"), "Half-width question mark in \(zh)[\(key)]: \(raw)")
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

        for rel in ["Sources/FlxMacApp/LiveConnDiagnosisViews.swift", "Sources/FlxMacApp/LiveConnectionsSheetView.swift"] {
            let src = try String(contentsOf: root.appendingPathComponent(rel), encoding: .utf8)
            XCTAssertFalse(src.contains(".monospaced"), "\(rel) must never use .monospaced")
        }

        // Home 3-card & left rail redlines untouched
        XCTAssertEqual(AppPage.sidebarPrimaryPages, [.home, .connect, .rules, .devices])
    }
}
