// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Manages the 200-locale manifest, on-demand loading of all 26 Tier-1/2 JSON packs,
/// explicit BCP-47 fallback chains, RTL detection, and `{var}` named interpolation.
@MainActor
public final class GlobalLocaleStore: ObservableObject {
    public static let storageKey = "flx.localePreference"
    private static let bundledPackCodes: Set<String> = _flxSet("ar,bn,de,en,es,fa,fr,he,hi,id,it,ja,ko,ms,nl,pl,pt-BR,ru,sv,th,tr,uk,ur,vi,zh-Hans,zh-Hant")

    @Published public private(set) var preference: String
    @Published public private(set) var systemDetectedLocale: String
    @Published public private(set) var entries: [GlobalLocaleEntry] = []
    @Published public private(set) var loadedPacks: [String: [String: String]] = [:]
    @Published public private(set) var loadingLanguageCode: String? = nil
    @Published public private(set) var dynamicPackRevision: Int = 0

    private final class State {
        let explicitLocalesDir: URL?
        var resolvedLocalesDir: URL?
        var didDiscoverLocalesDir: Bool = false
        let defaults: UserDefaults
        let packStore: DynamicI18nPackStore
        var entryIndex: [String: GlobalLocaleEntry] = [:]
        var packedTables: [String: [String: String]]?
        var archiveLoaded: Bool = false
        var prewarmTask: Task<Void, Never>?
        var packLoadTask: Task<Void, Never>?
        var packLoadGeneration: UInt64 = 0
        init(explicitLocalesDir: URL?, defaults: UserDefaults, packStore: DynamicI18nPackStore) {
            self.explicitLocalesDir = explicitLocalesDir; self.defaults = defaults; self.packStore = packStore
        }
    }
    private let s: State

    public var packStore: DynamicI18nPackStore { s.packStore }
    public var isLoadingLanguagePack: Bool { loadingLanguageCode != nil }
    public var loadingLanguageNativeName: String? {
        loadingLanguageCode.map { SovereignLanguages.nativeSelfName(for: $0) }
    }

