// SPDX-License-Identifier: Apache-2.0

import Darwin
import Foundation
import ImageIO
import UniformTypeIdentifiers
import XCTest
@testable import FlxClientCore

/// Wave 15B Round-2 Security Audit & Lux Visual Polish regression tests:
/// - P1-1: QR image size (`<= 16 MiB`) & pre-decode pixel dimension (`<= 4096×4096`) bomb guards
/// - P2-2: Offline polling transitions emit a single Toast/log without 1.5s flooding
/// - P2-3: `is_info_node` selection never invokes `node.select`; UDS EOF never misclassifies stale `errno`
/// - Lux P0-2 / P0-3 / P1-5: 6-locale parity, zero AI/Logs jargon, actor & direct localization
final class Wave15BAuditRegressionTests: XCTestCase {
    private func makeIsolatedDefaults() -> UserDefaults {
        let suite = "dev.flx.tests.wave15b.r2.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defaults.removePersistentDomain(forName: suite)
        return defaults
    }

    // MARK: - P1-1: QR Image OOM & Decompression Bomb Negative Controls

    func testQrDecoderRejectsOversizedBufferAndDecompressionBombHeader() throws {
        // 1. Over 16 MiB byte buffer rejected immediately
        let oversized = Data(repeating: 0x00, count: QrCodeDecoder.maxImageFileBytes + 1)
        XCTAssertThrowsError(try QrCodeDecoder.decode(imageData: oversized)) { err in
            XCTAssertEqual(err as? QrCodeDecoder.DecodeError, .imageTooLarge)
        }

        // 2. Valid 5000×1 PNG rejected BEFORE pixel decode by pre-decode pixel dimension guard
        let bombPng = try makeValidOversizedDimensionPng(width: 5000, height: 1)
        XCTAssertThrowsError(try QrCodeDecoder.decode(imageData: bombPng)) { err in
            XCTAssertEqual(err as? QrCodeDecoder.DecodeError, .imageTooLarge)
        }

        // 3. Non-regular file (directory) and non-file URL rejected cleanly
        let tmpDir = FileManager.default.temporaryDirectory
        XCTAssertThrowsError(try QrCodeDecoder.decode(fileURL: tmpDir)) { err in
            XCTAssertEqual(err as? QrCodeDecoder.DecodeError, .unsupportedFormat)
        }
        let remoteUrl = URL(string: "https://example.com/qr.png")!
        XCTAssertThrowsError(try QrCodeDecoder.decode(fileURL: remoteUrl)) { err in
            XCTAssertEqual(err as? QrCodeDecoder.DecodeError, .unsupportedFormat)
        }

        // 4. Positive control: valid generated QR PNG decodes cleanly via bounded thumbnail path
        let expected = "http://sub.flx.example/feed?id=r2"
        guard let cgImage = QrCodeDecoder.generateQrCGImage(from: expected, scale: 8.0) else {
            return XCTFail("Failed to generate test QR CGImage")
        }
        let pngData = NSMutableData()
        guard let dest = CGImageDestinationCreateWithData(
            pngData,
            UTType.png.identifier as CFString,
            1,
            nil
        ) else {
            return XCTFail("Failed to create PNG destination")
        }
        CGImageDestinationAddImage(dest, cgImage, nil)
        XCTAssertTrue(CGImageDestinationFinalize(dest))
        XCTAssertEqual(try QrCodeDecoder.decode(imageData: pngData as Data), expected)
    }

    // MARK: - P2-2: Offline 1.5s Polling Does Not Flood Toast or Runtime Logs

