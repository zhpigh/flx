// SPDX-License-Identifier: Apache-2.0

import Foundation
import ImageIO
import UniformTypeIdentifiers
import XCTest
@testable import FlxClientCore

final class Wave15BUxSubMgmtQrTests: XCTestCase {
    private func makeIsolatedDefaults() -> UserDefaults {
        let suite = "dev.flx.tests.w15b.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defaults.removePersistentDomain(forName: suite)
        return defaults
    }

    func testZeroCompetitorNamesInAllSixLocalesAndParity() {
        let forbidden = ["clash", "shadowrocket", "surge", "sing-box", "singbox", "v2ray"]
        let locales = ["en", "zh-Hans", "zh-Hant", "ja", "de", "ar"]
        let allKeys = UiCopyCatalog.allEnglishKeys
        XCTAssertTrue(allKeys.contains("add.placeholder"))
        XCTAssertTrue(allKeys.contains("subs.delete"))
        XCTAssertTrue(allKeys.contains("err.sub_dns_failed"))

        for locale in locales {
            for key in allKeys {
                XCTAssertTrue(
                    UiCopyCatalog.hasDirectTranslation(key: key, locale: locale),
                    "Missing key '\(key)' in locale '\(locale)'"
                )
                let text = UiCopyCatalog.translate(key: key, chain: [locale]).lowercased()
                for brand in forbidden {
                    XCTAssertFalse(
                        text.contains(brand),
                        "Forbidden competitor name '\(brand)' found in locale '\(locale)' key '\(key)': \(text)"
                    )
                }
            }
        }
    }

    func testVisionQrCodeDecodeRoundTripForHttpHttpsAndNodeUri() throws {
        let samples = [
            "http://sub.example.com/api/v1/client/subscribe?token=demo123",
            "https://sub.example.com/feed/v2",
            "vless://11111111-2222-3333-4444-555555555555@hk.example.com:443#HK-01"
        ]
        let tmpURL = FileManager.default.temporaryDirectory.appendingPathComponent("flx-qr-\(UUID().uuidString).png")
        defer { try? FileManager.default.removeItem(at: tmpURL) }
        for expected in samples {
            let cgImage = try XCTUnwrap(QrCodeDecoder.generateQrCGImage(from: expected))
            XCTAssertEqual(try QrCodeDecoder.decode(cgImage: cgImage), expected)
            let pngData = try encodePNG(cgImage)
            XCTAssertEqual(try QrCodeDecoder.decode(imageData: pngData), expected)
            try pngData.write(to: tmpURL)
            XCTAssertEqual(try QrCodeDecoder.decode(fileURL: tmpURL), expected)
        }

        // Blank white image without QR code must throw .noQrCodeFound
        let ctx = CGContext(
            data: nil, width: 64, height: 64, bitsPerComponent: 8, bytesPerRow: 256,
            space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
        )!
        ctx.setFillColor(CGColor(red: 1, green: 1, blue: 1, alpha: 1))
        ctx.fill(CGRect(x: 0, y: 0, width: 64, height: 64))
        XCTAssertThrowsError(try QrCodeDecoder.decode(cgImage: ctx.makeImage()!)) { error in
            XCTAssertEqual(error as? QrCodeDecoder.DecodeError, .noQrCodeFound)
        }
    }

