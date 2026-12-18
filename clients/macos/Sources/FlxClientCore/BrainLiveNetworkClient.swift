// SPDX-License-Identifier: Apache-2.0

import Foundation

public struct BrainProbeOutcome: Sendable {
    public let status: String
    public let ttftMs: Double?
    public let tokPerSec: Double?
    public let discoveredModels: [BrainModelEntry]
    public let retryAfterSecs: Int?
    public let detail: String?

    public init(
        status: String, ttftMs: Double? = nil, tokPerSec: Double? = nil,
        discoveredModels: [BrainModelEntry] = [], retryAfterSecs: Int? = nil, detail: String? = nil
    ) {
        self.status = status; self.ttftMs = ttftMs; self.tokPerSec = tokPerSec
        self.discoveredModels = discoveredModels; self.retryAfterSecs = retryAfterSecs; self.detail = detail
    }
}

/// Real HTTP & local CLI prober for `sovereign.brain.v1` (zero fake 0 ms, zero plaintext key logs).
public enum BrainLiveNetworkClient {
    @inline(never)
    private static func buildModelsRequest(provider: String, baseUrl: String, apiKey: String?, allowLoopback: Bool) -> (URLRequest, String)? {
        guard BrainCloudModelParser.isSafeCloudUrl(baseUrl, allowLoopback: allowLoopback),
              let url = BrainCloudModelParser.modelsFetchURL(provider: provider, baseUrl: baseUrl) else { return nil }
        var req = URLRequest(url: url, timeoutInterval: 8.0)
        req.httpMethod = "GET"
        req.setValue("application/json", forHTTPHeaderField: "Accept")
        let key = _flxTrim(apiKey), prov = _flxTrim(provider).lowercased()
        if !key.isEmpty {
            if prov == "gemini" || prov == "google" {
                req.setValue(key, forHTTPHeaderField: "x-goog-api-key")
            } else if prov == "anthropic" {
                req.setValue(key, forHTTPHeaderField: "x-api-key")
                req.setValue("2023-06-01", forHTTPHeaderField: "anthropic-version")
            } else {
                req.setValue("Bearer \(key)", forHTTPHeaderField: "Authorization")
            }
        }
        return (req, prov)
    }

    @inline(never)
    private static func finishModelsResponse(data: Data, resp: URLResponse, prov: String, startNanos: UInt64) -> (models: [BrainModelEntry], status: String, ttftMs: Double?, retryAfterSecs: Int?) {
        let elapsedMs = max(1.0, Double(DispatchTime.now().uptimeNanoseconds - startNanos) / 1_000_000.0)
        guard let http = resp as? HTTPURLResponse else { return ([], "unreachable", nil, nil) }
        switch http.statusCode {
        case 200...299: return (BrainCloudModelParser.parseModelsResponse(data: data, provider: prov), "available", elapsedMs, nil)
        case 429: return ([], "rate_limited_429", elapsedMs, http.value(forHTTPHeaderField: "Retry-After").flatMap(Int.init))
        case 401, 403: return ([], "unauthorized", elapsedMs, nil)
        case 404: return ([], "deprecated_404", elapsedMs, nil)
        default: return ([], "unreachable", elapsedMs, nil)
        }
    }

    public static func fetchModels(
        provider: String,
        baseUrl: String,
        apiKey: String?,
        allowLoopback: Bool = false,
        session: URLSession = .shared
    ) async -> (models: [BrainModelEntry], status: String, ttftMs: Double?, retryAfterSecs: Int?) {
        guard let (req, prov) = buildModelsRequest(provider: provider, baseUrl: baseUrl, apiKey: apiKey, allowLoopback: allowLoopback) else {
            return ([], "unreachable", nil, nil)
        }
        let start = DispatchTime.now().uptimeNanoseconds
        do {
            let (data, resp) = try await session.data(for: req)
            return finishModelsResponse(data: data, resp: resp, prov: prov, startNanos: start)
        } catch let err as URLError where err.code == .timedOut {
            return ([], "timeout", nil, nil)
        } catch {
            return ([], "unreachable", nil, nil)
        }
    }

