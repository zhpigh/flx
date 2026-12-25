// SPDX-License-Identifier: Apache-2.0

import Foundation

public struct FlxIosLanguageOption: Identifiable, Equatable, Sendable {
    public let code: String
    public let label: String
    public var id: String { code }
}

public struct FlxIosDynamicPack: Sendable {
    public let code: String
    public let isRtl: Bool
    public let systemLabel: String
    public let themeSystem: String
    public let themeLight: String
    public let themeDark: String
    public let themeTooltipFmt: String
    public let v1: [String: String]
}

/// Cross-platform 30-option (`system` + 29 concrete languages) dynamic pack loader for iOS/iPadOS.
/// Built-in compiled tables contain strictly `zh-CN` (`zh-Hans`) and `en`.
/// Other 27 packs load dynamically from `Application Support/flx/i18n/<lang>.json` or remote mirror,
/// falling back silently to pure `en` on failure (zero error alerts/toasts).
public final class FlxIosDynamicI18n: @unchecked Sendable {
    public static let shared = FlxIosDynamicI18n()
    public static let builtinCodes: Set<String> = ["zh-CN", "en"]
    public static let defaultRemoteBaseURLs: [String] = [
        "https://raw.githubusercontent.com/zhpigh/flx/master/design/i18n/packs",
        "https://cdn.jsdelivr.net/gh/zhpigh/flx@master/design/i18n/packs"
    ]

    public static let standardCodes: [String] = [
        "system", "zh-CN", "zh-TW", "en", "ja", "ko", "fr", "de", "es", "pt",
        "it", "nl", "ru", "uk", "pl", "tr", "ar", "fa", "he", "hi",
        "th", "vi", "id", "ms", "sv", "da", "nb", "fi", "cs", "el"
    ]

    public static let concreteSpecs: [(code: String, nativeName: String)] = [
        ("zh-CN", "简体中文"), ("zh-TW", "繁體中文"), ("en", "English"), ("ja", "日本語"),
        ("ko", "한국어"), ("fr", "Français"), ("de", "Deutsch"), ("es", "Español"),
        ("pt", "Português"), ("it", "Italiano"), ("nl", "Nederlands"), ("ru", "Русский"),
        ("uk", "Українська"), ("pl", "Polski"), ("tr", "Türkçe"), ("ar", "العربية"),
        ("fa", "فارسی"), ("he", "עברית"), ("hi", "हिन्दी"), ("th", "ไทย"),
        ("vi", "Tiếng Việt"), ("id", "Bahasa Indonesia"), ("ms", "Bahasa Melayu"),
        ("sv", "Svenska"), ("da", "Dansk"), ("nb", "Norsk"), ("fi", "Suomi"),
        ("cs", "Čeština"), ("el", "Ελληνικά")
    ]

    private static let nonZhPrefixes: [String] = [
        "en", "ja", "ko", "fr", "de", "es", "pt", "it", "nl", "ru", "uk", "pl", "tr",
        "ar", "fa", "he", "hi", "th", "vi", "id", "ms", "sv", "da", "nb", "fi", "cs", "el"
    ]

    private let lock = NSLock()
    private var packs: [String: FlxIosDynamicPack] = [:]
    private let explicitCacheDir: URL?
    private let explicitBaseURLs: [String]?

    public init(cacheDirectory: URL? = nil, baseURLs: [String]? = nil) {
        self.explicitCacheDir = cacheDirectory
        self.explicitBaseURLs = baseURLs
    }

    public static func normalizeStandardCode(_ raw: String) -> String {
        let norm = raw.trimmingCharacters(in: .whitespacesAndNewlines)
            .lowercased().replacingOccurrences(of: "_", with: "-")
        if norm.isEmpty || norm == "system" || norm == "auto" { return "system" }
        if norm.hasPrefix("zh-hant") || norm.hasPrefix("zh-tw") || norm.hasPrefix("zh-hk") || norm.hasPrefix("zh-mo") {
            return "zh-TW"
        }
        if norm == "zh" || norm.hasPrefix("zh-hans") || norm.hasPrefix("zh-cn") || norm.hasPrefix("zh-sg") {
            return "zh-CN"
        }
        if norm == "no" || norm.hasPrefix("no-") || norm == "nn" || norm.hasPrefix("nn-") { return "nb" }
        if norm == "iw" || norm.hasPrefix("iw-") { return "he" }
        if norm == "in" || norm.hasPrefix("in-") { return "id" }
        for pfx in nonZhPrefixes where norm == pfx || norm.hasPrefix("\(pfx)-") { return pfx }
        return "system"
    }