    @MainActor
    func testOfflinePollingDoesNotFloodToastsOrLogs() async {
        let defaults = makeIsolatedDefaults()
        var now = Date(timeIntervalSince1970: 1_760_000_000)
        let transport = AlwaysOfflineTransport()
        let vm = AppViewModel(
            transport: transport,
            themeController: ThemeController(defaults: defaults),
            localeStore: GlobalLocaleStore(defaults: defaults, preferredLanguages: ["zh-Hans"]),
            offlineGraceSeconds: 4.0,
            toastAutoDismissSeconds: 0,
            nowProvider: { now },
            nodeOverrideDefaults: defaults
        )

        // Initial drops within grace window stay `.reconnecting` with zero error logs
        await vm.refreshIfChanged()
        XCTAssertEqual(vm.connectionPhase, .reconnecting)
        XCTAssertTrue(vm.runtimeLogEvents.isEmpty)

        // Crossing 4s grace window transitions to `.offline` and emits exactly 1 toast + 1 log
        now = now.addingTimeInterval(5.0)
        await vm.refreshIfChanged()
        XCTAssertEqual(vm.connectionPhase, .offline)
        XCTAssertNotNil(vm.activeToast)
        XCTAssertEqual(vm.runtimeLogEvents.count, 1)
        let firstToastId = vm.activeToast?.id

        // Dismiss toast manually and poll 4 more times while still offline -> MUST NOT re-fire
        vm.dismissToast()
        for _ in 0..<4 {
            now = now.addingTimeInterval(1.5)
            await vm.refreshIfChanged()
        }
        XCTAssertEqual(vm.connectionPhase, .offline)
        XCTAssertNil(vm.activeToast)
        XCTAssertNotNil(firstToastId)
        XCTAssertEqual(vm.runtimeLogEvents.count, 1)
    }

    // MARK: - P2-3: Info Node Selection Guard & UDS EOF Errno Hygiene

    @MainActor
    func testSelectingInfoPlaceholderNodeNeverCallsNodeSelect() async {
        let defaults = makeIsolatedDefaults()
        let transport = InfoGuardTransport()
        let vm = AppViewModel(
            transport: transport,
            themeController: ThemeController(defaults: defaults),
            localeStore: GlobalLocaleStore(defaults: defaults, preferredLanguages: ["zh-Hans"]),
            nodeOverrideDefaults: defaults
        )

        await vm.refreshIfChanged(force: true)
        XCTAssertEqual(vm.status?.selectedOutbound, "JP-01")

        // Attempting to select the info placeholder inspects it but sends ZERO `node.select` RPCs
        await vm.selectNode("Traffic Reset: 29 Days Left")
        XCTAssertEqual(vm.inspectedNodeName, "Traffic Reset: 29 Days Left")
        XCTAssertEqual(transport.selectCalls, 0)
        XCTAssertEqual(vm.status?.selectedOutbound, "JP-01")
    }

    func testUdsRpcClientEofNeverMisclassifiesAsTimeout() async throws {
        let sockPath = "/tmp/flx-eof-\(UUID().uuidString.prefix(8)).sock"
        defer { unlink(sockPath) }

        let serverFd = Darwin.socket(AF_UNIX, SOCK_STREAM, 0)
        XCTAssertGreaterThanOrEqual(serverFd, 0)
        defer { Darwin.close(serverFd) }

        var addr = sockaddr_un()
        addr.sun_family = sa_family_t(AF_UNIX)
        let bytes = Array(sockPath.utf8CString)
        withUnsafeMutableBytes(of: &addr.sun_path) { raw in
            raw.copyBytes(from: bytes.map { UInt8(bitPattern: $0) })
        }
        let bindRc = withUnsafePointer(to: &addr) { ptr in
            ptr.withMemoryRebound(to: sockaddr.self, capacity: 1) { sockPtr in
                Darwin.bind(serverFd, sockPtr, socklen_t(MemoryLayout<sockaddr_un>.size))
            }
        }
        XCTAssertEqual(bindRc, 0)
        XCTAssertEqual(Darwin.listen(serverFd, 2), 0)

        let acceptQueue = DispatchQueue(label: "dev.flx.test.eof-server")
        acceptQueue.async {
            let clientFd = Darwin.accept(serverFd, nil, nil)
            if clientFd >= 0 {
                // Immediately close without writing a response -> clean EOF (n == 0)
                Darwin.close(clientFd)
            }
        }

        let client = UdsRpcClient(socketPath: sockPath, tokenFilePath: nil, defaultLocale: "zh-Hans", timeoutSeconds: 2.0)
        let env = await client.call(method: "status", params: .object([:]))
        XCTAssertFalse(env.ok)
        XCTAssertEqual(env.code, .daemonUnreachable)
        XCTAssertEqual(env.messageKey, "err.daemon_unreachable")
        XCTAssertNotEqual(env.messageKey, "err.rpc_timeout")
    }

