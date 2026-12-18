// SPDX-License-Identifier: Apache-2.0

import Foundation
import XCTest
@testable import FlxClientCore

private actor MockWave62Transport: FlxRpcTransport {
    struct RecordedCall: Sendable {
        let method: String
        let params: JSONValue
    }

    private(set) var calls: [RecordedCall] = []
    var activeConnections: [JSONValue] = []
    var closedConnections: [JSONValue] = []
    var roamCount: Int64 = 0
    var lastRoamAtMs: Int64? = nil
    var lastRoamReason: String? = nil
    var simulateUnreachable: Bool = false

    func setActiveConnections(_ items: [JSONValue]) { activeConnections = items }
    func setClosedConnections(_ items: [JSONValue]) { closedConnections = items }
    func setUnreachable(_ flag: Bool) { simulateUnreachable = flag }

    private func env(ok: Bool, code: ResponseCode, method: String, facts: JSONValue, msg: String = "ok") -> ResponseEnvelope {
        ResponseEnvelope(
            ok: ok, code: code, stepId: method, retryable: code == .daemonUnreachable, facts: facts,
            activeLocale: "en", direction: .ltr, messageKey: ok ? "ok" : "err.daemon_unreachable",
            params: [:], message: msg, nextAction: nil, diagnostic: nil
        )
    }

    func call(method: String, params: JSONValue, locale: String?) async -> ResponseEnvelope {
        calls.append(RecordedCall(method: method, params: params))
        if simulateUnreachable {
            return env(ok: false, code: .daemonUnreachable, method: method, facts: .object([:]), msg: "daemon offline")
        }
        switch method {
        case "conn.list":
            let state = params["state"]?.stringValue ?? "active"
            let rows: [JSONValue]
            switch state {
            case "closed": rows = closedConnections
            case "all": rows = activeConnections + closedConnections
            default: rows = activeConnections
            }
            return env(ok: true, code: .ok, method: method, facts: .object([
                "state_version": .int(10),
                "state": .string(state),
                "count": .int(Int64(rows.count)),
                "total_matched": .int(Int64(rows.count)),
                "active_count": .int(Int64(activeConnections.count)),
                "closed_history_count": .int(Int64(closedConnections.count)),
                "connections": .array(rows)
            ]))
        case "conn.close":
            let id = params["id"]?.stringValue ?? ""
            var closed = false
            if let idx = activeConnections.firstIndex(where: { $0["id"]?.stringValue == id }) {
                let removed = activeConnections.remove(at: idx)
                closedConnections.insert(removed, at: 0)
                closed = true
            }
            return env(ok: true, code: .ok, method: method, facts: .object([
                "state_version": .int(11),
                "id": .string(id),
                "closed": .bool(closed),
                "cancelled": .bool(closed)
            ]))
        case "conn.close_all":
            let ids = activeConnections.compactMap { $0["id"]?.stringValue }
            closedConnections.insert(contentsOf: activeConnections, at: 0)
            activeConnections.removeAll()
            return env(ok: true, code: .ok, method: method, facts: .object([
                "state_version": .int(12),
                "closed_count": .int(Int64(ids.count)),
                "closed_ids": .array(ids.map(JSONValue.string)),
                "remaining_active": .int(0),
                "outbound": params["outbound"] ?? .null,
                "circle_id": params["circle_id"] ?? .null,
                "rule_type": params["rule_type"] ?? .null
            ]))
        case "conn.stats":
            return env(ok: true, code: .ok, method: method, facts: .object([
                "state_version": .int(10),
                "active_count": .int(Int64(activeConnections.count)),
                "closed_history_count": .int(Int64(closedConnections.count)),
                "max_active_conns": .int(512),
                "max_history_conns": .int(1024),
                "total_opened": .int(Int64(activeConnections.count + closedConnections.count)),
                "total_closed": .int(Int64(closedConnections.count)),
                "total_upload_bytes": .int(2048),
                "total_download_bytes": .int(1_572_864),
                "by_outbound": .object([
                    "JP-01": .object([
                        "active_count": .int(Int64(activeConnections.count)),
                        "closed_count": .int(0),
                        "total_count": .int(Int64(activeConnections.count)),
                        "upload_bytes": .int(2048),
                        "download_bytes": .int(1_572_864)
                    ])
                ])
            ]))
        case "network.roam":
            roamCount += 1
            let reason = params["reason"]?.stringValue ?? "manual"
            lastRoamReason = reason
            let ts: Int64 = 1_797_552_346_000
            lastRoamAtMs = ts
            let closedCount = activeConnections.count
            if params["close_stale_conns"]?.boolValue ?? true {
                closedConnections.insert(contentsOf: activeConnections, at: 0)
                activeConnections.removeAll()
            }
            return env(ok: true, code: .ok, method: method, facts: .object([
                "state_version": .int(13),
                "debounced": .bool(false),
                "roam_epoch": .int(roamCount),
                "roam_count": .int(roamCount),
                "reason": .string(reason),
                "circle_id": params["circle_id"] ?? .null,
                "close_stale_conns": .bool(params["close_stale_conns"]?.boolValue ?? true),
                "probe_timeout_ms": .int(params["probe_timeout_ms"]?.uint64Value.map(Int64.init) ?? 1500),
                "closed_conns": .int(Int64(closedCount)),
                "closed_tunnels": .int(0),
                "refreshed_circles": .array([.string("personal")]),
                "refreshed_peers": .int(1),
                "skipped_revoked_peers": .int(0),
                "ladder_reset": .bool(true),
                "ladder_scopes_refreshed": .int(1),
                "cleared_sessions": .int(2),
                "cleared_dns_entries": .int(4),
                "last_roam_at_ms": .int(ts)
            ]))
        case "network.roam_status":
            var obj: [String: JSONValue] = [
                "state_version": .int(13),
                "roam_epoch": .int(roamCount),
                "roam_count": .int(roamCount),
                "suppressed_debounces": .int(0),
                "in_flight": .bool(false),
                "closed_conns": .int(0),
                "closed_tunnels": .int(0),
                "refreshed_circles": .array([.string("personal")]),
                "refreshed_peers": .int(1),
                "skipped_revoked_peers": .int(0),
                "ladder_reset": .bool(false),
                "ladder_scopes_refreshed": .int(0),
                "circle_probe_timestamps_ms": .object(["personal": .int(1_797_552_346_000)])
            ]
            if let ts = lastRoamAtMs { obj["last_roam_at_ms"] = .int(ts) }
            if let r = lastRoamReason { obj["last_reason"] = .string(r) }
            return env(ok: true, code: .ok, method: method, facts: .object(obj))
        default:
            return env(ok: true, code: .ok, method: method, facts: .object([:]))
        }
    }
}

