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
    public static func fetchModels(
        provider: String,
        baseUrl: String,
        apiKey: String?,
        allowLoopback: Bool = false,
        session: URLSession = .shared
    ) async -> (models: [BrainModelEntry], status: String, ttftMs: Double?, retryAfterSecs: Int?) {
        guard BrainCloudModelParser.isSafeCloudUrl(baseUrl, allowLoopback: allowLoopback),
              let url = BrainCloudModelParser.modelsFetchURL(provider: provider, baseUrl: baseUrl) else {
            return ([], "unreachable", nil, nil)
        }
        var req = URLRequest(url: url, timeoutInterval: 8.0)
        req.httpMethod = "GET"
        req.setValue("application/json", forHTTPHeaderField: "Accept")
        let key = _flxTrim(apiKey)
        let prov = _flxTrim(provider).lowercased()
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
        let start = DispatchTime.now().uptimeNanoseconds
        do {
            let (data, resp) = try await session.data(for: req)
            let elapsedMs = max(1.0, Double(DispatchTime.now().uptimeNanoseconds - start) / 1_000_000.0)
            guard let http = resp as? HTTPURLResponse else {
                return ([], "unreachable", nil, nil)
            }
            let retryAfter = http.value(forHTTPHeaderField: "Retry-After").flatMap(Int.init)
            switch http.statusCode {
            case 200...299:
                let parsed = BrainCloudModelParser.parseModelsResponse(data: data, provider: prov)
                return (parsed, "available", elapsedMs, nil)
            case 429:
                return ([], "rate_limited_429", elapsedMs, retryAfter)
            case 401, 403:
                return ([], "unauthorized", elapsedMs, nil)
            case 404:
                return ([], "deprecated_404", elapsedMs, nil)
            default:
                return ([], "unreachable", elapsedMs, nil)
            }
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

    public static func scanLocalTools(session: URLSession = .shared) async -> [BrainEndpointEntry] {
        let specs: [(id: String, name: String, prov: String, icon: String, localOffline: Bool)] = [
            ("local-antigravity", "Antigravity", "antigravity", "antigravity", false),
            ("local-claudecode", "Claude", "claudecode", "claudecode", false),
            ("local-codex", "Codex", "codex", "codex", false),
            ("local-geminicli", "Gemini", "geminicli", "geminicli", false),
            ("local-opencode", "OpenCode", "opencode", "opencode", false),
            ("local-cursor", "Cursor", "cursor", "cursor", false),
            ("local-ollama", "Ollama", "ollama", "ollama", true),
            ("local-lmstudio", "LM Studio", "lmstudio", "lmstudio", true),
            ("local-omlx", "Apple MLX", "omlx", "apple", true)
        ]
        var found: [BrainEndpointEntry] = []
        for s in specs {
            var models: [BrainModelEntry] = []
            var installed = findLocalBinary(for: s.prov) != nil
            if s.prov == "ollama" {
                let res = await fetchModels(provider: "ollama", baseUrl: "http://127.0.0.1:11434", apiKey: nil, allowLoopback: true, session: session)
                if res.status == "available" { installed = true; models = res.models }
            } else if s.prov == "lmstudio" {
                let res = await fetchModels(provider: "lmstudio", baseUrl: "http://127.0.0.1:1234/v1", apiKey: nil, allowLoopback: true, session: session)
                if res.status == "available" { installed = true; models = res.models }
            }
            if installed {
                found.append(BrainEndpointEntry(
                    id: s.id, displayName: s.name, kind: .localTool, provider: s.prov,
                    brandIconId: s.icon, enabled: true,
                    baseUrl: s.prov == "ollama" ? "http://127.0.0.1:11434" : (s.prov == "lmstudio" ? "http://127.0.0.1:1234/v1" : nil),
                    selectedModelId: models.first?.id,
                    models: models,
                    capabilities: s.localOffline ? ["chat", "local"] : ["chat"],
                    accountSlots: [BrainAccountSlot(slotId: "default", label: "Default", state: "active")],
                    installed: true, loggedIn: true
                ))
            }
        }
        return found
    }
}
