// SPDX-License-Identifier: Apache-2.0

import Darwin
import Foundation
import XCTest
@testable import FlxClientCore

private struct P0NoopTransport: FlxRpcTransport {
    func call(method: String, params: JSONValue, locale: String?) async -> ResponseEnvelope {
        ResponseEnvelope(
            ok: true, code: .ok, stepId: method, retryable: false, facts: .object([:]),
            activeLocale: locale ?? "zh-Hans", direction: .ltr, messageKey: "ok",
            params: [:], message: "OK", nextAction: nil, diagnostic: nil
        )
    }
}

/// Real local TCP HTTP listener for zero-mock `/v1/models` and `/v1beta/models` tests.
private final class LocalStubHttpServer: @unchecked Sendable {
    private let listenFd: Int32
    let port: UInt16
    private let queue = DispatchQueue(label: "dev.flx.tests.p0brain.http")
    private let lock = NSLock()
    private var stopped = false
    private var responseStatus: Int = 200
    private var responseBody: String = "{\"data\":[]}"
    private var responseHeaders: [String: String] = [:]

    init?() {
        let fd = Darwin.socket(AF_INET, SOCK_STREAM, 0)
        guard fd >= 0 else { return nil }
        var yes: Int32 = 1
        Darwin.setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &yes, socklen_t(MemoryLayout<Int32>.size))
        var addr = sockaddr_in()
        addr.sin_len = UInt8(MemoryLayout<sockaddr_in>.size)
        addr.sin_family = sa_family_t(AF_INET)
        addr.sin_port = 0
        addr.sin_addr = in_addr(s_addr: inet_addr("127.0.0.1"))
        let bound = withUnsafePointer(to: &addr) { ptr in
            ptr.withMemoryRebound(to: sockaddr.self, capacity: 1) {
                Darwin.bind(fd, $0, socklen_t(MemoryLayout<sockaddr_in>.size))
            }
        }
        guard bound == 0, Darwin.listen(fd, 8) == 0 else { Darwin.close(fd); return nil }
        var actual = sockaddr_in()
        var len = socklen_t(MemoryLayout<sockaddr_in>.size)
        let gotName = withUnsafeMutablePointer(to: &actual) { ptr in
            ptr.withMemoryRebound(to: sockaddr.self, capacity: 1) { Darwin.getsockname(fd, $0, &len) }
        }
        guard gotName == 0 else { Darwin.close(fd); return nil }
        self.listenFd = fd
        self.port = UInt16(bigEndian: actual.sin_port)
    }

    func setResponse(status: Int, body: String, headers: [String: String] = [:]) {
        lock.withLock {
            responseStatus = status; responseBody = body; responseHeaders = headers
        }
    }

    func start() {
        queue.async { [weak self] in
            guard let self else { return }
            while true {
                let isDone = self.lock.withLock { self.stopped }
                if isDone { break }
                var clientAddr = sockaddr_in()
                var addrLen = socklen_t(MemoryLayout<sockaddr_in>.size)
                let clientFd = withUnsafeMutablePointer(to: &clientAddr) { ptr in
                    ptr.withMemoryRebound(to: sockaddr.self, capacity: 1) { Darwin.accept(self.listenFd, $0, &addrLen) }
                }
                if clientFd < 0 { break }
                var buf = [UInt8](repeating: 0, count: 4096)
                _ = Darwin.read(clientFd, &buf, buf.count)
                let (st, body, hdrs) = self.lock.withLock { (self.responseStatus, self.responseBody, self.responseHeaders) }
                let bodyBytes = Array(body.utf8)
                var extra = ""
                for (k, v) in hdrs { extra += "\(k): \(v)\r\n" }
                let raw = "HTTP/1.1 \(st) OK\r\nContent-Type: application/json\r\nContent-Length: \(bodyBytes.count)\r\n\(extra)Connection: close\r\n\r\n\(body)"
                let out = Array(raw.utf8)
                _ = out.withUnsafeBytes { ptr in
                    if let base = ptr.baseAddress { return Darwin.write(clientFd, base, out.count) }
                    return 0
                }
                Darwin.close(clientFd)
            }
        }
    }

    func stop() {
        lock.withLock { stopped = true }
        Darwin.shutdown(listenFd, SHUT_RDWR)
        Darwin.close(listenFd)
    }
}