final class Wave62LiveConnectionsTests: XCTestCase {
    private static let rpcMetaKeys: Set<String> = [
        "actor_kind", "actor_id", "client_plane", "qos_class", "trust", "locale"
    ]

    private func keysOf(_ val: JSONValue) -> Set<String> {
        guard case .object(let dict) = val else { return [] }
        return Set(dict.keys)
    }

    private func makeDefaults() -> UserDefaults {
        let suite = "dev.flx.tests.wave62.\(UUID().uuidString)"
        let d = UserDefaults(suiteName: suite) ?? .standard
        d.removePersistentDomain(forName: suite)
        return d
    }

    private func sampleConnJson(
        id: String,
        host: String,
        port: Int64 = 443,
        network: String = "tcp",
        ruleType: String = "DOMAIN-SUFFIX",
        rulePayload: String = "github.com",
        outbound: String = "JP-01",
        circleId: String? = nil,
        state: String = "active"
    ) -> JSONValue {
        var obj: [String: JSONValue] = [
            "id": .string(id),
            "network": .string(network),
            "host": .string(host),
            "port": .int(port),
            "rule_type": .string(ruleType),
            "rule_payload": .string(rulePayload),
            "outbound": .string(outbound),
            "state": .string(state),
            "upload_bytes": .int(1024),
            "download_bytes": .int(204_800),
            "started_at_ms": .int(1_797_552_300_000),
            "duration_ms": .int(45_000)
        ]
        if let circleId { obj["circle_id"] = .string(circleId) }
        if state == "closed" { obj["closed_at_ms"] = .int(1_797_552_345_000) }
        return .object(obj)
    }