    public static func normalizeConcreteCode(_ raw: String) -> String {
        let std = normalizeStandardCode(raw)
        return std == "system" ? "en" : std
    }

    public static func isBuiltin(_ code: String) -> Bool {
        builtinCodes.contains(normalizeConcreteCode(code))
    }

    public static func nativeSelfName(for code: String) -> String {
        let canon = normalizeStandardCode(code)
        if canon == "system" { return "System" }
        return concreteSpecs.first(where: { $0.code == canon })?.nativeName ?? code
    }

    public func cacheDirectory() -> URL {
        if let explicitCacheDir { return explicitCacheDir }
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? FileManager.default.temporaryDirectory
        return base.appendingPathComponent("flx/i18n", isDirectory: true)
    }

    public func cachedPack(for rawLocale: String) -> FlxIosDynamicPack? {
        let canon = Self.normalizeConcreteCode(rawLocale)
        guard !Self.builtinCodes.contains(canon) else { return nil }
        if let hit = lock.withLock({ packs[canon] }) { return hit }
        let file = cacheDirectory().appendingPathComponent("\(canon).json")
        guard let data = try? Data(contentsOf: file), let parsed = Self.parsePack(data, expected: canon) else {
            return nil
        }
        lock.withLock { packs[canon] = parsed }
        return parsed
    }

    @discardableResult
    public func fetchPack(code: String) async -> Bool {
        let canon = Self.normalizeConcreteCode(code)
        if Self.builtinCodes.contains(canon) || cachedPack(for: canon) != nil { return true }
        let bases = explicitBaseURLs ?? Self.defaultRemoteBaseURLs
        let cfg = URLSessionConfiguration.ephemeral
        cfg.timeoutIntervalForRequest = 8
        cfg.timeoutIntervalForResource = 8
        let session = URLSession(configuration: cfg)
        defer { session.invalidateAndCancel() }
        for rawBase in bases {
            if Task.isCancelled { return false }
            let trimmed = rawBase.hasSuffix("/") ? String(rawBase.dropLast()) : rawBase
            guard let url = URL(string: "\(trimmed)/\(canon).json") else { continue }
            let data: Data?
            if url.isFileURL {
                data = try? Data(contentsOf: url)
            } else if let (d, r) = try? await session.data(from: url),
                      (r as? HTTPURLResponse).map({ (200...299).contains($0.statusCode) }) ?? true {
                data = d
            } else {
                data = nil
            }
            guard let raw = data, let parsed = Self.parsePack(raw, expected: canon) else { continue }
            let dir = cacheDirectory()
            try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            try? raw.write(to: dir.appendingPathComponent("\(canon).json"), options: .atomic)
            lock.withLock { packs[canon] = parsed }
            return true
        }
        return false
    }

    public func themeLabel(_ id: FlxThemeId, locale: String) -> String {
        let canon = Self.normalizeConcreteCode(locale)
        if canon == "zh-CN" {
            switch id { case .system: return "系统"; case .light: return "浅色"; case .dark: return "深色" }
        }
        if canon != "en", let pack = cachedPack(for: canon) {
            switch id { case .system: return pack.themeSystem; case .light: return pack.themeLight; case .dark: return pack.themeDark }
        }
        switch id { case .system: return "System"; case .light: return "Light"; case .dark: return "Dark" }
    }

    public func themeTooltip(_ id: FlxThemeId, locale: String) -> String {
        let canon = Self.normalizeConcreteCode(locale)
        let label = themeLabel(id, locale: locale)
        if canon == "zh-CN" { return "主题：\(label)" }
        if canon != "en", let pack = cachedPack(for: canon) {
            return pack.themeTooltipFmt.replacingOccurrences(of: "{0}", with: label)
        }
        return "Theme: \(label)"
    }

    public func translate(zh: String, en: String, locale: String) -> String {
        let canon = Self.normalizeConcreteCode(locale)
        if canon == "zh-CN" { return zh }
        if canon != "en", let hit = cachedPack(for: canon)?.v1[zh], !hit.isEmpty { return hit }
        return en
    }

