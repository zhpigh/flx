// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Parsed dynamic language pack loaded from disk cache or remote mirror (`design/i18n/packs/<lang>.json`).
public struct DynamicI18nPack: Sendable {
    public let code: String
    public let dir: TextDirection
    public let systemLabel: String
    public let v1: [String: String]
    public let ui: [String: String]
}

/// On-demand dynamic language pack loader & disk cache for the 27 non-built-in languages.
/// Built-in compiled languages are strictly `zh-CN` (`zh-Hans`) and `en`.
/// Lookup order: (1) in-memory cache -> (2) local disk cache (`~/.config/flx/i18n/<lang>.json`)
/// -> (3) async non-blocking remote fetch (primary GitHub Raw -> jsDelivr mirror).
/// Any network, timeout, or parse failure is 100% silent (zero errors/toasts); callers fall back to built-in `en`.
public final class DynamicI18nPackStore: @unchecked Sendable {
    public static let shared = DynamicI18nPackStore()
    public static let builtinCodes: Set<String> = ["zh-CN", "en"]
    public static let defaultRemoteBaseURLs: [String] = [
        "https://raw.githubusercontent.com/zhpigh/flx/master/design/i18n/packs",
        "https://cdn.jsdelivr.net/gh/zhpigh/flx@master/design/i18n/packs"
    ]

    private let lock = NSLock()
    private var memoryPacks: [String: DynamicI18nPack] = [:]
    private let explicitCacheDir: URL?
    private let explicitBaseURLs: [String]?
    private let requestTimeoutSeconds: TimeInterval

    public init(
        cacheDirectory: URL? = nil,
        baseURLs: [String]? = nil,
        requestTimeoutSeconds: TimeInterval = 8.0
    ) {
        self.explicitCacheDir = cacheDirectory
        self.explicitBaseURLs = baseURLs
        self.requestTimeoutSeconds = requestTimeoutSeconds
    }

    public static func isBuiltin(_ code: String) -> Bool {
        builtinCodes.contains(SovereignLanguages.normalizeConcreteCode(code))
    }

    public func resolvedCacheDirectory() -> URL {
        if let explicitCacheDir { return explicitCacheDir }
        if let env = ProcessInfo.processInfo.environment["FLX_I18N_CACHE_DIR"], !env.isEmpty {
            return URL(fileURLWithPath: env, isDirectory: true)
        }
        return FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent(".config/flx/i18n", isDirectory: true)
    }