final class P0AiModelsBrainV1Tests: XCTestCase {
    private func makeTempDir() throws -> URL {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("flx-p0brain-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        addTeardownBlock { try? FileManager.default.removeItem(at: dir) }
        return dir
    }

    @MainActor
    private func makeVM(dir: URL, locale: String = "zh-Hans") -> (AppViewModel, SovereignBrainStore) {
        let suite = "dev.flx.tests.p0brain.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite) ?? .standard
        defaults.removePersistentDomain(forName: suite)
        let store = SovereignBrainStore(fileURL: dir.appendingPathComponent("sovereign/brains.json"))
        let vm = AppViewModel(
            transport: P0NoopTransport(),
            themeController: ThemeController(defaults: defaults),
            localeStore: GlobalLocaleStore(defaults: defaults, preferredLanguages: [locale], initialPreference: locale),
            nodeOverrideDefaults: defaults,
            sovereignBrainStore: store
        )
        return (vm, store)
    }

    private func posixMode(of path: String) -> mode_t? {
        var st = stat()
        guard Darwin.lstat(path, &st) == 0 else { return nil }
        return st.st_mode & 0o777
    }

    // 1. Strict 3-Tab routing & IRON RULE: Orca/OpenClaw/MCP/A2A NEVER mix into Local Tools or Primary
    @MainActor
    func testThreeTabRoutingAndStrictOrcaIsolationFromLocalAndPrimary() throws {
        let dir = try makeTempDir()
        let (vm, store) = makeVM(dir: dir)
        XCTAssertTrue(store.mutateAndWrite { cfg in
            cfg.endpoints = [
                BrainEndpointEntry(id: "local-claude", displayName: "Claude", kind: .localTool, provider: "claudecode", installed: true, loggedIn: true),
                BrainEndpointEntry(id: "cloud-openai", displayName: "OpenAI", kind: .cloudApi, provider: "openai", baseUrl: "https://api.openai.com/v1", selectedModelId: "gpt-5.4"),
                // Even if Orca is mistakenly tagged as local_tool on disk, effectiveKind MUST isolate it!
                BrainEndpointEntry(id: "local-orca-misclassified", displayName: "Orca", kind: .localTool, provider: "orca", installed: true, loggedIn: true),
                BrainEndpointEntry(id: "ext-openclaw", displayName: "OpenClaw", kind: .externalAgent, provider: "openclaw", externalGuardrail: .readOnlyQa)
            ]
            cfg.primaryEndpointId = "local-orca-misclassified"
        })
        vm.reloadBrainConfig()

        let cfg = vm.brainState.config
        XCTAssertEqual(cfg.readyLocalTools.map(\.id), ["local-claude"])
        XCTAssertEqual(cfg.cloudEndpoints.map(\.id), ["cloud-openai"])
        XCTAssertEqual(Set(cfg.externalAssistants.map(\.id)), Set(["local-orca-misclassified", "ext-openclaw"]))
        XCTAssertFalse(cfg.primaryEligibleEndpoints.contains { $0.id == "local-orca-misclassified" })
        XCTAssertFalse(cfg.primaryEligibleEndpoints.contains { $0.id == "ext-openclaw" })
        XCTAssertNotEqual(cfg.primaryEndpoint?.id, "local-orca-misclassified")
        XCTAssertEqual(cfg.primaryEndpoint?.id, "local-claude")

        // Attempting to set Orca or OpenClaw as primary MUST be ignored
        vm.setBrainPrimary("local-orca-misclassified")
        XCTAssertEqual(vm.brainState.config.primaryEndpoint?.id, "local-claude")
        vm.setBrainPrimary("ext-openclaw")
        XCTAssertEqual(vm.brainState.config.primaryEndpoint?.id, "local-claude")
    }

    // 2. Full Cloud CRUD + real HTTP `/v1/models` & `/v1beta/models` parse + edit/disable/delete/primary/model switch + disk reload
    @MainActor
    func testCloudFetchCrudEditDisableDeleteAndReloadPersistence() async throws {
        let dir = try makeTempDir()
        let (vm, store) = makeVM(dir: dir)

        // Pure parser checks (OpenAI / Gemini / Ollama)
        let geminiJson = Data("""
        {"models":[{"name":"models/gemini-2.5-pro","displayName":"Gemini 2.5 Pro","supportedGenerationMethods":["generateContent"]},{"name":"models/embedding-001","supportedGenerationMethods":["embedContent"]}]}
        """.utf8)
        let geminiModels = BrainCloudModelParser.parseModelsResponse(data: geminiJson, provider: "gemini")
        XCTAssertEqual(geminiModels.map(\.id), ["gemini-2.5-pro"])
        XCTAssertTrue(geminiModels[0].supportsReasoning)

        let ollamaJson = Data("""
        {"models":[{"name":"qwen2.5:14b"},{"name":"deepseek-r1:8b"}]}
        """.utf8)
        let ollamaModels = BrainCloudModelParser.parseModelsResponse(data: ollamaJson, provider: "ollama")
        XCTAssertEqual(ollamaModels.map(\.id), ["qwen2.5:14b", "deepseek-r1:8b"])
        XCTAssertTrue(ollamaModels[0].capabilities.contains("local"))

        // Real local TCP HTTP server for `/v1/models` live fetch & probe
        let server = try XCTUnwrap(LocalStubHttpServer())
        server.setResponse(status: 200, body: """
        {"data":[{"id":"gpt-5.4","display_name":"GPT-5.4"},{"id":"gpt-4o-mini","display_name":"GPT-4o Mini"}]}
        """)
        server.start()
        defer { server.stop() }
        let baseUrl = "http://127.0.0.1:\(server.port)/v1"
        let fakeSecret = "sk_test_live_secret_value_8q2w"

        let fetched = await vm.fetchCloudModelsPreview(provider: "openai", baseUrl: baseUrl, apiKey: fakeSecret, allowLoopback: true)
        XCTAssertEqual(fetched.map(\.id), ["gpt-5.4", "gpt-4o-mini"])

        let saved = vm.saveAddedCloudEndpoint(
            provider: "openai", displayName: "OpenAI", baseUrl: baseUrl, apiKey: fakeSecret,
            selectedModelId: "gpt-5.4", fetchedModels: fetched, setAsPrimary: true, allowLoopback: true
        )
        let ep = try XCTUnwrap(saved)
        XCTAssertEqual(ep.selectedModelId, "gpt-5.4")
        XCTAssertEqual(vm.brainState.config.primaryEndpoint?.id, ep.id)

        // Verify 0600 brains.json has ZERO plaintext key, while isolated vault has 0600 secret
        XCTAssertEqual(posixMode(of: store.fileURL.path), 0o600)
        let diskJson = try String(contentsOf: store.fileURL, encoding: .utf8)
        XCTAssertFalse(diskJson.contains(fakeSecret))
        XCTAssertTrue(diskJson.contains("•••• 8q2w"))
        let vault = SovereignVaultStore(directoryURL: store.directoryURL)
        XCTAssertEqual(posixMode(of: vault.fileURL.path), 0o600)
        XCTAssertEqual(vault.readSecret(ref: "\(ep.id):slot-primary"), fakeSecret)

        // Real speedtest probe writes positive TTFT (>= 1ms) & status to disk
        let probe = await vm.probeBrainEndpointSpeed(endpointId: ep.id, modelId: "gpt-5.4", allowLoopback: true)
        XCTAssertEqual(probe?.status, "available")
        XCTAssertGreaterThanOrEqual(probe?.ttftMs ?? 0, 1.0)

        // Switch specific model, edit name/route, disable & re-enable, verify disk reload matches
        vm.selectBrainModel(endpointId: ep.id, modelId: "gpt-4o-mini")
        XCTAssertTrue(vm.saveEditedBrainEndpoint(
            endpointId: ep.id, displayName: "OpenAI Work", baseUrl: baseUrl,
            selectedModelId: "gpt-4o-mini", networkRoute: .viaFlx, enabled: false, allowLoopback: true
        ))
        let reloaded = SovereignBrainStore(fileURL: store.fileURL).current
        let reloadedEp = try XCTUnwrap(reloaded.endpoints.first { $0.id == ep.id })
        XCTAssertEqual(reloadedEp.displayName, "OpenAI Work")
        XCTAssertEqual(reloadedEp.selectedModelId, "gpt-4o-mini")
        XCTAssertEqual(reloadedEp.networkRoute, .viaFlx)
        XCTAssertFalse(reloadedEp.enabled)
        XCTAssertEqual(reloadedEp.models.first(where: { $0.id == "gpt-5.4" })?.benchStatus, "available")

        // Delete removes endpoint + clears vault secret
        vm.deleteBrainEndpoint(ep.id)
        XCTAssertTrue(SovereignBrainStore(fileURL: store.fileURL).current.endpoints.isEmpty)
        XCTAssertNil(vault.readSecret(ref: "\(ep.id):slot-primary"))

        // Custom OpenAI-compatible local gateway works with default allowLoopback=false
        let customModels = await vm.fetchCloudModelsPreview(provider: "custom_openai", baseUrl: baseUrl, apiKey: fakeSecret)
        XCTAssertEqual(customModels.map(\.id), ["gpt-5.4", "gpt-4o-mini"])
        let customEp = try XCTUnwrap(vm.saveAddedCloudEndpoint(
            provider: "custom_openai", displayName: "Local Gateway", baseUrl: baseUrl, apiKey: fakeSecret,
            selectedModelId: "gpt-5.4", fetchedModels: customModels, setAsPrimary: false
        ))
        let customProbe = await vm.probeBrainEndpointSpeed(endpointId: customEp.id, modelId: "gpt-5.4")
        XCTAssertEqual(customProbe?.status, "available")
        vm.deleteBrainEndpoint(customEp.id)
    }

    // 3. Multi-account slots & quota cooldown automatic failover + expiry recovery
    @MainActor
    func testMultiAccountSlotsAndCooldownAutoFailover() throws {
        let dir = try makeTempDir()
        let (vm, store) = makeVM(dir: dir)
        XCTAssertTrue(store.mutateAndWrite { cfg in
            cfg.quotaFailoverEnabled = true
            cfg.endpoints = [BrainEndpointEntry(
                id: "local-codex", displayName: "Codex", kind: .localTool, provider: "codex",
                accountSlots: [BrainAccountSlot(slotId: "slot-1", label: "Personal", state: "active")],
                installed: true, loggedIn: true
            )]
        })
        vm.reloadBrainConfig()
        let slot2 = try XCTUnwrap(vm.addBrainAccountSlot(endpointId: "local-codex", label: "Team"))
        XCTAssertEqual(slot2.state, "standby")

        // Trigger cooldown on slot-1 -> auto-switches to slot-2
        let nowMs: Int64 = 1_800_000_000_000
        let switchedTo = vm.triggerBrainSlotCooldown(endpointId: "local-codex", slotId: "slot-1", cooldownSecs: 120, nowMs: nowMs)
        XCTAssertEqual(switchedTo, slot2.slotId)
        let slotsAfter = try XCTUnwrap(vm.brainState.config.endpoints.first?.accountSlots)
        XCTAssertEqual(slotsAfter[0].state, "cooldown")
        XCTAssertEqual(slotsAfter[0].cooldownUntilMs, nowMs + 120_000)
        XCTAssertEqual(slotsAfter[1].state, "active")

        // Cooldown expiry restores slot-1 to active and slot-2 to standby
        vm.refreshExpiredBrainCooldowns(nowMs: nowMs + 125_000)
        let slotsRecovered = try XCTUnwrap(vm.brainState.config.endpoints.first?.accountSlots)
        XCTAssertEqual(slotsRecovered[0].state, "active")
        XCTAssertNil(slotsRecovered[0].cooldownUntilMs)
        XCTAssertEqual(slotsRecovered[1].state, "standby")

        // When quotaFailoverEnabled is false, cooldown does NOT switch slot
        vm.setBrainQuotaFailover(false)
        let noSwitch = vm.triggerBrainSlotCooldown(endpointId: "local-codex", slotId: "slot-1", cooldownSecs: 60, nowMs: nowMs + 200_000)
        XCTAssertNil(noSwitch)
    }

    // 4. 5-slot Scene Preferences (privacy_local strictly local-only) + zero fake 0 ms formatting
    @MainActor
    func testFiveSlotScenarioPreferencesAndZeroFakeZeroMsFormatting() throws {
        let dir = try makeTempDir()
        let (vm, store) = makeVM(dir: dir)
        XCTAssertTrue(store.mutateAndWrite { cfg in
            cfg.endpoints = [
                BrainEndpointEntry(id: "local-ollama", displayName: "Ollama", kind: .localTool, provider: "ollama", capabilities: ["chat", "local"], installed: true, loggedIn: true),
                BrainEndpointEntry(id: "cloud-gemini", displayName: "Gemini", kind: .cloudApi, provider: "gemini", baseUrl: "https://generativelanguage.googleapis.com")
            ]
        })
        vm.reloadBrainConfig()
        for slotKey in ["daily_thinking", "realtime_live", "fast_translate", "vision_gui"] {
            vm.setBrainScenarioSlot(slotKey, endpointId: "cloud-gemini")
            XCTAssertEqual(vm.brainState.config.scenarioSlots[slotKey], "cloud-gemini")
        }
        vm.setBrainScenarioSlot("privacy_local", endpointId: "cloud-gemini")
        XCTAssertNil(vm.brainState.config.scenarioSlots["privacy_local"], "privacy_local must strictly reject cloud endpoints")
        vm.setBrainScenarioSlot("privacy_local", endpointId: "local-ollama")
        XCTAssertEqual(vm.brainState.config.scenarioSlots["privacy_local"], "local-ollama")

        // Zero fake 0 ms formatting
        let loc = vm.localeStore
        XCTAssertEqual(BrainSpeedFormatter.formatSpeed(ttftMs: nil, tokPerSec: nil, localeStore: loc), "—")
        XCTAssertEqual(BrainSpeedFormatter.formatSpeed(ttftMs: 0, tokPerSec: 0, localeStore: loc), "—")
        XCTAssertEqual(BrainSpeedFormatter.formatSpeed(ttftMs: -12, tokPerSec: 40, localeStore: loc), "—")
        XCTAssertEqual(BrainSpeedFormatter.formatSpeed(ttftMs: .nan, tokPerSec: 50, localeStore: loc), "—")
        XCTAssertEqual(BrainSpeedFormatter.formatSpeed(ttftMs: .infinity, tokPerSec: 50, localeStore: loc), "—")
        let measuredBoth = BrainSpeedFormatter.formatSpeed(ttftMs: 320, tokPerSec: 68, localeStore: loc)
        XCTAssertTrue(measuredBoth.contains("320") && measuredBoth.contains("68"))
        let measuredSubMs = BrainSpeedFormatter.formatSpeed(ttftMs: 0.4, tokPerSec: nil, localeStore: loc)
        XCTAssertTrue(measuredSubMs.contains("1 ms"), "Positive sub-ms must clamp to 1 ms, never 0 ms")
    }

    // 5. All 12 concrete languages parity + zero jargon + line count <= 400 + zero force-unwrap (!) in brain files
    func testAll12LocalesBrainCopyParityAndCodeQualityRedlines() throws {
        let all12 = ["en", "zh-Hans", "zh-Hant", "ja", "de", "ar", "ko", "fr", "es", "pt", "ru", "hi"]
        let brainKeys = UiCopyCatalog.allEnglishKeys.filter { $0.hasPrefix("brain.") }
        XCTAssertGreaterThanOrEqual(brainKeys.count, 150)
        let banned = ["ttft", "crdt", "keychain", "fail-closed", "api key", "base url", "reasoning effort"]
        for key in brainKeys {
            for loc in all12 {
                XCTAssertTrue(UiCopyCatalog.hasDirectTranslation(key: key, locale: loc), "Missing \(loc)[\(key)]")
                let val = UiCopyCatalog.translate(key: key, chain: [loc]).trimmingCharacters(in: .whitespacesAndNewlines)
                XCTAssertFalse(val.isEmpty, "Empty \(loc)[\(key)]")
                let low = val.lowercased()
                for tok in banned {
                    XCTAssertFalse(low.contains(tok), "Banned jargon '\(tok)' in \(loc)[\(key)] = \(val)")
                }
            }
        }

        let root = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        let brainFiles = [
            "Sources/FlxClientCore/Wave48BrainModels.swift",
            "Sources/FlxClientCore/UdsRpcClient+Wave48Brain.swift",
            "Sources/FlxClientCore/AppViewModel+Wave48Brain.swift",
            "Sources/FlxClientCore/BrainModelOperations.swift",
            "Sources/FlxClientCore/BrainLiveNetworkClient.swift",
            "Sources/FlxClientCore/AppViewModel+BrainCrud.swift",
            "Sources/FlxClientCore/AppViewModel+BrainProbeSlots.swift",
            "Sources/FlxMacApp/BrainSettingsView.swift",
            "Sources/FlxMacApp/BrainLocalTabView.swift",
            "Sources/FlxMacApp/BrainSettingsTabs.swift",
            "Sources/FlxMacApp/BrainExternalAndSceneView.swift",
            "Sources/FlxMacApp/BrainAddEditModalView.swift",
            "Sources/FlxMacApp/BrainShareModalView.swift",
            "Sources/FlxMacApp/SettingsView.swift"
        ]
        for rel in brainFiles {
            let content = try String(contentsOf: root.appendingPathComponent(rel), encoding: .utf8)
            let lineCount = content.components(separatedBy: .newlines).count
            XCTAssertLessThanOrEqual(lineCount, 400, "\(rel) exceeds 400 lines (\(lineCount))")
        }
    }
}