    public init(
        localesDirectory: URL? = nil,
        defaults: UserDefaults = .standard,
        preferredLanguages: [String]? = nil,
        deferArchiveLoad: Bool = false,
        initialPreference: String? = nil,
        packStore: DynamicI18nPackStore = .shared
    ) {
        self.s = State(explicitLocalesDir: localesDirectory, defaults: defaults, packStore: packStore)
        self.systemDetectedLocale = BCP47Resolver.detectSystemLocale(
            preferredLanguages: preferredLanguages ?? Locale.preferredLanguages
        )

        if let initialPreference {
            let trimmedInit = _flxTrim(initialPreference)
            self.preference = (trimmedInit.isEmpty || _flxLow(trimmedInit) == "system")
                ? "system"
                : (BCP47Resolver.canonicalize(trimmedInit) ?? "system")
        } else if let saved = defaults.string(forKey: Self.storageKey),
                  !_flxTrim(saved).isEmpty {
            self.preference = _flxLow(saved) == "system"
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
        ensureDynamicPackReadyOrFetch(for: activeCanonicalLanguageCode)
    }

    deinit {
        s.prewarmTask?.cancel()
        s.packLoadTask?.cancel()
    }

    private func currentLocalesDir() -> URL? {
        if !s.didDiscoverLocalesDir {
            s.didDiscoverLocalesDir = true
            s.resolvedLocalesDir = s.explicitLocalesDir ?? Self.discoverLocalesDirectory()
        }
        return s.resolvedLocalesDir
    }

    public func ensureFullArchiveLoaded() {
        s.prewarmTask?.cancel()
        s.prewarmTask = nil
        guard !s.archiveLoaded else { return }
        s.archiveLoaded = true
        loadManifest()
        _ = loadPackIfAvailable(code: "en")
        _ = ensureActivePacksLoaded()
    }

    public func prewarmArchiveInBackground() {
        guard !s.archiveLoaded, s.prewarmTask == nil else { return }
        let startDir = s.didDiscoverLocalesDir ? s.resolvedLocalesDir : s.explicitLocalesDir
        s.prewarmTask = Task { @MainActor [weak self] in
            let loaded = await Task.detached(priority: .utility) {
                Self.loadDirectoryAndArchiveOffMain(explicitDir: startDir)
            }.value
            guard let self else { return }
            self.s.prewarmTask = nil
            guard !self.s.archiveLoaded, !Task.isCancelled else { return }
            self.s.didDiscoverLocalesDir = true
            self.s.resolvedLocalesDir = loaded.dir
            self.s.archiveLoaded = true
            if let manifest = loaded.manifest {
                self.s.packedTables = loaded.tables
                self.entries = manifest.locales
                self.rebuildIndex()
            }
            _ = self.loadPackIfAvailable(code: "en")
            _ = self.ensureActivePacksLoaded()
        }
    }

    /// Await completion of any in-flight background archive hydration without cancelling it or blocking MainActor.
    public func waitForArchiveHydration() async {
        if s.archiveLoaded { return }
        if s.prewarmTask == nil { prewarmArchiveInBackground() }
        await s.prewarmTask?.value
    }

    public var requestedLocale: String {
        (_flxLow(preference) == "system" || preference.isEmpty) ? systemDetectedLocale : (BCP47Resolver.canonicalize(preference) ?? "en")
    }

    /// Strictly read-only resolved active locale (never mutates `@Published loadedPacks` during SwiftUI render).
    public var activeLocale: String {
        for tag in fallbackChain(for: requestedLocale) {
            if loadedPacks[tag] != nil || s.packedTables?[tag] != nil { return tag }
            if s.archiveLoaded, s.entryIndex[_flxLow(tag)]?.packFile != nil { return tag }
            if !s.archiveLoaded && Self.bundledPackCodes.contains(tag) { return tag }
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

    /// Exact 30-item canonical language picker options (`FLX_LANG_OPTS` locked order).
    public var canonicalSelectorOptions: [SovereignLanguageOption] {
        _ = dynamicPackRevision
        return SovereignLanguages.selectorOptions(activeCode: activeCanonicalLanguageCode, packStore: s.packStore)
    }

    /// Display label for the currently selected language in Settings -> General (never `"跟随系统"`).
    public var selectedLanguageDisplayLabel: String {
        _ = dynamicPackRevision
        let code = canonicalLanguageCode
        return code == "system"
            ? SovereignLanguages.systemLabel(for: activeCanonicalLanguageCode, packStore: s.packStore)
            : SovereignLanguages.nativeSelfName(for: code)
    }

    public func setPreference(_ raw: String) {
        let trimmed = _flxTrim(raw)
        let normalized: String
        if trimmed.isEmpty || _flxLow(trimmed) == "system" { normalized = "system" }
        else if let canon = BCP47Resolver.canonicalize(trimmed) { normalized = canon }
        else { return }
        let changed = (preference != normalized)
        if changed {
            preference = normalized
            s.defaults.set(normalized, forKey: Self.storageKey)
        }
        let target = activeCanonicalLanguageCode
        ensureDynamicPackReadyOrFetch(for: target)
        guard changed else { return }
        if s.archiveLoaded {
            _ = ensureActivePacksLoaded()
        } else {
            _ = loadLooseActivePacksIfPresent()
            prewarmArchiveInBackground()
        }
    }

    public func waitForDynamicPackLoad() async {
        await s.packLoadTask?.value
    }

    private func ensureDynamicPackReadyOrFetch(for concreteCode: String) {
        let canon = SovereignLanguages.normalizeConcreteCode(concreteCode)
        s.packLoadGeneration &+= 1
        let gen = s.packLoadGeneration
        s.packLoadTask?.cancel()
        s.packLoadTask = nil
        if DynamicI18nPackStore.isBuiltin(canon) || s.packStore.loadFromDiskCacheIfPresent(code: canon) {
            if loadingLanguageCode != nil { loadingLanguageCode = nil }
            dynamicPackRevision &+= 1
            return
        }
        loadingLanguageCode = canon
        let store = s.packStore
        s.packLoadTask = Task { @MainActor [weak self] in
            let ok = await store.fetchPack(code: canon)
            guard let self, self.s.packLoadGeneration == gen else { return }
            self.s.packLoadTask = nil
            self.loadingLanguageCode = nil
            if ok { self.dynamicPackRevision &+= 1 }
        }
    }

    public func entry(for tag: String) -> GlobalLocaleEntry? {
        guard let canon = BCP47Resolver.canonicalize(tag) else { return nil }
        if let exact = s.entryIndex[_flxLow(canon)] { return exact }
        let primary = String(canon.split(separator: "-").first ?? "")
        return s.entryIndex[_flxLow(primary)]
    }

    public var detectedSystemEndonym: String { entry(for: systemDetectedLocale)?.endonym ?? systemDetectedLocale }

    private func ensureManifestLooseOrPrewarm() {
        guard !s.archiveLoaded else { return }
        if s.prewarmTask == nil, loadLooseManifestIfPresent() {
            s.archiveLoaded = true
            _ = loadPackIfAvailable(code: "en")
            _ = ensureActivePacksLoaded()
        } else {
            prewarmArchiveInBackground()
        }
    }

    public func searchLocales(query: String) -> [GlobalLocaleEntry] {
        ensureManifestLooseOrPrewarm()
        let needle = _flxTrimLow(query)
        if needle.isEmpty { return entries }
        return entries.filter {
            _flxLow($0.endonym).contains(needle)
                || _flxLow($0.englishName).contains(needle)
                || _flxLow($0.code).contains(needle)
        }
    }

    public func fallbackChain(for tag: String) -> [String] {
        let manifestEntry = BCP47Resolver.canonicalize(tag).flatMap { s.entryIndex[_flxLow($0)] }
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
        ensureManifestLooseOrPrewarm()
        let target = overrideLocale ?? requestedLocale
        let chain = fallbackChain(for: target)
        for tag in chain {
            if let template = loadedPacks[tag]?[key] ?? s.packedTables?[tag]?[key] {
                return BCP47Resolver.interpolate(template, params: params)
            }
            if s.archiveLoaded, loadPackIfAvailable(code: tag), let template = loadedPacks[tag]?[key] {
                return BCP47Resolver.interpolate(template, params: params)
            }
        }
        if let enTemplate = loadedPacks["en"]?[key] ?? s.packedTables?["en"]?[key] {
            return BCP47Resolver.interpolate(enTemplate, params: params)
        }
        return UiCopyCatalog.translate(key: key, chain: chain, params: params)
    }

    public func renderEnvelopeMessage(_ envelope: ResponseEnvelope) -> String {
        if _flxLow(envelope.activeLocale) == _flxLow(activeLocale)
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

    @inline(never) public func ui(_ key: String) -> String { _ = dynamicPackRevision; return UiCopyCatalog.translate(key: key, chain: fallbackChain(for: requestedLocale), packStore: s.packStore) }
    @inline(never) public func ui(_ key: String, params: [String: String]) -> String { _ = dynamicPackRevision; return UiCopyCatalog.translate(key: key, chain: fallbackChain(for: requestedLocale), params: params, packStore: s.packStore) }
    @inline(never) public func ui(_ key: String, _ k1: String, _ v1: String) -> String { _ = dynamicPackRevision; return UiCopyCatalog.translate(key: key, chain: fallbackChain(for: requestedLocale), params: [k1: v1], packStore: s.packStore) }
    @inline(never) public func ui(_ key: String, _ k1: String, _ v1: Int) -> String { _ = dynamicPackRevision; return UiCopyCatalog.translate(key: key, chain: fallbackChain(for: requestedLocale), params: [k1: String(v1)], packStore: s.packStore) }
    @inline(never) public func ui(_ key: String, _ k1: String, _ v1: String, _ k2: String, _ v2: String) -> String { _ = dynamicPackRevision; return UiCopyCatalog.translate(key: key, chain: fallbackChain(for: requestedLocale), params: [k1: v1, k2: v2], packStore: s.packStore) }
    @inline(never) public func ui(_ id: Int) -> String { _ = dynamicPackRevision; return UiCopyCatalog.translate(id: id, chain: fallbackChain(for: requestedLocale), packStore: s.packStore) }
    @inline(never) public func ui(_ id: Int, params: [String: String]) -> String { _ = dynamicPackRevision; return UiCopyCatalog.translate(id: id, chain: fallbackChain(for: requestedLocale), params: params, packStore: s.packStore) }
    @inline(never) public func ui(_ id: Int, _ k1: String, _ v1: String) -> String { _ = dynamicPackRevision; return UiCopyCatalog.translate(id: id, chain: fallbackChain(for: requestedLocale), params: [k1: v1], packStore: s.packStore) }
    @inline(never) public func ui(_ id: Int, _ k1: String, _ v1: Int) -> String { _ = dynamicPackRevision; return UiCopyCatalog.translate(id: id, chain: fallbackChain(for: requestedLocale), params: [k1: String(v1)], packStore: s.packStore) }
    @inline(never) public func ui(_ id: Int, _ k1: String, _ v1: String, _ k2: String, _ v2: String) -> String { _ = dynamicPackRevision; return UiCopyCatalog.translate(id: id, chain: fallbackChain(for: requestedLocale), params: [k1: v1, k2: v2], packStore: s.packStore) }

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
        if let packed = s.packedTables?[canon] {
            loadedPacks[canon] = packed
            return true
        }
        guard let dir = currentLocalesDir() else { return false }
        let fileURL = dir.appendingPathComponent("\(canon).json")
        guard let data = try? Data(contentsOf: fileURL),
              let dict = (try? JSONSerialization.jsonObject(with: data)) as? [String: String] else {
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
              let manifest = JSONValue.parseJsonData(data).flatMap(LocaleManifest.init(json:)) else {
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
            s.packedTables = loaded.tables
            entries = manifest.locales
            rebuildIndex()
            return
        }
        entries = Self.minimalFallbackEntries()
        rebuildIndex()
    }

    private func rebuildIndex() {
        s.entryIndex = Dictionary(uniqueKeysWithValues: entries.map { (_flxLow($0.code), $0) })
    }
}