    @MainActor
    func testUdsRpcClientLongTimeoutsAndLocalizedClientErrors() async {
        XCTAssertEqual(UdsRpcClient.effectiveReadTimeout(for: "status", baseTimeout: 5.0), 5.0)
        XCTAssertEqual(UdsRpcClient.effectiveReadTimeout(for: "sub.fetch", baseTimeout: 5.0), 30.0)
        XCTAssertEqual(UdsRpcClient.effectiveReadTimeout(for: "sub.refresh", baseTimeout: 5.0), 30.0)
        XCTAssertEqual(UdsRpcClient.effectiveReadTimeout(for: "heal.run", baseTimeout: 5.0), 30.0)
        XCTAssertEqual(UdsRpcClient.effectiveReadTimeout(for: "nodes.test_latency", baseTimeout: 5.0), 30.0)

        let deadClient = UdsRpcClient(
            socketPath: "/tmp/flx-nonexistent-\(UUID().uuidString.prefix(8)).sock",
            tokenFilePath: nil,
            explicitToken: "none",
            defaultLocale: "zh-Hans"
        )
        let env = await deadClient.call(method: "status", params: .object([:]), locale: "zh-Hans")
        XCTAssertFalse(env.ok)
        XCTAssertEqual(env.code, .daemonUnreachable)
        XCTAssertFalse(env.message.contains("An unexpected internal error"))
        XCTAssertFalse(env.message.contains("Local flx daemon is not reachable"))
        XCTAssertTrue(env.message.contains("flx"))

        let store = GlobalLocaleStore(defaults: makeIsolatedDefaults(), preferredLanguages: ["zh-Hans"])
        let subKeys = [
            "err.sub_dns_failed",
            "err.sub_fetch_timeout",
            "err.sub_http_error",
            "err.sub_ssrf_blocked",
            "err.sub_fetch_failed"
        ]
        for key in subKeys {
            let errEnv = ResponseEnvelope(
                ok: false, code: .internalError, stepId: "sub.fetch", retryable: true,
                facts: .object([:]), activeLocale: "en", direction: .ltr,
                messageKey: key, params: ["host": "sub.example.com", "status": "502"],
                message: "English fallback", nextAction: nil, diagnostic: nil
            )
            let rendered = store.renderEnvelopeMessage(errEnv)
            XCTAssertNotEqual(rendered, key)
            XCTAssertTrue(rendered.contains("sub.example.com"))
            XCTAssertNotEqual(rendered, "English fallback")
        }
    }

    @MainActor
    func testHttpAndHttpsSubscriptionAutoDismissAndToastScoping() async throws {
        XCTAssertTrue(TrafficFormatter.isSubscriptionUrl("http://sub.example.com/list"))
        XCTAssertTrue(TrafficFormatter.isSubscriptionUrl("https://sub.example.com/list?token=1"))
        XCTAssertFalse(TrafficFormatter.isSubscriptionUrl("vless://uuid@host:443#n"))

        let defaults = makeIsolatedDefaults()
        let transport = Wave15MockTransport()
        let vm = AppViewModel(
            transport: transport,
            themeController: ThemeController(defaults: defaults),
            localeStore: GlobalLocaleStore(defaults: defaults, preferredLanguages: ["zh-Hans"]),
            toastAutoDismissSeconds: 0.15,
            nodeOverrideDefaults: defaults
        )
        vm.activePage = .connect
        vm.isAddSheetPresented = true
        vm.addInputText = "http://sub.example.com/feed"

        await vm.submitAddInput()
        XCTAssertEqual(transport.lastMethod, "sub.list")
        XCTAssertEqual(transport.callCount("sub.fetch"), 1)
        XCTAssertFalse(vm.isAddSheetPresented, "Add modal must auto-dismiss on success")
        XCTAssertEqual(vm.addInputText, "")
        XCTAssertEqual(vm.visibleToastForCurrentPage?.tone, .success)

        // Switching primary nav tab immediately clears toast so errors never float across tabs
        vm.showToast("Subscription DNS failed", tone: .error, page: .connect, logToRuntime: true)
        XCTAssertNotNil(vm.visibleToastForCurrentPage)
        XCTAssertTrue(vm.runtimeLogEvents.contains { $0.summary.contains("Subscription DNS failed") })

        vm.selectPage(.rules)
        XCTAssertNil(vm.visibleToastForCurrentPage)
        XCTAssertNil(vm.activeToast)

        // Auto-dismiss timer clears toast automatically after timeout
        vm.showToast("Temporary error", tone: .error, page: .rules, logToRuntime: false)
        XCTAssertNotNil(vm.visibleToastForCurrentPage)
        try await Task.sleep(nanoseconds: 250_000_000)
        XCTAssertNil(vm.visibleToastForCurrentPage)
    }