    func testRpcParamsStrictlyMatchBackendDenyUnknownAllowlists() {
        let connListAllowed: Set<String> = ["state", "outbound", "circle_id", "rule_type", "query", "limit"]
        let listParams = Wave62RpcParams.connList(
            state: .active, outbound: "  ", circleId: "", ruleType: "DOMAIN", query: "github.com", limit: 999
        )
        XCTAssertTrue(keysOf(listParams).isSubset(of: connListAllowed))
        XCTAssertNil(listParams["outbound"], "Whitespace outbound must be omitted to satisfy opt_clean_str")
        XCTAssertNil(listParams["circle_id"], "Empty circle_id must be omitted to satisfy opt_circle")
        XCTAssertEqual(listParams["rule_type"], .string("DOMAIN"))
        XCTAssertEqual(listParams["query"], .string("github.com"))
        XCTAssertEqual(listParams["limit"]?.uint64Value, 512, "limit must clamp to MAX_CONN_LIST_LIMIT=512")

        let connCloseAllowed = Set(["id", "reason"]).union(Self.rpcMetaKeys)
        let closeParams = Wave62RpcParams.connClose(id: " conn-42 ", reason: "macos ui close")
        XCTAssertTrue(keysOf(closeParams).isSubset(of: connCloseAllowed))
        XCTAssertEqual(closeParams["id"], .string("conn-42"))
        XCTAssertEqual(closeParams["reason"], .string("macos ui close"))

        let connCloseAllAllowed = Set(["outbound", "circle_id", "rule_type", "reason"]).union(Self.rpcMetaKeys)
        let closeAllParams = Wave62RpcParams.connCloseAll(outbound: "JP-01", circleId: "  ", ruleType: nil, reason: "  ")
        XCTAssertTrue(keysOf(closeAllParams).isSubset(of: connCloseAllAllowed))
        XCTAssertEqual(closeAllParams["outbound"], .string("JP-01"))
        XCTAssertNil(closeAllParams["circle_id"])
        XCTAssertNil(closeAllParams["reason"])

        XCTAssertTrue(keysOf(Wave62RpcParams.connStats()).isEmpty, "conn.stats must send empty object {}")
        XCTAssertTrue(keysOf(Wave62RpcParams.networkRoamStatus()).isEmpty, "network.roam_status must send empty object {}")

        let roamAllowed = Set(["reason", "circle_id", "close_stale_conns", "probe_timeout_ms"]).union(Self.rpcMetaKeys)
        let roamParams = Wave62RpcParams.networkRoam(
            reason: .manual, circleId: "personal", closeStaleConns: true, probeTimeoutMs: 50
        )
        XCTAssertTrue(keysOf(roamParams).isSubset(of: roamAllowed))
        XCTAssertEqual(roamParams["reason"], .string("manual"))
        XCTAssertEqual(roamParams["circle_id"], .string("personal"))
        XCTAssertEqual(roamParams["close_stale_conns"], .bool(true))
        XCTAssertEqual(roamParams["probe_timeout_ms"]?.uint64Value, 100, "probe_timeout_ms must clamp to >= 100")
    }

    func testDtoDecodingMatchesBackendSchemaAndFailsClosed() throws {
        let listFacts: JSONValue = .object([
            "state_version": .int(5),
            "state": .string("active"),
            "count": .int(1),
            "total_matched": .int(1),
            "active_count": .int(1),
            "closed_history_count": .int(3),
            "connections": .array([sampleConnJson(id: "conn-1", host: "api.github.com", circleId: "work")])
        ])
        let page = try XCTUnwrap(listFacts.decode(LiveConnListPage.self))
        XCTAssertEqual(page.activeCount, 1)
        XCTAssertEqual(page.closedHistoryCount, 3)
        XCTAssertEqual(page.connections.first?.id, "conn-1")
        XCTAssertEqual(page.connections.first?.circleId, "work")
        XCTAssertEqual(page.connections.first?.state, .active)

        // Fail-closed: missing required `connections` array fails decoding
        let malformedList: JSONValue = .object(["state": .string("active"), "count": .int(0)])
        XCTAssertNil(malformedList.decode(LiveConnListPage.self))

        // Fail-closed: unknown roam reason fails decoding
        let badRoam: JSONValue = .object([
            "debounced": .bool(false), "roam_epoch": .int(1), "roam_count": .int(1),
            "reason": .string("bogus_reason"), "close_stale_conns": .bool(true), "probe_timeout_ms": .int(1500),
            "closed_conns": .int(0), "closed_tunnels": .int(0), "refreshed_circles": .array([]),
            "refreshed_peers": .int(0), "skipped_revoked_peers": .int(0), "ladder_reset": .bool(false),
            "ladder_scopes_refreshed": .int(0), "cleared_sessions": .int(0), "cleared_dns_entries": .int(0),
            "last_roam_at_ms": .int(1000)
        ])
        XCTAssertNil(badRoam.decode(NetworkRoamReport.self))
    }