    // MARK: - Lux P0-2 / P0-3 / P1-5 Copy, Actor, and Log Localization Guards

    @MainActor
    func testLuxAiAndLogsCopyZeroJargonAndSixLocaleParity() async {
        let allLocales = ["en", "zh-Hans", "zh-Hant", "ja", "de", "ar"]
        for key in UiCopyCatalogWave15.allEnglishKeys {
            for locale in allLocales {
                XCTAssertTrue(
                    UiCopyCatalog.hasDirectTranslation(key: key, locale: locale),
                    "Missing Wave 15B R2 translation for key=\(key) locale=\(locale)"
                )
            }
        }

        for locale in allLocales {
            let mcpStatus = UiCopyCatalog.translate(key: "ai.mcp_status", chain: [locale])
            let idle = UiCopyCatalog.translate(key: "ai.idle_summary", chain: [locale])
            let preempt = UiCopyCatalog.translate(key: "ai.guard_preempt", chain: [locale])
            XCTAssertFalse(mcpStatus.localizedCaseInsensitiveContains("MCP"), "Jargon in ai.mcp_status (\(locale)): \(mcpStatus)")
            XCTAssertFalse(idle.localizedCaseInsensitiveContains("MCP"), "Jargon in ai.idle_summary (\(locale)): \(idle)")
            XCTAssertFalse(preempt.localizedCaseInsensitiveContains("0ms"), "Jargon in ai.guard_preempt (\(locale)): \(preempt)")
            XCTAssertFalse(UiCopyCatalog.translate(key: "subs.clear_short", chain: [locale]).isEmpty)
            XCTAssertFalse(UiCopyCatalog.translate(key: "subs.clean_short", chain: [locale]).isEmpty)
        }

        let defaults = makeIsolatedDefaults()
        let vm = AppViewModel(
            transport: InfoGuardTransport(),
            themeController: ThemeController(defaults: defaults),
            localeStore: GlobalLocaleStore(defaults: defaults, preferredLanguages: ["zh-Hans"]),
            nodeOverrideDefaults: defaults
        )
        XCTAssertEqual(vm.displayActorLabel("mcp-agent"), "AI 助手")
        XCTAssertEqual(vm.displayActorLabel("macos"), "本机操作")
        XCTAssertEqual(vm.displayOutboundName("direct"), "直连")

        await vm.refreshIfChanged(force: true)
        await vm.testLatency(names: ["JP-01"])
        let latestLog = vm.runtimeLogEvents.first?.summary ?? ""
        XCTAssertTrue(latestLog.contains("测速完成"))
        XCTAssertFalse(latestLog.contains("latency test:"))
    }

    // MARK: - Helpers

