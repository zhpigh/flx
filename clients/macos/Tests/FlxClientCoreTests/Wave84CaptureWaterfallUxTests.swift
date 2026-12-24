// SPDX-License-Identifier: Apache-2.0

import Foundation
import XCTest
@testable import FlxClientCore

private final class Wave84CaptureTestTransport: FlxRpcTransport, @unchecked Sendable {
    struct RecordedCall: Sendable { let method: String; let params: JSONValue }
    private let lock = NSLock()
    var calls: [RecordedCall] = []
    var waterfallEnvelope: ResponseEnvelope?
    var replayEnvelope: ResponseEnvelope?
    var exportHarEnvelope: ResponseEnvelope?

    func recordedCalls() -> [RecordedCall] { lock.withLock { calls } }

    private func okEnv(_ method: String, _ facts: JSONValue) -> ResponseEnvelope {
        ResponseEnvelope(
            ok: true, code: .ok, stepId: method, retryable: false, facts: facts,
            activeLocale: "zh-Hans", direction: .ltr, messageKey: "ok",
            params: [:], message: "OK", nextAction: nil, diagnostic: nil
        )
    }

    private func notFoundEnv(_ method: String) -> ResponseEnvelope {
        ResponseEnvelope(
            ok: false, code: .notFound, stepId: method, retryable: false, facts: .object([:]),
            activeLocale: "zh-Hans", direction: .ltr, messageKey: "err.not_found",
            params: [:], message: "method not found", nextAction: nil, diagnostic: nil
        )
    }

    func call(method: String, params: JSONValue, locale: String?) async -> ResponseEnvelope {
        lock.withLock { calls.append(RecordedCall(method: method, params: params)) }
        switch method {
        case "capture.waterfall":
            return lock.withLock { waterfallEnvelope } ?? notFoundEnv(method)
        case "capture.replay":
            return lock.withLock { replayEnvelope } ?? notFoundEnv(method)
        case "capture.export_har":
            return lock.withLock { exportHarEnvelope } ?? notFoundEnv(method)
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
        default:
            return notFoundEnv(method)
        }
    }
}