    func testByteDurationHostFormattingAndClientFiltering() {
        XCTAssertEqual(LiveConnFormatter.formatBytes(0), "0 B")
        XCTAssertEqual(LiveConnFormatter.formatBytes(512), "512 B")
        XCTAssertEqual(LiveConnFormatter.formatBytes(1_536), "1.5 KB")
        XCTAssertEqual(LiveConnFormatter.formatBytes(43_008), "42 KB")
        XCTAssertEqual(LiveConnFormatter.formatBytes(2_411_724), "2.3 MB")
        XCTAssertEqual(LiveConnFormatter.formatBytes(1_342_177_280), "1.25 GB")

        XCTAssertEqual(LiveConnFormatter.formatDuration(0), "<1s")
        XCTAssertEqual(LiveConnFormatter.formatDuration(850), "<1s")
        XCTAssertEqual(LiveConnFormatter.formatDuration(3_200), "3s")
        XCTAssertEqual(LiveConnFormatter.formatDuration(60_000), "1m")
        XCTAssertEqual(LiveConnFormatter.formatDuration(95_000), "1m 35s")
        XCTAssertEqual(LiveConnFormatter.formatDuration(3_665_000), "1h 1m")

        XCTAssertEqual(LiveConnFormatter.sanitizeHost("user:secret@api.example.com?token=abc\r\n"), "api.example.com")
        XCTAssertEqual(LiveConnFormatter.sanitizeHost("\u{200B}  "), "—")

        let records = [
            LiveConnRecord(id: "conn-1", network: "tcp", host: "api.github.com", port: 443, ruleType: "DOMAIN-SUFFIX", rulePayload: "github.com", outbound: "JP-01", circleId: "work"),
            LiveConnRecord(id: "conn-2", network: "udp", host: "dns.google", port: 53, ruleType: "IP-CIDR", rulePayload: "8.8.8.8/32", outbound: "direct")
        ]
        XCTAssertEqual(LiveConnFormatter.filterRecords(records, query: "").count, 2)
        XCTAssertEqual(LiveConnFormatter.filterRecords(records, query: "github").map(\.id), ["conn-1"])
        XCTAssertEqual(LiveConnFormatter.filterRecords(records, query: "direct udp").map(\.id), ["conn-2"])
        XCTAssertEqual(LiveConnFormatter.filterRecords(records, query: "work jp-01").map(\.id), ["conn-1"])
        XCTAssertTrue(LiveConnFormatter.filterRecords(records, query: "nonexistent-host").isEmpty)
    }

    @MainActor
    func testViewModelLiveConnLifecycleCloseRoamPollingAndCmdK() async {
        let transport = MockWave62Transport()
        await transport.setActiveConnections([
            sampleConnJson(id: "conn-1", host: "api.github.com", outbound: "JP-01", circleId: "work"),
            sampleConnJson(id: "conn-2", host: "cdn.openai.com", outbound: "US-01")
        ])
        let defaults = makeDefaults()
        let localeStore = GlobalLocaleStore(defaults: defaults, preferredLanguages: ["zh-Hans"], initialPreference: "zh-Hans")
        let vm = AppViewModel(transport: transport, localeStore: localeStore, nodeOverrideDefaults: defaults)
        vm.connectionPhase = .connected

        // 1. Open sheet -> starts visibility-gated polling; resign active -> stops polling immediately
        vm.openLiveConnectionsSheet()
        XCTAssertTrue(vm.liveConnState.isSheetPresented)
        XCTAssertTrue(vm.liveConnState.isPollingActive)

        vm.setLiveConnWindowActive(false)
        XCTAssertFalse(vm.liveConnState.isPollingActive, "Polling must stop when window becomes inactive")

        vm.setLiveConnWindowActive(true)
        XCTAssertTrue(vm.liveConnState.isPollingActive, "Polling resumes when visible & active & connected")

        // 2. Refresh snapshot populates list, stats, and roam status
        let ok = await vm.refreshLiveConnectionsSnapshot()
        XCTAssertTrue(ok)
        XCTAssertEqual(vm.liveConnState.connections.count, 2)
        XCTAssertEqual(vm.liveConnState.activeCount, 2)
        XCTAssertEqual(vm.liveConnState.stats?.totalDownloadBytes, 1_572_864)
        XCTAssertEqual(vm.liveConnState.roamStatus?.roamCount, 0)

        // 3. Single connection close
        let closedOne = await vm.closeLiveConnection(id: "conn-1", hostDisplay: "api.github.com:443")
        XCTAssertTrue(closedOne)
        XCTAssertEqual(vm.liveConnState.activeCount, 1)
        XCTAssertEqual(vm.liveConnState.connections.map(\.id), ["conn-2"])

        // 4. Close all active connections
        let closedAll = await vm.closeAllLiveConnections()
        XCTAssertEqual(closedAll, 1)
        XCTAssertEqual(vm.liveConnState.activeCount, 0)
        XCTAssertTrue(vm.liveConnState.connections.isEmpty)

        // 5. Manual roam triggers network.roam with reason="manual"
        let report = await vm.triggerManualRoam()
        XCTAssertEqual(report?.reason, .manual)
        XCTAssertEqual(report?.roamCount, 1)
        XCTAssertEqual(vm.liveConnState.roamStatus?.roamCount, 1)

        // 6. Close sheet cancels polling immediately
        vm.closeLiveConnectionsSheet()
        XCTAssertFalse(vm.liveConnState.isSheetPresented)
        XCTAssertFalse(vm.liveConnState.isPollingActive)

        // 7. ⌘K command palette discovers all 3 Wave 62 quick actions
        XCTAssertTrue(vm.filteredIcebergPaletteEntries(query: "实时连接").contains { $0.id == "action.open_live_connections" })
        XCTAssertTrue(vm.filteredIcebergPaletteEntries(query: "断开全部").contains { $0.id == "action.close_all_connections" })
        XCTAssertTrue(vm.filteredIcebergPaletteEntries(query: "重连网络").contains { $0.id == "action.roam_network" })

        // Quick action `action.close_all_connections` opens sheet with inline confirmation armed
        vm.runIcebergQuickAction("action.close_all_connections")
        XCTAssertTrue(vm.liveConnState.isSheetPresented)
        XCTAssertTrue(vm.liveConnState.isConfirmingCloseAll)
        vm.closeLiveConnectionsSheet()
    }

