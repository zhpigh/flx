// SPDX-License-Identifier: Apache-2.0

import Foundation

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
        deferArchiveLoad: Bool = false,
        initialPreference: String? = nil
    ) {
        self.defaults = defaults
        self.explicitLocalesDir = localesDirectory
        self.systemDetectedLocale = BCP47Resolver.detectSystemLocale(
            preferredLanguages: preferredLanguages ?? Locale.preferredLanguages
        )

        if let initialPreference {
            let trimmedInit = initialPreference.trimmingCharacters(in: .whitespacesAndNewlines)
            self.preference = (trimmedInit.isEmpty || trimmedInit.lowercased() == "system")
                ? "system"
                : (BCP47Resolver.canonicalize(trimmedInit) ?? "system")
        } else if let saved = defaults.string(forKey: Self.storageKey),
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

    /// Await completion of any in-flight background archive hydration without cancelling it or blocking MainActor.
    public func waitForArchiveHydration() async {
        if archiveLoaded { return }
        if prewarmTask == nil { prewarmArchiveInBackground() }
        await prewarmTask?.value
    }

    public var requestedLocale: String {
        (preference.lowercased() == "system" || preference.isEmpty) ? systemDetectedLocale : (BCP47Resolver.canonicalize(preference) ?? "en")
    }

    /// Strictly read-only resolved active locale (never mutates `@Published loadedPacks` during SwiftUI render).
    public var activeLocale: String {
        for tag in fallbackChain(for: requestedLocale) {
            if loadedPacks[tag] != nil || packedTables?[tag] != nil { return tag }
            if archiveLoaded, entryIndex[tag.lowercased()]?.packFile != nil { return tag }
            if !archiveLoaded && Self.bundledPackCodes.contains(tag) { return tag }
        }
        return "en"
    }

    public var direction: TextDirection { direction(for: requestedLocale) }

    /// Canonical persisted code among the 13 locked sovereign language codes (`system`, `zh-CN`, `zh-TW`, `en`, `ja`, `ko`, `fr`, `de`, `es`, `pt`, `ru`, `ar`, `hi`).
    public var canonicalLanguageCode: String {
        SovereignLanguages.normalizeStandardCode(preference)
    }

    /// Active concrete canonical language code (`zh-CN`..`hi`) resolving `system` against OS locale.
    public var activeCanonicalLanguageCode: String {
        let code = canonicalLanguageCode
        return code == "system" ? SovereignLanguages.normalizeConcreteCode(systemDetectedLocale) : code
    }

    /// Exact 13-item canonical language picker options (`sovereign-i18n-core` locked order).
    public var canonicalSelectorOptions: [SovereignLanguageOption] {
        SovereignLanguages.selectorOptions(activeCode: activeCanonicalLanguageCode)
    }

    /// Display label for the currently selected language in Settings -> General (never `"跟随系统"`).
    public var selectedLanguageDisplayLabel: String {
        let code = canonicalLanguageCode
        return code == "system"
            ? SovereignLanguages.systemLabel(for: activeCanonicalLanguageCode)
            : SovereignLanguages.nativeSelfName(for: code)
    }

    public func setPreference(_ raw: String) {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        let normalized: String
        if trimmed.isEmpty || trimmed.lowercased() == "system" { normalized = "system" }
        else if let canon = BCP47Resolver.canonicalize(trimmed) { normalized = canon }
        else { return }
        guard preference != normalized else { return }
        preference = normalized
        defaults.set(normalized, forKey: Self.storageKey)
        if archiveLoaded {
            _ = ensureActivePacksLoaded()
        } else {
            // Load loose single JSON if present (fast, zero LZMA), and hydrate archive off-main without cancelling prewarm.
            _ = loadLooseActivePacksIfPresent()
            prewarmArchiveInBackground()
        }
    }

    public func entry(for tag: String) -> GlobalLocaleEntry? {
        guard let canon = BCP47Resolver.canonicalize(tag) else { return nil }
        if let exact = entryIndex[canon.lowercased()] { return exact }
        let primary = String(canon.split(separator: "-").first ?? "")
        return entryIndex[primary.lowercased()]
    }

    public var detectedSystemEndonym: String { entry(for: systemDetectedLocale)?.endonym ?? systemDetectedLocale }

    public func searchLocales(query: String) -> [GlobalLocaleEntry] {
        if !archiveLoaded {
            if prewarmTask == nil, loadLooseManifestIfPresent() {
                archiveLoaded = true
                _ = loadPackIfAvailable(code: "en")
                _ = ensureActivePacksLoaded()
            } else {
                prewarmArchiveInBackground()
            }
        }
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
        if !archiveLoaded {
            if prewarmTask == nil, loadLooseManifestIfPresent() {
                archiveLoaded = true
                _ = loadPackIfAvailable(code: "en")
                _ = ensureActivePacksLoaded()
            } else {
                prewarmArchiveInBackground()
            }
        }
        let target = overrideLocale ?? requestedLocale
        let chain = fallbackChain(for: target)
        for tag in chain {
            if let template = loadedPacks[tag]?[key] ?? packedTables?[tag]?[key] {
                return BCP47Resolver.interpolate(template, params: params)
            }
            if archiveLoaded, loadPackIfAvailable(code: tag), let template = loadedPacks[tag]?[key] {
                return BCP47Resolver.interpolate(template, params: params)
            }
        }
        if let enTemplate = loadedPacks["en"]?[key] ?? packedTables?["en"]?[key] {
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
        return flxSortStrings(loaded)
    }

    public func registerPack(code: String, dictionary: [String: String]) {
        guard let canon = BCP47Resolver.canonicalize(code) else { return }
        loadedPacks[canon] = dictionary
    }

    @discardableResult
    public func loadPackIfAvailable(code: String) -> Bool {
        guard let canon = BCP47Resolver.canonicalize(code),
              !canon.contains("/"), !canon.contains("\\"), !canon.contains("..") else {
            return false
        }
        if loadedPacks[canon] != nil { return true }
        if let packed = packedTables?[canon] {
            loadedPacks[canon] = packed
            return true
        }
        guard let dir = currentLocalesDir() else { return false }
        let fileURL = dir.appendingPathComponent("\(canon).json")
        guard let data = try? Data(contentsOf: fileURL),
              let dict = try? JSONDecoder().decode([String: String].self, from: data) else {
            return false
        }
        loadedPacks[canon] = dict
        return true
    }

    private func loadLooseActivePacksIfPresent() -> Bool {
        var found = false
        for tag in fallbackChain(for: requestedLocale) where loadPackIfAvailable(code: tag) {
            found = true
        }
        return found
    }

    private func loadLooseManifestIfPresent() -> Bool {
        guard let dir = currentLocalesDir() else { return false }
        let manifestURL = dir.appendingPathComponent("manifest.json")
        guard let data = try? Data(contentsOf: manifestURL),
              let manifest = try? JSONDecoder().decode(LocaleManifest.self, from: data) else {
            return false
        }
        entries = manifest.locales
        rebuildIndex()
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

    private func rebuildIndex() {
        entryIndex = Dictionary(uniqueKeysWithValues: entries.map { ($0.code.lowercased(), $0) })
    }
}