    public func resolvedBaseURLs() -> [String] {
        if let explicitBaseURLs { return explicitBaseURLs }
        if let env = ProcessInfo.processInfo.environment["FLX_I18N_PACK_BASE_URL"], !env.isEmpty {
            return env.split(separator: ",").map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }.filter { !$0.isEmpty }
        }
        return Self.defaultRemoteBaseURLs
    }

    public func cachedFileURL(for code: String) -> URL {
        let canon = SovereignLanguages.normalizeConcreteCode(code)
        return resolvedCacheDirectory().appendingPathComponent("\(canon).json")
    }

    public func isLoaded(_ code: String) -> Bool {
        let canon = SovereignLanguages.normalizeConcreteCode(code)
        if Self.builtinCodes.contains(canon) { return true }
        return lock.withLock { memoryPacks[canon] != nil }
    }

    public func clearMemoryCache() {
        lock.withLock { memoryPacks.removeAll() }
    }

    public func registerInMemory(_ pack: DynamicI18nPack) {
        let canon = SovereignLanguages.normalizeConcreteCode(pack.code)
        lock.withLock { memoryPacks[canon] = pack }
    }

    /// Synchronously loads a cached pack from disk (`< 2ms`) if present and valid.
    @discardableResult
    public func loadFromDiskCacheIfPresent(code: String) -> Bool {
        let canon = SovereignLanguages.normalizeConcreteCode(code)
        if Self.builtinCodes.contains(canon) { return true }
        if lock.withLock({ memoryPacks[canon] != nil }) { return true }
        let fileURL = cachedFileURL(for: canon)
        guard let data = try? Data(contentsOf: fileURL),
              let pack = Self.parsePackData(data, expectedCode: canon) else {
            return false
        }
        lock.withLock { memoryPacks[canon] = pack }
        return true
    }

    public func v1Value(code: String, zh: String) -> String? {
        let canon = SovereignLanguages.normalizeConcreteCode(code)
        guard !Self.builtinCodes.contains(canon) else { return nil }
        if let hit = lock.withLock({ memoryPacks[canon]?.v1[zh] }), !hit.isEmpty { return hit }
        if loadFromDiskCacheIfPresent(code: canon),
           let hit = lock.withLock({ memoryPacks[canon]?.v1[zh] }), !hit.isEmpty {
            return hit
        }
        return nil
    }

    public func uiValue(code: String, key: String) -> String? {
        let canon = SovereignLanguages.normalizeConcreteCode(code)
        guard !Self.builtinCodes.contains(canon) else { return nil }
        if let hit = lock.withLock({ memoryPacks[canon]?.ui[key] }), !hit.isEmpty { return hit }
        if loadFromDiskCacheIfPresent(code: canon),
           let hit = lock.withLock({ memoryPacks[canon]?.ui[key] }), !hit.isEmpty {
            return hit
        }
        return nil
    }

    public func systemLabel(code: String) -> String? {
        let canon = SovereignLanguages.normalizeConcreteCode(code)
        guard !Self.builtinCodes.contains(canon) else { return nil }
        if let hit = lock.withLock({ memoryPacks[canon]?.systemLabel }), !hit.isEmpty { return hit }
        if loadFromDiskCacheIfPresent(code: canon),
           let hit = lock.withLock({ memoryPacks[canon]?.systemLabel }), !hit.isEmpty {
            return hit
        }
        return nil
    }

    /// Non-blocking async pack download with atomic disk caching. Never throws; returns `false` silently on any error.
    @discardableResult
    public func fetchPack(code: String) async -> Bool {
        let canon = SovereignLanguages.normalizeConcreteCode(code)
        if Self.builtinCodes.contains(canon) { return true }
        if loadFromDiskCacheIfPresent(code: canon) { return true }

        let bases = resolvedBaseURLs()
        let config = URLSessionConfiguration.ephemeral
        config.timeoutIntervalForRequest = requestTimeoutSeconds
        config.timeoutIntervalForResource = requestTimeoutSeconds
        config.requestCachePolicy = .reloadIgnoringLocalCacheData
        let session = URLSession(configuration: config)
        defer { session.invalidateAndCancel() }

        for rawBase in bases {
            if Task.isCancelled { return false }
            let trimmed = rawBase.hasSuffix("/") ? String(rawBase.dropLast()) : rawBase
            guard let url = URL(string: "\(trimmed)/\(canon).json") else { continue }
            guard let data = await Self.fetchRawData(url: url, session: session),
                  let pack = Self.parsePackData(data, expectedCode: canon) else {
                continue
            }
            persistAtomically(data: data, for: canon)
            lock.withLock { memoryPacks[canon] = pack }
            return true
        }
        return false
    }

    private func persistAtomically(data: Data, for canon: String) {
        let dir = resolvedCacheDirectory()
        let fm = FileManager.default
        try? fm.createDirectory(at: dir, withIntermediateDirectories: true)
        let target = dir.appendingPathComponent("\(canon).json")
        try? data.write(to: target, options: .atomic)
    }

    private static func fetchRawData(url: URL, session: URLSession) async -> Data? {
        if url.isFileURL {
            return await Task.detached(priority: .utility) {
                try? Data(contentsOf: url)
            }.value
        }
        do {
            let (data, response) = try await session.data(from: url)
            if let http = response as? HTTPURLResponse, !(200...299).contains(http.statusCode) {
                return nil
            }
            return data
        } catch {
            return nil
        }
    }

    public static func parsePackData(_ data: Data, expectedCode: String) -> DynamicI18nPack? {
        guard data.count > 16, data.count <= 2 * 1024 * 1024,
              let root = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any],
              let code = root["code"] as? String,
              SovereignLanguages.normalizeConcreteCode(code) == expectedCode,
              let v1Raw = root["v1"] as? [String: String], !v1Raw.isEmpty else {
            return nil
        }
        let uiRaw = (root["ui"] as? [String: String]) ?? [:]
        let dirStr = (root["dir"] as? String) ?? "ltr"
        let sysLabel = (root["system_label"] as? String) ?? "System"
        return DynamicI18nPack(
            code: expectedCode,
            dir: dirStr == "rtl" ? .rtl : .ltr,
            systemLabel: sysLabel,
            v1: v1Raw,
            ui: uiRaw
        )
    }

    #if !FLX_LEAN_RELEASE
    /// Discovers repo `design/i18n/packs` strictly for debug/XCTest static parity audits (never compiled into release).
    public static func discoverRepoPacksDirectory() -> URL? {
        let fm = FileManager.default
        var cursor = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
        for _ in 0..<8 {
            let cand = cursor.appendingPathComponent("design/i18n/packs", isDirectory: true)
            if fm.fileExists(atPath: cand.appendingPathComponent("manifest.json").path) {
                return cand
            }
            let parent = cursor.deletingLastPathComponent()
            if parent.path == cursor.path { break }
            cursor = parent
        }
        return nil
    }

    public static func loadRepoPackForAudit(code: String) -> DynamicI18nPack? {
        let canon = SovereignLanguages.normalizeConcreteCode(code)
        guard !builtinCodes.contains(canon),
              let dir = discoverRepoPacksDirectory(),
              let data = try? Data(contentsOf: dir.appendingPathComponent("\(canon).json")) else {
            return nil
        }
        return parsePackData(data, expectedCode: canon)
    }
    #endif
}