    func testWave62SixLocaleCopyParityAndZeroForceUnwraps() throws {
        let locales = ["en", "zh-Hans", "zh-Hant", "ja", "de", "ar"]
        let forbiddenTokens = ["clash", "mihomo", "shadowrocket", "tailscale", "sing-box", "v2ray", "daemon", "rpc", "uds", "json", "mcp"]
        let w62Keys = UiCopyCatalogWave62.allEnglishKeys
        XCTAssertEqual(w62Keys.count, 41, "Expected all 41 Wave 62 copy keys packed in FlxCopyBlob.c")

        for loc in locales {
            for key in w62Keys {
                XCTAssertTrue(UiCopyCatalog.hasDirectTranslation(key: key, locale: loc), "Missing \(loc)[\(key)]")
                let text = UiCopyCatalog.translate(key: key, chain: [loc])
                XCTAssertFalse(text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty, "Empty \(loc)[\(key)]")
                XCTAssertFalse(text.contains("FLX"), "Brand must be lowercase flx in \(loc)[\(key)]")
                let lower = text.lowercased()
                for bad in forbiddenTokens {
                    XCTAssertFalse(lower.contains(bad), "Forbidden token '\(bad)' in \(loc)[\(key)]: \(text)")
                }
                for scalar in text.unicodeScalars {
                    let cp = scalar.value
                    XCTAssertFalse((0x1F300...0x1FAFF).contains(cp) || (0x2600...0x27BF).contains(cp), "Forbidden emoji in \(loc)[\(key)]")
                }
            }
        }

        // Verify 0 Swift force unwraps & <= 400 lines across clients/macos/Sources/
        let macosRoot = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
        let sourcesDir = macosRoot.appendingPathComponent("Sources")
        let forcePattern = try NSRegularExpression(pattern: #"([A-Za-z0-9_)\]]|\?)!(?!=)"#)
        let enumerator = FileManager.default.enumerator(at: sourcesDir, includingPropertiesForKeys: nil)
        while let url = enumerator?.nextObject() as? URL {
            guard url.pathExtension == "swift" else { continue }
            let content = try String(contentsOf: url, encoding: .utf8)
            let lineCount = content.split(separator: "\n", omittingEmptySubsequences: false).count
            XCTAssertLessThanOrEqual(lineCount, 400, "\(url.lastPathComponent) exceeds 400-line cap (\(lineCount) lines)")
            for (idx, line) in content.split(separator: "\n", omittingEmptySubsequences: false).enumerated() {
                let code = String(line).components(separatedBy: "//").first ?? ""
                let ns = code as NSString
                XCTAssertNil(
                    forcePattern.firstMatch(in: code, range: NSRange(location: 0, length: ns.length)),
                    "Forbidden Swift force unwrap in \(url.lastPathComponent):\(idx + 1): \(line)"
                )
            }
        }
    }
}