    @MainActor
    func testInfoPlaceholderDemotionAndSubRemovalActions() async {
        let defaults = makeIsolatedDefaults()
        let transport = Wave15MockTransport()
        let vm = AppViewModel(
            transport: transport,
            themeController: ThemeController(defaults: defaults),
            localeStore: GlobalLocaleStore(defaults: defaults, preferredLanguages: ["en"]),
            toastAutoDismissSeconds: 0,
            nodeOverrideDefaults: defaults
        )
        vm.activePage = .connect
        await vm.refreshIfChanged(force: true)

        XCTAssertEqual(vm.firstEligibleDefaultNode?.name, "HK-Edge-01")
        XCTAssertFalse(vm.quickSwitchNodes.contains { $0.isInfoPlaceholder })

        let groups = vm.groupedUserNodes(defaultGroupTitle: "My Nodes")
        let asia = try? XCTUnwrap(groups.first { $0.rawGroup == "AsiaSub" })
        XCTAssertEqual(asia?.isRealSubscription, true)
        XCTAssertEqual(asia?.nodes.first?.name, "HK-Edge-01")
        XCTAssertFalse(asia?.nodes.contains { $0.isInfoPlaceholder } ?? true)
        XCTAssertEqual(asia?.infoNodes.first?.isInfoPlaceholder, true)

        let manual = groups.first { $0.isManualGroup }
        XCTAssertEqual(manual?.isRealSubscription, false)
        XCTAssertEqual(manual?.nodes.map(\.name), ["DIY-JP-01"])

        // testLatency(names: nil) skips placeholder nodes
        await vm.testLatency()
        XCTAssertFalse(transport.lastLatencyNames.contains("Traffic Reset: 29 Days Left"))
        XCTAssertFalse(transport.lastLatencyNames.contains("26.59 GB | 200 GB"))

        // Remove real subscription group via sub.remove
        let subRes = await vm.removeSubscription(group: "AsiaSub", removeNodes: true)
        XCTAssertEqual(subRes?.removedSubscription, true)
        XCTAssertEqual(transport.lastRemovedGroup, "AsiaSub")
        XCTAssertFalse(vm.subscriptions.contains { $0.group == "AsiaSub" })

        // Clear manual nodes via sub.remove(group: "")
        let manualRes = await vm.removeSubscription(group: "", removeNodes: true)
        XCTAssertEqual(manualRes?.group, "")
        XCTAssertEqual(transport.lastRemovedGroup, "")
    }

    @MainActor
    func testLiveRustDaemonWave15BSubRemoveAndInfoNodeE2E() async throws {
        let env = ProcessInfo.processInfo.environment
        guard let binPath = env["FLX_LIVE_DAEMON_BIN"] ?? env["FLX_DAEMON_BIN"],
              !binPath.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            throw XCTSkip("Set FLX_LIVE_DAEMON_BIN to run Wave 15B real Rust UDS E2E")
        }

        let runtimeDir = try EmbeddedDaemonManager.makeIsolatedTempDirectory(prefix: "flx-w15b")
        let config = EmbeddedDaemonConfig(
            binaryURL: URL(fileURLWithPath: binPath),
            runtimeDirectory: runtimeDir,
            mixedListenAddr: "127.0.0.1:0",
            confirmMs: 10_000,
            startupTimeoutSeconds: 8.0,
            shutdownTimeoutSeconds: 3.0,
            removeRuntimeDirectoryOnStop: true,
            extraEnvironment: ["FLX_SYSPROXY_DRY_RUN": "1"]
        )
        let daemon = EmbeddedDaemonManager(config: config)
        defer { daemon.stop() }
        try daemon.start()