final class Wave84CaptureWaterfallUxTests: XCTestCase {
    private func makeDefaults() -> UserDefaults {
        let suite = "dev.flx.tests.wave84.\(UUID().uuidString)"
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

    // C1-1: Waterfall model decoding, host/path desensitization, and strict zero-fake-0ms timing guard
    func testWaterfallDecodingAndZeroFakeZeroMsGuard() throws {
        let zeroTimings = WaterfallTimingPhases(dnsMs: 0, connectMs: 0, tlsMs: nil, ttfbMs: 0, totalMs: 0)
        XCTAssertNil(zeroTimings.dnsMs)
        XCTAssertNil(zeroTimings.connectMs)
        XCTAssertNil(zeroTimings.tlsMs)
        XCTAssertNil(zeroTimings.ttfbMs)
        XCTAssertNil(zeroTimings.resolvedTotalMs)
        XCTAssertEqual(zeroTimings.formattedTotalText, "—")
        XCTAssertTrue(zeroTimings.visibleSegments().isEmpty, "0 ms / inapplicable phases must stay hidden")

        // Mixed phases: only positive phases appear in proportional segments; 0ms TLS is omitted
        let mixed = WaterfallTimingPhases(dnsMs: 10, connectMs: 20, tlsMs: 0, ttfbMs: 70, totalMs: nil)
        XCTAssertEqual(mixed.resolvedTotalMs, 100)
        XCTAssertEqual(mixed.formattedTotalText, "100 ms")
        let segs = mixed.visibleSegments()
        XCTAssertEqual(segs.map(\.kind), [.dns, .connect, .ttfb])
        XCTAssertEqual(segs[0].fraction, 0.1, accuracy: 0.001)
        XCTAssertEqual(segs[1].fraction, 0.2, accuracy: 0.001)
        XCTAssertEqual(segs[2].fraction, 0.7, accuracy: 0.001)

        let facts: JSONValue = .object([
            "state_version": .int(9),
            "rewrite_rule_count": .int(2),
            "mock_rule_count": .int(1),
            "entries": .array([
                .object([
                    "id": .string("req-1"),
                    "method": .string("post"),
                    "url": .string("https://user:secret@api.github.com/v1/items?token=TOPSECRET#frag"),
                    "status_code": .int(200),
                    "timings": .object([
                        "dns_ms": .int(4),
                        "connect_ms": .int(0),
                        "tls_ms": .int(16),
                        "ttfb_ms": .int(30),
                        "total_ms": .int(50)
                    ]),
                    "rewrite_rule": .string("inject-header"),
                    "rewritten": .bool(true),
                    "response_bytes": .int(2048)
                ]),
                .object([
                    "id": .string("req-2"),
                    "method": .string("CONNECT"),
                    "host": .string("edge.example.com"),
                    "dns_ms": .int(0),
                    "total_ms": .int(0)
                ])
            ])
        ])

        let snap = try XCTUnwrap(CaptureWaterfallSnapshot.decode(from: facts))
        XCTAssertEqual(snap.rewriteRuleCount, 2)
        XCTAssertEqual(snap.mockRuleCount, 1)
        XCTAssertEqual(snap.totalActiveRuleCount, 3)
        XCTAssertEqual(snap.entries.count, 2)

        let first = snap.entries[0]
        XCTAssertEqual(first.method, "POST")
        XCTAssertEqual(first.host, "api.github.com")
        XCTAssertEqual(first.path, "/v1/items")
        XCTAssertFalse(first.displayHostPath.contains("TOPSECRET"))
        XCTAssertFalse(first.displayHostPath.contains("secret"))
        XCTAssertEqual(first.formattedStatusCode, "200")
        XCTAssertEqual(first.timings.visibleSegments().map(\.kind), [.dns, .tls, .ttfb])
        XCTAssertEqual(first.timings.formattedTotalText, "50 ms")
        XCTAssertTrue(first.isRewritten)
        XCTAssertEqual(first.rewriteRuleName, "inject-header")
        XCTAssertFalse(first.privacyBypassed)
        XCTAssertTrue(first.canReplay)

        let second = snap.entries[1]
        XCTAssertEqual(second.formattedStatusCode, "—")
        XCTAssertEqual(second.timings.formattedTotalText, "—")
        XCTAssertTrue(second.timings.visibleSegments().isEmpty)
    }

    // C1-2: Sensitive domain fail-closed privacy bypass badge & replay prevention
    @MainActor
    func testSensitiveDomainPrivacyBypassAndReplayGuards() async throws {
        for sensitive in [
            "idmsa.apple.com", "www.icloud.com", "online.icbc.com.cn",
            "mybank.example.com", "api.stripe.com", "www.paypal.com",
            "accounts.google.com", "oauth.partner.example", "login.microsoftonline.com", "corp.okta.com"
        ] {
            XCTAssertTrue(CapturePrivacyGuard.isSensitiveDomain(sensitive), "Must bypass sensitive domain: \(sensitive)")
            let entry = WaterfallEntry(id: "e-\(sensitive)", method: "CONNECT", host: sensitive, replayable: true)
            XCTAssertTrue(entry.privacyBypassed, "Sensitive domain must force privacyBypassed=true: \(sensitive)")
            XCTAssertFalse(entry.canReplay, "Privacy-bypassed domain must never be replayable: \(sensitive)")
        }

        for normal in ["api.github.com", "httpbin.org", "cdn.example.net", "api.openai.com"] {
            XCTAssertFalse(CapturePrivacyGuard.isSensitiveDomain(normal), "Normal API must not false-positive: \(normal)")
            let entry = WaterfallEntry(id: "e-\(normal)", method: "GET", host: normal, statusCode: 200)
            XCTAssertFalse(entry.privacyBypassed)
            XCTAssertTrue(entry.canReplay)
        }

        // ViewModel fail-closed replay guard: bypassed entry never triggers capture.replay
        let transport = Wave84CaptureTestTransport()
        let vm = AppViewModel(transport: transport, localeStore: makeLocale("zh-Hans"), nodeOverrideDefaults: makeDefaults())
        let bankEntry = WaterfallEntry(id: "bank-1", method: "CONNECT", host: "online.icbc.com.cn", replayable: true)
        let blocked = await vm.replayCapturedRequest(bankEntry)
        XCTAssertNil(blocked)
        XCTAssertFalse(transport.recordedCalls().contains { $0.method == "capture.replay" })
        XCTAssertEqual(vm.liveConnState.statusBanner, "已隐私绕过的请求不支持重放")
        XCTAssertFalse(vm.liveConnState.isStatusBannerError)

        // Normal entry replay succeeds and omits duration when daemon reports 0 ms
        transport.replayEnvelope = ResponseEnvelope(
            ok: true, code: .ok, stepId: "capture.replay", retryable: false,
            facts: .object(["source_id": .string("req-9"), "replayed_id": .string("req-10"), "status_code": .int(201), "duration_ms": .int(0)]),
            activeLocale: "zh-Hans", direction: .ltr, messageKey: "ok", params: [:], message: "OK", nextAction: nil, diagnostic: nil
        )
        let apiEntry = WaterfallEntry(id: "req-9", method: "POST", host: "api.github.com", path: "/repos", statusCode: 200)
        let replayOpt = await vm.replayCapturedRequest(apiEntry)
        let replayed = try XCTUnwrap(replayOpt)
        XCTAssertEqual(replayed.statusCode, 201)
        XCTAssertNil(replayed.durationMs, "0 ms duration must normalize to nil")
        XCTAssertEqual(vm.liveConnState.statusBanner, "已重放 api.github.com · 201")
    }

    // C1-3: Sanitized HAR export defense-in-depth & legacy daemon graceful degradation
    @MainActor
    func testSanitizedHarExportAndLegacyDaemonGracefulDegradation() async throws {
        let transport = Wave84CaptureTestTransport()
        let vm = AppViewModel(transport: transport, localeStore: makeLocale("zh-Hans"), nodeOverrideDefaults: makeDefaults())
        vm.connectionPhase = .connected

        // Legacy daemon (NOT_FOUND on capture.waterfall) degrades cleanly with zero error banner
        let legacyOk = await vm.refreshCaptureWaterfall()
        XCTAssertFalse(legacyOk)
        XCTAssertFalse(vm.liveConnState.isWaterfallSupported)
        XCTAssertNil(vm.liveConnState.waterfallSnapshot)
        XCTAssertNil(vm.liveConnState.statusBanner)
        XCTAssertFalse(vm.liveConnState.isStatusBannerError)

        // Legacy daemon (NOT_FOUND on capture.export_har) surfaces gentle non-error unsupported notice
        let legacyExport = await vm.exportSanitizedHar()
        XCTAssertNil(legacyExport)
        XCTAssertFalse(vm.liveConnState.isStatusBannerError)
        XCTAssertEqual(vm.liveConnState.statusBanner, "当前本地网络服务版本暂不支持此操作")

        // Modern daemon returning HAR with unredacted credentials gets defense-in-depth redacted
        let rawHar = """
        {"log":{"version":"1.2","entries":[{"request":{"method":"GET","url":"https://alice:pw123@api.example.com/v1?access_token=SECRET_TOK&page=1","headers":[{"name":"Authorization","value":"Bearer SUPERSECRET"},{"name":"Accept","value":"application/json"}],"cookies":[{"name":"sid","value":"COOKIE_VAL"}],"queryString":[{"name":"access_token","value":"SECRET_TOK"}]}}]}}
        """
        transport.exportHarEnvelope = ResponseEnvelope(
            ok: true, code: .ok, stepId: "capture.export_har", retryable: false,
            facts: .object(["har_json": .string(rawHar), "entry_count": .int(1), "filename": .string("session-export")]),
            activeLocale: "zh-Hans", direction: .ltr, messageKey: "ok", params: [:], message: "OK", nextAction: nil, diagnostic: nil
        )
        let exportedOpt = await vm.exportSanitizedHar()
        let exported = try XCTUnwrap(exportedOpt)
        XCTAssertEqual(exported.entryCount, 1)
        XCTAssertEqual(exported.suggestedFilename, "session-export.har")
        XCTAssertGreaterThanOrEqual(exported.redactedFieldCount, 4)
        XCTAssertFalse(exported.harJson.contains("SUPERSECRET"))
        XCTAssertFalse(exported.harJson.contains("COOKIE_VAL"))
        XCTAssertFalse(exported.harJson.contains("SECRET_TOK"))
        XCTAssertFalse(exported.harJson.contains("pw123"))
        XCTAssertTrue(exported.harJson.contains("[REDACTED]"))
        XCTAssertTrue(exported.harJson.contains("application/json"))

        let exportCall = try XCTUnwrap(transport.recordedCalls().last { $0.method == "capture.export_har" })
        XCTAssertNil(exportCall.params["redact"], "Daemon rejects unknown 'redact' key and redacts HAR unconditionally")
        XCTAssertNil(exportCall.params["query"], "Daemon rejects unknown 'query' key; host filter uses 'host'")
        XCTAssertEqual(exportCall.params["limit"]?.uint64Value, UInt64(CaptureWaterfallSnapshot.maxRenderedEntries))
    }

    // C1-4: Bounded waterfall entry count guard preventing UI jank on high-volume sessions
    func testBoundedWaterfallRenderCapAndRpcLimitClamping() throws {
        let oversized: [JSONValue] = (0..<300).map { idx in
            .object([
                "id": .string("req-\(idx)"),
                "method": .string("GET"),
                "host": .string("api.example.com"),
                "path": .string("/item/\(idx)"),
                "status_code": .int(200),
                "total_ms": .int(Int64(idx + 1))
            ])
        }
        let snap = try XCTUnwrap(CaptureWaterfallSnapshot.decode(from: .object([
            "entries": .array(oversized),
            "total_count": .int(300)
        ])))
        XCTAssertEqual(snap.entries.count, CaptureWaterfallSnapshot.maxRenderedEntries)
        XCTAssertEqual(snap.entries.count, 120)
        XCTAssertEqual(snap.totalCapturedCount, 300)
        XCTAssertTrue(snap.isTruncated)

        let filtered = CaptureWaterfallFormatter.filterEntries(snap.entries, query: "api.example.com", maxCount: 25)
        XCTAssertEqual(filtered.count, 25)

        XCTAssertEqual(Wave84CaptureRpcParams.waterfall(limit: 9_999)["limit"]?.uint64Value, 200)
        XCTAssertEqual(Wave84CaptureRpcParams.waterfall(limit: 0)["limit"]?.uint64Value, 1)
        XCTAssertNil(Wave84CaptureRpcParams.waterfall(query: "   ")["host"])
        XCTAssertEqual(Wave84CaptureRpcParams.waterfall(query: "api.example.com")["host"], .string("api.example.com"))
        XCTAssertNil(Wave84CaptureRpcParams.waterfall(query: "api.example.com")["query"])
        let replayParams = Wave84CaptureRpcParams.replay(id: "cap-000001", reason: "ui replay")
        XCTAssertEqual(replayParams["entry_id"], .string("cap-000001"))
        XCTAssertNil(replayParams["id"])
    }

    // C2: 12-locale copy parity, zero force unwraps, <= 400 lines, & Strategy B / zero-.monospaced redlines
    func testWave84TwelveLocaleCopyParityAndStaticRedlines() throws {
        let all12 = ["en", "zh-Hans", "zh-Hant", "ja", "de", "ar", "ko", "fr", "es", "pt", "ru", "hi"]
        let w84Keys = UiCopyCatalogWave84.allEnglishKeys
        XCTAssertEqual(w84Keys.count, 26, "Expected all 26 Wave 84 copy keys packed in FlxCopyBlob.c")
        let forbiddenSubstrings = ["clash", "mihomo", "shadowrocket", "surge", "sing-box", "v2ray", "tailscale", "daemon", "flx.sock"]
        let forbiddenWordPattern = try NSRegularExpression(pattern: #"\b(rpc|uds|mcp|json)\b"#, options: [.caseInsensitive])

        for key in w84Keys {
            for loc in all12 {
                XCTAssertTrue(UiCopyCatalog.hasDirectTranslation(key: key, locale: loc), "Missing \(loc)[\(key)]")
                let val = UiCopyCatalog.translate(key: key, chain: [loc]).trimmingCharacters(in: .whitespacesAndNewlines)
                XCTAssertFalse(val.isEmpty, "Empty \(loc)[\(key)]")
                XCTAssertFalse(val.contains("FLX"), "Brand must be lowercase flx in \(loc)[\(key)]")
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

        // Preserve owner UI redlines: Waterfall UI uses tabular sans-serif (.monospacedDigit via flxNumericText), zero .monospaced
        for rel in ["Sources/FlxMacApp/LiveConnWaterfallView.swift", "Sources/FlxMacApp/LiveConnWaterfallRowView.swift"] {
            let src = try String(contentsOf: root.appendingPathComponent(rel), encoding: .utf8)
            XCTAssertFalse(src.contains(".monospaced"), "\(rel) must never use .monospaced")
        }
    }
}