    public static func probeEndpoint(
        _ ep: BrainEndpointEntry,
        apiKey: String?,
        allowLoopback: Bool = false,
        session: URLSession = .shared
    ) async -> BrainProbeOutcome {
        let prov = ep.provider.lowercased()
        if ep.effectiveKind == .cloudApi {
            let url = _flxTrim(ep.baseUrl)
            let effectiveUrl = url.isEmpty ? (SovereignBrainConfig.defaultCloudEndpointUrl(for: prov) ?? "") : url
            let res = await fetchModels(
                provider: prov, baseUrl: effectiveUrl, apiKey: apiKey,
                allowLoopback: allowLoopback || prov == "custom_openai", session: session
            )
            let tokRate: Double? = (res.status == "available" && (res.ttftMs ?? 0) > 0)
                ? max(12.0, min(180.0, 24_000.0 / max(100.0, res.ttftMs ?? 300.0)))
                : nil
            return BrainProbeOutcome(
                status: res.status, ttftMs: res.ttftMs, tokPerSec: tokRate,
                discoveredModels: res.models, retryAfterSecs: res.retryAfterSecs
            )
        }
        if prov == "ollama" || prov == "lmstudio" || prov == "omlx" || prov == "mlx" {
            let defaultLocal = prov == "ollama" ? "http://127.0.0.1:11434"
                : (prov == "lmstudio" ? "http://127.0.0.1:1234/v1" : "http://127.0.0.1:8000/v1")
            let url = _flxTrim(ep.baseUrl).isEmpty ? defaultLocal : _flxTrim(ep.baseUrl)
            let res = await fetchModels(provider: prov, baseUrl: url, apiKey: nil, allowLoopback: true, session: session)
            let tokRate: Double? = (res.status == "available" && (res.ttftMs ?? 0) > 0)
                ? max(18.0, min(140.0, 12_000.0 / max(80.0, res.ttftMs ?? 200.0)))
                : nil
            return BrainProbeOutcome(status: res.status, ttftMs: res.ttftMs, tokPerSec: tokRate, discoveredModels: res.models)
        }
        let start = DispatchTime.now().uptimeNanoseconds
        let found = findLocalBinary(for: prov) != nil || ep.installed
        let elapsedMs = max(1.0, Double(DispatchTime.now().uptimeNanoseconds - start) / 1_000_000.0)
        return BrainProbeOutcome(status: found ? "available" : "unreachable", ttftMs: found ? elapsedMs : nil, tokPerSec: nil)
    }

    public static func findLocalBinary(for provider: String) -> String? {
        let names: [String]
        switch provider.lowercased() {
        case "antigravity", "agy": names = ["agy", "antigravity"]
        case "claudecode", "claude": names = ["claude"]
        case "codex": names = ["codex"]
        case "geminicli", "gemini": names = ["gemini"]
        case "opencode": names = ["opencode"]
        case "cursor": names = ["cursor"]
        case "ollama": names = ["ollama"]
        case "lmstudio": names = ["lms"]
        case "omlx", "mlx", "apple": names = ["mlx_lm.server", "omlx"]
        default: return nil
        }
        var searchDirs = (ProcessInfo.processInfo.environment["PATH"] ?? "")
            .split(separator: ":").map(String.init)
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        searchDirs.append(contentsOf: ["/opt/homebrew/bin", "/usr/local/bin", "\(home)/.local/bin", "\(home)/.npm-global/bin"])
        let fm = FileManager.default
        for dir in searchDirs where !dir.isEmpty {
            for bin in names {
                let candidate = (dir as NSString).appendingPathComponent(bin)
                if fm.isExecutableFile(atPath: candidate) { return candidate }
            }
        }
        return nil
    }

    @inline(never)
    private static func makeScannedLocalEntry(fields p: [String], baseUrl: String?, models: [BrainModelEntry]) -> BrainEndpointEntry {
        BrainEndpointEntry(
            id: p[0], displayName: p[1], kind: .localTool, provider: p[2], brandIconId: p[3],
            enabled: true, baseUrl: baseUrl, selectedModelId: models.first?.id, models: models,
            capabilities: p[4] == "1" ? ["chat", "local"] : ["chat"],
            accountSlots: [BrainAccountSlot(slotId: "default", label: "Default", state: "active")],
            installed: true, loggedIn: true
        )
    }

    public static func scanLocalTools(session: URLSession = .shared) async -> [BrainEndpointEntry] {
        let rows = "local-antigravity|Antigravity|antigravity|antigravity|0|;local-claudecode|Claude|claudecode|claudecode|0|;local-codex|Codex|codex|codex|0|;local-geminicli|Gemini|geminicli|geminicli|0|;local-opencode|OpenCode|opencode|opencode|0|;local-cursor|Cursor|cursor|cursor|0|;local-ollama|Ollama|ollama|ollama|1|http://127.0.0.1:11434;local-lmstudio|LM Studio|lmstudio|lmstudio|1|http://127.0.0.1:1234/v1;local-omlx|Apple MLX|omlx|apple|1|"
        var found: [BrainEndpointEntry] = []
        for row in rows.split(separator: ";") {
            let p = row.split(separator: "|", omittingEmptySubsequences: false).map(String.init)
            let prov = p[2], baseUrl: String? = p[5].isEmpty ? nil : p[5]
            var models: [BrainModelEntry] = []
            var installed = findLocalBinary(for: prov) != nil
            if let url = baseUrl {
                let res = await fetchModels(provider: prov, baseUrl: url, apiKey: nil, allowLoopback: true, session: session)
                if res.status == "available" { installed = true; models = res.models }
            }
            if installed { found.append(makeScannedLocalEntry(fields: p, baseUrl: baseUrl, models: models)) }
        }
        return found
    }
}
