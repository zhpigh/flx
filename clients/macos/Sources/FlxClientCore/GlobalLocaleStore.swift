// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Metadata for one entry in `locales/manifest.json` (200 global languages).
public struct GlobalLocaleEntry: FlxDecodeOnlyModel, Equatable, Sendable, Identifiable {
    public let code: String
    public let endonym: String
    public let englishName: String
    public let dir: TextDirection
    public let fallback: [String]
    public let tier: String
    public let packFile: String?

    public var id: String { code }

    #if !FLX_LEAN_RELEASE
    enum CodingKeys: String, CodingKey {
        case code, endonym, englishName = "english_name", dir, fallback, tier, packFile = "pack_file"
    }
    #endif
}

extension GlobalLocaleEntry {
    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        code = try c.req("code"); endonym = try c.req("endonym"); englishName = try c.req("english_name")
        dir = try c.req("dir"); fallback = try c.req("fallback"); tier = try c.req("tier")
        packFile = try c.opt("pack_file")
    }
}

/// Root schema of `locales/manifest.json`.
public struct LocaleManifest: FlxDecodeOnlyModel, Equatable, Sendable {
    public let schemaVersion: Int
    public let defaultLocale: String
    public let sourcePack: String
    public let locales: [GlobalLocaleEntry]

    #if !FLX_LEAN_RELEASE
    enum CodingKeys: String, CodingKey {
        case schemaVersion = "schema_version", defaultLocale = "default_locale", sourcePack = "source_pack", locales
    }
    #endif
}

extension LocaleManifest {
    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        schemaVersion = try c.req("schema_version"); defaultLocale = try c.req("default_locale")
        sourcePack = try c.req("source_pack"); locales = try c.req("locales")
    }
}

/// Manages the 200-locale manifest, on-demand loading of all 26 Tier-1/2 JSON packs,
/// explicit BCP-47 fallback chains, RTL detection, and `{var}` named interpolation.
@MainActor
public final class GlobalLocaleStore: ObservableObject {
    public static let storageKey = "flx.localePreference"
    private static let bundledPackCodes: Set<String> = [
        "ar", "bn", "de", "en", "es", "fa", "fr", "he", "hi", "id", "it", "ja", "ko",
        "ms", "nl", "pl", "pt-BR", "ru", "sv", "th", "tr", "uk", "ur", "vi", "zh-Hans", "zh-Hant"
    ]

    @Published public private(set) var preference: String
    @Published public private(set) var systemDetectedLocale: String
    @Published public private(set) var entries: [GlobalLocaleEntry] = []
    @Published public private(set) var loadedPacks: [String: [String: String]] = [:]

    private let explicitLocalesDir: URL?
    private var resolvedLocalesDir: URL?
    private var didDiscoverLocalesDir: Bool = false
    private let defaults: UserDefaults
    private var entryIndex: [String: GlobalLocaleEntry] = [:]
    private var packedManifest: LocaleManifest?
    private var packedTables: [String: [String: String]]?
    private var archiveLoaded: Bool = false
    private var prewarmTask: Task<Void, Never>?

    public init(
        localesDirectory: URL? = nil,
        defaults: UserDefaults = .standard,
        preferredLanguages: [String]? = nil,
        deferArchiveLoad: Bool = false
    ) {
        self.defaults = defaults
        self.explicitLocalesDir = localesDirectory
        self.systemDetectedLocale = BCP47Resolver.detectSystemLocale(
            preferredLanguages: preferredLanguages ?? Locale.preferredLanguages
        )

        if let saved = defaults.string(forKey: Self.storageKey),
           !saved.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            self.preference = saved.lowercased() == "system"
                ? "system"
                : (BCP47Resolver.canonicalize(saved) ?? "system")
        } else {
            self.preference = "system"
        }