        let defaults = makeIsolatedDefaults()
        let client = daemon.makeRpcClient(defaultLocale: "zh-Hans", timeoutSeconds: 8.0)
        let vm = AppViewModel(
            transport: client,
            themeController: ThemeController(defaults: defaults),
            localeStore: GlobalLocaleStore(defaults: defaults, preferredLanguages: ["zh-Hans"]),
            toastAutoDismissSeconds: 0,
            nodeOverrideDefaults: defaults
        )
        vm.activePage = .connect
        await vm.refreshIfChanged(force: true)

        // Import one placeholder node + two real manual nodes via real daemon nodes.import
        let importPayload = """
        vless://11111111-1111-1111-1111-111111111111@127.0.0.53:443#Traffic%20Reset%3A%2029%20Days%20Left
        vless://22222222-2222-2222-2222-222222222222@hk.flx.example:443#HK-Real-01
        vless://33333333-3333-3333-3333-333333333333@sg.flx.example:443#SG-Timeout-01
        """
        vm.isAddSheetPresented = true
        await vm.submitAddInput(importPayload)
        XCTAssertNil(vm.lastAddError)
        XCTAssertFalse(vm.isAddSheetPresented)

        let infoNode = vm.nodes.first { $0.name.contains("Traffic Reset") }
        XCTAssertEqual(infoNode?.isInfoNode, true)
        XCTAssertEqual(infoNode?.isInfoPlaceholder, true)
        XCTAssertEqual(vm.firstEligibleDefaultNode?.name, "HK-Real-01")
        XCTAssertEqual(vm.status?.selectedOutbound, "HK-Real-01")

        // Clean timed-out node via nodes.remove
        vm.latencyFailedNodes.insert("SG-Timeout-01")
        let cleaned = await vm.cleanTimedOutNodes()
        XCTAssertEqual(cleaned, 1)
        XCTAssertFalse(vm.nodes.contains { $0.name == "SG-Timeout-01" })

        // Clear remaining manual ungrouped nodes via real Rust sub.remove(group: "")
        let cleared = await vm.removeSubscription(group: "", removeNodes: true)
        XCTAssertNotNil(cleared)
        XCTAssertGreaterThanOrEqual(cleared?.removedNodesCount ?? 0, 2)
        XCTAssertEqual(cleared?.selectedOutbound, "direct")
        XCTAssertTrue(vm.manualUserNodes.isEmpty)
    }

    private func encodePNG(_ image: CGImage) throws -> Data {
        let data = NSMutableData()
        guard let dest = CGImageDestinationCreateWithData(
            data, UTType.png.identifier as CFString, 1, nil
        ) else {
            throw NSError(domain: "Wave15BTest", code: 1)
        }
        CGImageDestinationAddImage(dest, image, nil)
        guard CGImageDestinationFinalize(dest) else {
            throw NSError(domain: "Wave15BTest", code: 2)
        }
        return data as Data
    }
}

private final class Wave15MockTransport: FlxRpcTransport, @unchecked Sendable {
    private let lock = NSLock()
    private var counts: [String: Int] = [:]
    private var stateVersion: UInt64 = 1
    private var selectedOutbound = "direct"
    private(set) var lastMethod: String = ""
    private(set) var lastRemovedGroup: String?
    private(set) var lastLatencyNames: [String] = []
    private var nodes: [OutboundNode] = [
        OutboundNode(name: "Traffic Reset: 29 Days Left", protocolName: "vless", server: "127.0.0.53", port: 443, group: "AsiaSub", isInfoNode: true),
        OutboundNode(name: "26.59 GB | 200 GB", protocolName: "vless", server: "info.example.com", port: 443, group: "AsiaSub", isInfoNode: false),
        OutboundNode(name: "HK-Edge-01", protocolName: "vless", server: "hk.example.com", port: 443, group: "AsiaSub", isInfoNode: false),
        OutboundNode(name: "DIY-JP-01", protocolName: "hysteria2", server: "jp.example.com", port: 443, group: nil, isInfoNode: false),
        OutboundNode(name: "direct", protocolName: "direct", server: "", port: 0)
    ]
    private var subs: [SubscriptionMetaView] = [
        SubscriptionMetaView(
            group: "AsiaSub",
            urlHost: "sub.example.com",
            nodeCount: 3,
            uploadBytes: 5 * 1024 * 1024 * 1024,
            downloadBytes: 20 * 1024 * 1024 * 1024,
            totalBytes: 200 * 1024 * 1024 * 1024,
            expireUnixSecs: 1_799_884_800
        )
    ]

