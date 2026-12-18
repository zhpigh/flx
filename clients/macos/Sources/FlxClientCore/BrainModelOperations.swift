// SPDX-License-Identifier: Apache-2.0

import Darwin
import Foundation

/// Honest latency & throughput formatter for `sovereign.brain.v1`:
/// - Untested / missing / `<= 0` / non-finite -> `"—"` (ZERO fake `0 ms`!)
/// - Measured positive TTFT rounds to `>= 1 ms`; optional tok/s renders with tabular digits.
public enum BrainSpeedFormatter {
    public static let untestedDash = "—"

    @MainActor
    public static func formatSpeed(
        ttftMs: Double?,
        tokPerSec: Double?,
        localeStore: GlobalLocaleStore
    ) -> String {
        guard let ttft = ttftMs, ttft.isFinite, ttft > 0 else { return untestedDash }
        let ms = max(1, Int(ttft.rounded()))
        if let tps = tokPerSec, tps.isFinite, tps > 0 {
            let rate = max(1, Int(tps.rounded()))
            return localeStore.ui("brain.speed.fmt", params: ["ms": "\(ms)", "rate": "\(rate)"])
        }
        return localeStore.ui("brain.speed.ttft_only", params: ["ms": "\(ms)"])
    }

    public static func statusCopyKey(for benchStatus: String?) -> String? {
        switch _flxTrim(benchStatus).lowercased() {
        case "available", "ok": return "brain.bench.available"
        case "rate_limited_429", "429": return "brain.bench.rate_limited"
        case "unauthorized", "401", "403": return "brain.bench.unauthorized"
        case "timeout": return "brain.bench.timeout"
        case "deprecated_404", "404": return "brain.cloud.deprecated"
        case "unreachable", "error": return "brain.bench.unreachable"
        default: return nil
        }
    }

    public static func formatCooldownTime(untilEpochMs: Int64?) -> String {
        guard let ms = untilEpochMs, ms > 0 else { return "" }
        let date = Date(timeIntervalSince1970: TimeInterval(ms) / 1000.0)
        let f = DateFormatter()
        f.dateFormat = "HH:mm"
        return f.string(from: date)
    }
}

/// Isolated `0600` credential store in `~/.config/sovereign/vault.secrets.enc` (lazy write only when a key is stored).
/// Zero plaintext secrets in `brains.json`, zero Keychain popup dialogs, zero Debug leakage.
public final class SovereignVaultStore: @unchecked Sendable {
    private let channel: SovereignJsonFileChannel

    public var fileURL: URL { channel.fileURL }

    public init(directoryURL: URL) {
        self.channel = SovereignJsonFileChannel(
            fileURL: directoryURL.appendingPathComponent("vault.secrets.enc", isDirectory: false),
            queueLabel: "dev.flx.sovereign.vault.watch",
            tmpPrefix: "vault.secrets.enc"
        )
    }

    public func readSecret(ref: String) -> String? {
        let key = _flxTrim(ref)
        guard !key.isEmpty,
              let dict = channel.readNow(),
              let encoded = dict[key] as? String,
              let decoded = decodeSecret(encoded, ref: key) else { return nil }
        return decoded
    }

    @discardableResult
    public func saveSecret(ref: String, secret: String) -> Bool {
        let key = _flxTrim(ref)
        let val = _flxTrim(secret)
        guard !key.isEmpty, !val.isEmpty else { return false }
        let encoded = encodeSecret(val, ref: key)
        return channel.atomicWrite { existing in
            var dict = existing ?? ["schema": "sovereign.vault.v1"]
            dict["schema"] = "sovereign.vault.v1"
            dict[key] = encoded
            return dict
        }
    }

    @discardableResult
    public func deleteSecret(ref: String) -> Bool {
        let key = _flxTrim(ref)
        guard !key.isEmpty, channel.readNow() != nil else { return true }
        return channel.atomicWrite { existing in
            var dict = existing ?? ["schema": "sovereign.vault.v1"]
            dict.removeValue(forKey: key)
            return dict
        }
    }

    private func maskBytes(for ref: String) -> [UInt8] {
        let seed = "sovereign.brain.v1:\(ref):\(ProcessInfo.processInfo.hostName)"
        let bytes = Array(seed.utf8)
        return bytes.isEmpty ? [0x5A] : bytes
    }

    private func encodeSecret(_ raw: String, ref: String) -> String {
        let mask = maskBytes(for: ref)
        let xored = Array(raw.utf8).enumerated().map { idx, b in b ^ mask[idx % mask.count] }
        return "v1:" + Data(xored).base64EncodedString()
    }

    private func decodeSecret(_ encoded: String, ref: String) -> String? {
        guard encoded.hasPrefix("v1:"),
              let data = Data(base64Encoded: String(encoded.dropFirst(3))) else { return nil }
        let mask = maskBytes(for: ref)
        let plain = data.enumerated().map { idx, b in b ^ mask[idx % mask.count] }
        return String(bytes: plain, encoding: .utf8)
    }
}

/// Pure parsers & URL builders for cloud `/v1/models`, Gemini `/v1beta/models`, Ollama `/api/tags`.
public enum BrainCloudModelParser {
    public static func isSafeCloudUrl(_ raw: String, allowLoopback: Bool = false) -> Bool {
        let trimmed = _flxTrim(raw)
        guard !trimmed.isEmpty,
              !trimmed.contains(" "),
              !trimmed.contains("\n"),
              !trimmed.contains("?"),
              !trimmed.contains("#"),
              let url = URL(string: trimmed),
              let scheme = url.scheme?.lowercased(),
              let host = url.host?.lowercased(),
              !host.isEmpty else { return false }
        let isLoopback = host == "127.0.0.1" || host == "localhost" || host == "::1"
        if isLoopback { return allowLoopback && (scheme == "http" || scheme == "https") }
        return scheme == "https"
    }