    private static func parsePack(_ data: Data, expected: String) -> FlxIosDynamicPack? {
        guard data.count > 16, data.count <= 2 * 1024 * 1024,
              let root = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any],
              let code = root["code"] as? String, normalizeConcreteCode(code) == expected,
              let v1 = root["v1"] as? [String: String], !v1.isEmpty else { return nil }
        let theme = (root["theme"] as? [String: String]) ?? [:]
        return FlxIosDynamicPack(
            code: expected,
            isRtl: (root["dir"] as? String) == "rtl",
            systemLabel: (root["system_label"] as? String) ?? "System",
            themeSystem: theme["system"] ?? "System",
            themeLight: theme["light"] ?? "Light",
            themeDark: theme["dark"] ?? "Dark",
            themeTooltipFmt: theme["tooltip"] ?? "Theme: {0}",
            v1: v1
        )
    }
}

@MainActor
public final class FlxIosLocaleStore: ObservableObject {
    public static let storageKey = "flx.localePreference"
    @Published public private(set) var preference: String
    @Published public private(set) var loadingLanguageCode: String? = nil
    @Published public private(set) var packRevision: Int = 0
    private let defaults: UserDefaults
    private let i18n: FlxIosDynamicI18n
    private let preferredLanguages: [String]
    private var generation: UInt64 = 0
    private var loadTask: Task<Void, Never>?

    public var isLoadingLanguagePack: Bool { loadingLanguageCode != nil }

    public var isRtl: Bool {
        let code = activeConcreteCode
        if let pack = i18n.cachedPack(for: code) { return pack.isRtl }
        return code == "ar" || code == "fa" || code == "he"
    }

    public var languageOptions: [FlxIosLanguageOption] {
        _ = packRevision
        return FlxIosDynamicI18n.standardCodes.map { code in
            let label = code == "system"
                ? t("系统", en: "System")
                : FlxIosDynamicI18n.nativeSelfName(for: code)
            return FlxIosLanguageOption(code: code, label: label)
        }
    }

    public func tf(_ zh: String, en: String, _ args: String...) -> String {
        var out = t(zh, en: en)
        for (idx, val) in args.enumerated() {
            out = out.replacingOccurrences(of: "{\(idx)}", with: val)
        }
        return out
    }

    public var activeConcreteCode: String {
        let pref = FlxIosDynamicI18n.normalizeStandardCode(preference)
        if pref != "system" { return pref }
        return FlxIosDynamicI18n.normalizeConcreteCode(preferredLanguages.first ?? "en")
    }

    public init(
        defaults: UserDefaults? = UserDefaults(suiteName: FlxIosThemeStore.appGroupSuite),
        preferredLanguages: [String] = Locale.preferredLanguages,
        i18n: FlxIosDynamicI18n = .shared
    ) {
        self.defaults = defaults ?? .standard
        self.preferredLanguages = preferredLanguages
        self.i18n = i18n
        let saved = self.defaults.string(forKey: Self.storageKey) ?? "system"
        self.preference = FlxIosDynamicI18n.normalizeStandardCode(saved)
        ensureActivePackReady()
    }

    public func setPreference(_ raw: String) {
        let norm = FlxIosDynamicI18n.normalizeStandardCode(raw)
        preference = norm
        defaults.set(norm, forKey: Self.storageKey)
        ensureActivePackReady()
    }

    public func waitForLoad() async { await loadTask?.value }

    public func t(_ zh: String, en: String) -> String {
        _ = packRevision
        return i18n.translate(zh: zh, en: en, locale: activeConcreteCode)
    }

    private func ensureActivePackReady() {
        let target = activeConcreteCode
        generation &+= 1
        let gen = generation
        loadTask?.cancel()
        loadTask = nil
        if FlxIosDynamicI18n.isBuiltin(target) || i18n.cachedPack(for: target) != nil {
            loadingLanguageCode = nil
            packRevision &+= 1
            return
        }
        loadingLanguageCode = target
        let loader = i18n
        loadTask = Task { @MainActor [weak self] in
            let ok = await loader.fetchPack(code: target)
            guard let self, self.generation == gen else { return }
            self.loadTask = nil
            self.loadingLanguageCode = nil
            if ok { self.packRevision &+= 1 }
        }
    }
}