    func callCount(_ method: String) -> Int {
        lock.withLock { counts[method] ?? 0 }
    }

    func call(method: String, params: JSONValue, locale: String?) async -> ResponseEnvelope {
        lock.withLock { handleSync(method: method, params: params) }
    }

    private func handleSync(method: String, params: JSONValue) -> ResponseEnvelope {
        counts[method, default: 0] += 1
        lastMethod = method
        switch method {
        case "status":
            let snap = StatusSnapshot(
                stateVersion: stateVersion, mode: .rule, selectedOutbound: selectedOutbound,
                theme: .system, effectiveTheme: .light, locale: "en", activeLocale: "en",
                fakeIp: true, sniffing: true, killSwitch: true, nodeCount: nodes.count,
                activeLeases: 0, activeIsolatedProxies: 0, sysproxyEnabled: true
            )
            return ok(method, encodeValue(snap))
        case "nodes.list":
            return ok(method, .object(["nodes": encodeValue(nodes)]))
        case "sub.list":
            return ok(method, .object([
                "state_version": .int(Int64(stateVersion)),
                "count": .int(Int64(subs.count)),
                "subscriptions": encodeValue(subs)
            ]))
        case "sub.fetch":
            stateVersion += 1
            return ok(method, .object([
                "group": .string("AsiaSub"),
                "imported_count": .int(3),
                "skipped_count": .int(0),
                "total_nodes": .int(Int64(nodes.count)),
                "warnings": .array([]),
                "state_version": .int(Int64(stateVersion))
            ]))
        case "sub.remove":
            let group = params["group"]?.stringValue ?? ""
            lastRemovedGroup = group
            let before = nodes.count
            nodes.removeAll { !$0.isBuiltin && (($0.group ?? "") == group) }
            let removed = before - nodes.count
            let removedSub = !group.isEmpty && subs.contains { $0.group == group }
            if removedSub { subs.removeAll { $0.group == group } }
            stateVersion += 1
            return ok(method, .object([
                "group": .string(group),
                "remove_nodes": .bool(true),
                "removed_subscription": .bool(removedSub),
                "removed_nodes_count": .int(Int64(removed)),
                "remaining_nodes_count": .int(Int64(nodes.count)),
                "selected_outbound": .string("direct"),
                "switched_outbound": .bool(false),
                "state_version": .int(Int64(stateVersion))
            ]))
        case "nodes.test_latency":
            lastLatencyNames = params["names"]?.decode([String].self) ?? []
            return ok(method, .object([
                "state_version": .int(Int64(stateVersion)),
                "results": .array([]),
                "tested_count": .int(Int64(lastLatencyNames.count)),
                "reachable_count": .int(0)
            ]))
        case "node.select":
            selectedOutbound = params["outbound"]?.stringValue ?? selectedOutbound
            stateVersion += 1
            return ok(method, .object(["state_version": .int(Int64(stateVersion))]))
        default:
            return ok(method, .object([:]))
        }
    }

    private func ok(_ method: String, _ facts: JSONValue) -> ResponseEnvelope {
        ResponseEnvelope(
            ok: true, code: .ok, stepId: method, retryable: false, facts: facts,
            activeLocale: "en", direction: .ltr, messageKey: "status.connected",
            params: [:], message: "OK", nextAction: nil, diagnostic: nil
        )
    }

    private func encodeValue<T: Encodable>(_ value: T) -> JSONValue {
        guard let data = try? JSONEncoder().encode(value),
              let json = try? JSONDecoder().decode(JSONValue.self, from: data) else {
            return .null
        }
        return json
    }
}