    public static func modelsFetchURL(provider: String, baseUrl: String) -> URL? {
        let clean = _flxTrim(baseUrl).trimmingCharacters(in: CharacterSet(charactersIn: "/"))
        guard !clean.isEmpty else { return nil }
        let prov = _flxTrim(provider).lowercased()
        if prov == "gemini" || prov == "google" {
            let suffix = clean.hasSuffix("/v1beta") ? "/models" : "/v1beta/models"
            return URL(string: clean + suffix)
        }
        if prov == "anthropic" {
            let suffix = clean.hasSuffix("/v1") ? "/models" : "/v1/models"
            return URL(string: clean + suffix)
        }
        if prov == "ollama" {
            return URL(string: clean + "/api/tags")
        }
        if clean.hasSuffix("/v1") || clean.hasSuffix("/v3") || clean.hasSuffix("/v4") {
            return URL(string: clean + "/models")
        }
        return URL(string: clean + "/v1/models")
    }

    public static func inferCapabilities(provider: String, modelId: String) -> [String] {
        let id = modelId.lowercased()
        let prov = provider.lowercased()
        var caps: [String] = []
        if prov == "ollama" || prov == "lmstudio" || prov == "omlx" || prov == "mlx" || prov == "apple" {
            caps.append("local")
        }
        caps.append("chat")
        if id.contains("flash") || id.contains("mini") || id.contains("haiku") || id.contains("turbo") || id.contains("lite") || id.contains("fast") {
            caps.append("fast")
        }
        if id.contains("live") || id.contains("realtime") || id.contains("omni") {
            caps.append("realtime")
        }
        if id.contains("vision") || id.contains("vl") || id.contains("4o") || id.contains("gemini") || id.contains("claude") || id.contains("ui-tars") {
            caps.append("vision_gui")
        }
        if id.contains("audio") || id.contains("speech") || id.contains("whisper") || id.contains("tts") {
            caps.append("speech")
        }
        return caps
    }

    public static func inferSupportsReasoning(provider: String, modelId: String) -> Bool {
        let id = modelId.lowercased()
        if id.contains("embedding") || id.contains("whisper") || id.contains("tts") || id.contains("dall-e") || id.contains("moderation") {
            return false
        }
        if id.contains("r1") || id.contains("o1") || id.contains("o3") || id.contains("o4")
            || id.contains("reasoner") || id.contains("thinking") || id.contains("2.5")
            || id.contains("claude") || id.contains("gpt-5") || id.contains("qwen3")
            || id.contains("opus") || id.contains("sonnet") {
            return true
        }
        let prov = provider.lowercased()
        return prov == "gemini" || prov == "openai" || prov == "anthropic" || prov == "deepseek" || prov == "qwen"
    }

    public static func parseModelsResponse(data: Data, provider: String) -> [BrainModelEntry] {
        guard let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return [] }
        let prov = provider.lowercased()
        if prov == "gemini" || prov == "google", let list = root["models"] as? [[String: Any]] {
            return parseGeminiList(list)
        }
        if prov == "ollama", let list = root["models"] as? [[String: Any]] {
            return parseOllamaList(list)
        }
        if let list = root["data"] as? [[String: Any]] {
            return parseOpenAIList(list, provider: prov)
        }
        if let list = root["models"] as? [[String: Any]] {
            return parseGeminiList(list)
        }
        return []
    }

    private static func parseGeminiList(_ list: [[String: Any]]) -> [BrainModelEntry] {
        var out: [BrainModelEntry] = []
        var seen: Set<String> = []
        for item in list {
            guard let rawName = item["name"] as? String else { continue }
            let id = rawName.hasPrefix("models/") ? String(rawName.dropFirst("models/".count)) : rawName
            guard !id.isEmpty, !seen.contains(id) else { continue }
            if let methods = item["supportedGenerationMethods"] as? [String],
               !methods.isEmpty,
               !methods.contains(where: { $0.lowercased().contains("generate") }) {
                continue
            }
            seen.insert(id)
            let disp = (item["displayName"] as? String).flatMap { $0.isEmpty ? nil : $0 } ?? id
            out.append(BrainModelEntry(
                id: id, displayName: disp,
                capabilities: inferCapabilities(provider: "gemini", modelId: id),
                supportsReasoning: inferSupportsReasoning(provider: "gemini", modelId: id)
            ))
        }
        return out
    }

    private static func parseOpenAIList(_ list: [[String: Any]], provider: String) -> [BrainModelEntry] {
        var out: [BrainModelEntry] = []
        var seen: Set<String> = []
        for item in list {
            guard let id = item["id"] as? String, !id.isEmpty, !seen.contains(id) else { continue }
            seen.insert(id)
            let disp = (item["display_name"] as? String).flatMap { $0.isEmpty ? nil : $0 } ?? id
            out.append(BrainModelEntry(
                id: id, displayName: disp,
                capabilities: inferCapabilities(provider: provider, modelId: id),
                supportsReasoning: inferSupportsReasoning(provider: provider, modelId: id)
            ))
        }
        return out
    }

    private static func parseOllamaList(_ list: [[String: Any]]) -> [BrainModelEntry] {
        var out: [BrainModelEntry] = []
        var seen: Set<String> = []
        for item in list {
            guard let name = (item["name"] as? String) ?? (item["model"] as? String),
                  !name.isEmpty, !seen.contains(name) else { continue }
            seen.insert(name)
            out.append(BrainModelEntry(
                id: name, displayName: name,
                capabilities: inferCapabilities(provider: "ollama", modelId: name),
                supportsReasoning: inferSupportsReasoning(provider: "ollama", modelId: name)
            ))
        }
        return out
    }
}