        if deferArchiveLoad {
            self.entries = Self.minimalFallbackEntries()
            rebuildIndex()
        } else {
            ensureFullArchiveLoaded()
        }
    }

    deinit { prewarmTask?.cancel() }

    private func currentLocalesDir() -> URL? {
        if !didDiscoverLocalesDir {
            didDiscoverLocalesDir = true
            resolvedLocalesDir = explicitLocalesDir ?? Self.discoverLocalesDirectory()
        }
        return resolvedLocalesDir
    }

    public func ensureFullArchiveLoaded() {
        prewarmTask?.cancel()
        prewarmTask = nil
        guard !archiveLoaded else { return }
        archiveLoaded = true
        loadManifest()
        _ = loadPackIfAvailable(code: "en")
        _ = ensureActivePacksLoaded()
    }

    public func prewarmArchiveInBackground() {
        guard !archiveLoaded, prewarmTask == nil else { return }
        let startDir = didDiscoverLocalesDir ? resolvedLocalesDir : explicitLocalesDir
        prewarmTask = Task { @MainActor [weak self] in
            let loaded = await Task.detached(priority: .utility) {
                Self.loadDirectoryAndArchiveOffMain(explicitDir: startDir)
            }.value
            guard let self else { return }
            self.prewarmTask = nil
            guard !self.archiveLoaded, !Task.isCancelled else { return }
            self.didDiscoverLocalesDir = true
            self.resolvedLocalesDir = loaded.dir
            self.archiveLoaded = true
            if let manifest = loaded.manifest {
                self.packedManifest = loaded.tables != nil ? manifest : nil
                self.packedTables = loaded.tables
                self.entries = manifest.locales
                self.rebuildIndex()
            }
            _ = self.loadPackIfAvailable(code: "en")
            _ = self.ensureActivePacksLoaded()
        }
    }

    public var requestedLocale: String {
        (preference.lowercased() == "system" || preference.isEmpty) ? systemDetectedLocale : (BCP47Resolver.canonicalize(preference) ?? "en")
    }

    public var activeLocale: String {
        for tag in fallbackChain(for: requestedLocale) {
            if loadedPacks[tag] != nil || (archiveLoaded && loadPackIfAvailable(code: tag)) { return tag }
            if !archiveLoaded && Self.bundledPackCodes.contains(tag) { return tag }
        }
        return "en"
    }

    public var direction: TextDirection { direction(for: requestedLocale) }

    public func setPreference(_ raw: String) {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        let normalized: String
        if trimmed.isEmpty || trimmed.lowercased() == "system" { normalized = "system" }
        else if let canon = BCP47Resolver.canonicalize(trimmed) { normalized = canon }
        else { return }
        guard preference != normalized else { return }
        preference = normalized
        defaults.set(normalized, forKey: Self.storageKey)
        if !archiveLoaded { ensureFullArchiveLoaded() } else { _ = ensureActivePacksLoaded() }
    }

    public func entry(for tag: String) -> GlobalLocaleEntry? {
        guard let canon = BCP47Resolver.canonicalize(tag) else { return nil }
        if let exact = entryIndex[canon.lowercased()] { return exact }
        let primary = String(canon.split(separator: "-").first ?? "")
        return entryIndex[primary.lowercased()]
    }

    public var detectedSystemEndonym: String { entry(for: systemDetectedLocale)?.endonym ?? systemDetectedLocale }

    public func searchLocales(query: String) -> [GlobalLocaleEntry] {
        ensureFullArchiveLoaded()
        let needle = query.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        if needle.isEmpty { return entries }
        return entries.filter {
            $0.endonym.lowercased().contains(needle)
                || $0.englishName.lowercased().contains(needle)
                || $0.code.lowercased().contains(needle)
        }
    }

    public func fallbackChain(for tag: String) -> [String] {
        let manifestEntry = BCP47Resolver.canonicalize(tag).flatMap { entryIndex[$0.lowercased()] }
        return BCP47Resolver.fallbackChain(for: tag, manifestEntry: manifestEntry)
    }

    public func direction(for tag: String) -> TextDirection {
        BCP47Resolver.direction(for: tag, manifestEntry: entry(for: tag))
    }

    public func translate(
        key: String,
        params: [String: String] = [:],
        locale overrideLocale: String? = nil
    ) -> String {
        ensureFullArchiveLoaded()
        let target = overrideLocale ?? requestedLocale
        let chain = fallbackChain(for: target)
        for tag in chain {
            if loadPackIfAvailable(code: tag), let template = loadedPacks[tag]?[key] {
                return BCP47Resolver.interpolate(template, params: params)
            }
        }
        if let enTemplate = loadedPacks["en"]?[key] {
            return BCP47Resolver.interpolate(enTemplate, params: params)
        }
        return UiCopyCatalog.translate(key: key, chain: chain, params: params)
    }

    public func renderEnvelopeMessage(_ envelope: ResponseEnvelope) -> String {
        if envelope.activeLocale.lowercased() == activeLocale.lowercased()
            && !envelope.message.isEmpty {
            return envelope.message
        }
        let resolved = translate(key: envelope.messageKey, params: envelope.params)
        if resolved != envelope.messageKey {
            return resolved
        }
        if !envelope.message.isEmpty {
            return envelope.message
        }
        return ui("err.internal")
    }

    public func ui(_ key: String, params: [String: String] = [:]) -> String {
        UiCopyCatalog.translate(key: key, chain: fallbackChain(for: requestedLocale), params: params)
    }

    @discardableResult
    public func loadAllBundledPacks() -> [String] {
        ensureFullArchiveLoaded()
        var loaded: [String] = []
        for entry in entries where entry.packFile != nil {
            if loadPackIfAvailable(code: entry.code) {
                loaded.append(entry.code)
            }
        }
        return loaded.sorted()
    }

    public func registerPack(code: String, dictionary: [String: String]) {
        guard let canon = BCP47Resolver.canonicalize(code) else { return }
        loadedPacks[canon] = dictionary
    }

    @discardableResult
    public func loadPackIfAvailable(code: String) -> Bool {
        if loadedPacks[code] != nil { return true }
        if let packed = packedTables?[code] {
            loadedPacks[code] = packed
            return true
        }
        guard let dir = currentLocalesDir() else { return false }
        let fileURL = dir.appendingPathComponent("\(code).json")
        guard let data = try? Data(contentsOf: fileURL),
              let dict = try? JSONDecoder().decode([String: String].self, from: data) else {
            return false
        }
        loadedPacks[code] = dict
        return true
    }

    public nonisolated static func interpolate(_ template: String, params: [String: String]) -> String {
        BCP47Resolver.interpolate(template, params: params)
    }

    private func ensureActivePacksLoaded() -> Bool {
        var foundAny = false
        for tag in fallbackChain(for: requestedLocale) {
            if loadPackIfAvailable(code: tag) { foundAny = true }
        }
        return foundAny
    }

    private func loadManifest() {
        let loaded = Self.loadDirectoryAndArchiveOffMain(explicitDir: currentLocalesDir())
        if let manifest = loaded.manifest {
            packedManifest = loaded.tables != nil ? manifest : nil
            packedTables = loaded.tables
            entries = manifest.locales
            rebuildIndex()
            return
        }
        entries = Self.minimalFallbackEntries()
        rebuildIndex()
    }

    private nonisolated static func loadDirectoryAndArchiveOffMain(
        explicitDir: URL?
    ) -> (dir: URL?, manifest: LocaleManifest?, tables: [String: [String: String]]?) {
        guard let dir = explicitDir ?? discoverLocalesDirectory() else { return (nil, nil, nil) }
        let manifestURL = dir.appendingPathComponent("manifest.json")
        if let data = try? Data(contentsOf: manifestURL),
           let manifest = try? JSONDecoder().decode(LocaleManifest.self, from: data) {
            return (dir, manifest, nil)
        }
        if let (manifest, tables) = decodeArchiveOffMain(dir: dir) {
            return (dir, manifest, tables)
        }
        return (dir, nil, nil)
    }

    private nonisolated static func decodeArchiveOffMain(dir: URL) -> (LocaleManifest, [String: [String: String]])? {
        let archiveURL = dir.appendingPathComponent("locales.lzma")
        guard let compressed = try? Data(contentsOf: archiveURL),
              let raw = BoundedLzma.decompress(compressed, maxOutputBytes: 2 * 1024 * 1024),
              let root = try? JSONDecoder().decode(PackedLocalesArchive.self, from: raw) else {
            return nil
        }
        var tables: [String: [String: String]] = [:]
        tables.reserveCapacity(root.packs.count)
        for (loc, vals) in root.packs {
            var dict: [String: String] = [:]
            dict.reserveCapacity(root.keys.count)
            for idx in 0..<min(root.keys.count, vals.count) {
                dict[root.keys[idx]] = vals[idx]
            }
            tables[loc] = dict
        }
        return (root.manifest, tables)
    }

    private struct PackedLocalesArchive: Decodable {
        let manifest: LocaleManifest
        let keys: [String]
        let packs: [String: [String]]
    }

    private func rebuildIndex() {
        entryIndex = Dictionary(uniqueKeysWithValues: entries.map { ($0.code.lowercased(), $0) })
    }

    private nonisolated static func hasLocaleData(in dir: URL, fm: FileManager) -> Bool {
        fm.fileExists(atPath: dir.appendingPathComponent("manifest.json").path)
            || fm.fileExists(atPath: dir.appendingPathComponent("locales.lzma").path)
    }

    public nonisolated static func discoverLocalesDirectory() -> URL? {
        let fm = FileManager.default
        if let envDir = ProcessInfo.processInfo.environment["FLX_LOCALES_DIR"] {
            let url = URL(fileURLWithPath: envDir, isDirectory: true)
            if hasLocaleData(in: url, fm: fm) { return url }
        }
        if let resURL = Bundle.main.resourceURL?.appendingPathComponent("locales", isDirectory: true),
           hasLocaleData(in: resURL, fm: fm) {
            return resURL
        }
        var anchors = [URL(fileURLWithPath: fm.currentDirectoryPath, isDirectory: true)]
        #if DEBUG
        anchors.append(URL(fileURLWithPath: #filePath).deletingLastPathComponent())
        #endif
        for anchor in anchors {
            var cursor = anchor
            for _ in 0..<8 {
                let candidate = cursor.appendingPathComponent("locales", isDirectory: true)
                if hasLocaleData(in: candidate, fm: fm) { return candidate }
                let parent = cursor.deletingLastPathComponent()
                if parent.path == cursor.path { break }
                cursor = parent
            }
        }
        return nil
    }

    private static func minimalFallbackEntries() -> [GlobalLocaleEntry] {
        [
            GlobalLocaleEntry(code: "en", endonym: "English", englishName: "English", dir: .ltr, fallback: ["en"], tier: "builtin", packFile: "locales/en.json"),
            GlobalLocaleEntry(code: "zh-Hans", endonym: "简体中文", englishName: "Chinese (Simplified)", dir: .ltr, fallback: ["en"], tier: "builtin", packFile: "locales/zh-Hans.json"),
            GlobalLocaleEntry(code: "zh-Hant", endonym: "繁體中文", englishName: "Chinese (Traditional)", dir: .ltr, fallback: ["en"], tier: "external_pack", packFile: "locales/zh-Hant.json"),
            GlobalLocaleEntry(code: "ar", endonym: "العربية", englishName: "Arabic", dir: .rtl, fallback: ["en"], tier: "external_pack", packFile: "locales/ar.json")
        ]
    }
}