    /// Build a tiny valid PNG with width > 4096 so ImageIO parses its IHDR dimensions cleanly.
    private func makeValidOversizedDimensionPng(width: Int, height: Int) throws -> Data {
        let colorSpace = CGColorSpaceCreateDeviceGray()
        guard let ctx = CGContext(
            data: nil,
            width: width,
            height: height,
            bitsPerComponent: 8,
            bytesPerRow: width,
            space: colorSpace,
            bitmapInfo: CGImageAlphaInfo.none.rawValue
        ), let cgImage = ctx.makeImage() else {
            throw NSError(domain: "flx.test", code: 1)
        }
        let pngData = NSMutableData()
        guard let dest = CGImageDestinationCreateWithData(
            pngData,
            UTType.png.identifier as CFString,
            1,
            nil
        ) else {
            throw NSError(domain: "flx.test", code: 2)
        }
        CGImageDestinationAddImage(dest, cgImage, nil)
        XCTAssertTrue(CGImageDestinationFinalize(dest))
        return pngData as Data
    }
}

private final class AlwaysOfflineTransport: FlxRpcTransport, @unchecked Sendable {
    func call(method: String, params: JSONValue, locale: String?) async -> ResponseEnvelope {
        ResponseEnvelope(
            ok: false,
            code: .daemonUnreachable,
            stepId: "uds.connect",
            retryable: true,
            facts: .object([:]),
            activeLocale: locale ?? "zh-Hans",
            direction: .ltr,
            messageKey: "err.daemon_unreachable",
            params: [:],
            message: "本机 flx 服务暂不可达，请稍候重试。",
            nextAction: nil,
            diagnostic: nil
        )
    }
}

private final class InfoGuardTransport: FlxRpcTransport, @unchecked Sendable {
    private let lock = NSLock()
    private var _selectCalls: Int = 0
    var selectCalls: Int {
        lock.lock()
        defer { lock.unlock() }
        return _selectCalls
    }

    func call(method: String, params: JSONValue, locale: String?) async -> ResponseEnvelope {
        switch method {
        case "status":
            return ok(method, .object([
                "state_version": .int(1),
                "mode": .string("rule"),
                "selected_outbound": .string("JP-01"),
                "theme": .string("system"),
                "effective_theme": .string("light"),
                "locale": .string("zh-Hans"),
                "active_locale": .string("zh-Hans"),
                "fake_ip": .bool(true),
                "sniffing": .bool(true),
                "kill_switch": .bool(true),
                "node_count": .int(2),
                "active_leases": .int(0),
                "active_isolated_proxies": .int(0),
                "sysproxy_enabled": .bool(true)
            ]))
        case "nodes.list":
            return ok(method, .object([
                "nodes": .array([
                    .object([
                        "name": .string("Traffic Reset: 29 Days Left"),
                        "protocol": .string("vless"),
                        "server": .string("127.0.0.53"),
                        "port": .int(443),
                        "group": .string("SubA"),
                        "is_info_node": .bool(true)
                    ]),
                    .object([
                        "name": .string("JP-01"),
                        "protocol": .string("vless"),
                        "server": .string("jp.flx.example"),
                        "port": .int(443),
                        "group": .string("SubA"),
                        "is_info_node": .bool(false),
                        "last_rtt_ms": .int(35)
                    ])
                ])
            ]))
        case "node.select":
            lock.withLock { _selectCalls += 1 }
            return ok(method, .object(["state_version": .int(2)]))
        case "nodes.test_latency":
            return ok(method, .object([
                "state_version": .int(1),
                "tested_count": .int(1),
                "reachable_count": .int(1),
                "results": .array([
                    .object([
                        "name": .string("JP-01"),
                        "host": .string("jp.flx.example"),
                        "port": .int(443),
                        "reachable": .bool(true),
                        "rtt_ms": .int(32)
                    ])
                ])
            ]))
        default:
            return ok(method, .object([:]))
        }
    }

    private func ok(_ method: String, _ facts: JSONValue) -> ResponseEnvelope {
        ResponseEnvelope(
            ok: true,
            code: .ok,
            stepId: method,
            retryable: false,
            facts: facts,
            activeLocale: "zh-Hans",
            direction: .ltr,
            messageKey: "ok",
            params: [:],
            message: "OK",
            nextAction: nil,
            diagnostic: nil
        )
    }
}
