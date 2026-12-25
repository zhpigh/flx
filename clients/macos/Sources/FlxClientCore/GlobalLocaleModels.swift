// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Canonical language option matching `sovereign-i18n-core` (`STANDARD_LANGUAGE_CODES` / `STANDARD_LANGUAGE_SPECS`).
public struct SovereignLanguageOption: Identifiable, Equatable, Sendable {
    public let code: String
    public let label: String
    public var id: String { code }
}

/// Unified 30-option (`system` + 29 concrete languages) canonical selector contract matching `FLX_LANG_OPTS`.
/// Built-in compiled packs are strictly `zh-CN` and `en`; the other 27 languages load dynamically on demand.
public enum SovereignLanguages {
    public static let standardCodes: [String] = [
        "system", "zh-CN", "zh-TW", "en", "ja", "ko", "fr", "de", "es", "pt",
        "it", "nl", "ru", "uk", "pl", "tr", "ar", "fa", "he", "hi",
        "th", "vi", "id", "ms", "sv", "da", "nb", "fi", "cs", "el"
    ]

    public static let concreteSpecs: [(code: String, nativeName: String)] = [
        ("zh-CN", "简体中文"),
        ("zh-TW", "繁體中文"),
        ("en", "English"),
        ("ja", "日本語"),
        ("ko", "한국어"),
        ("fr", "Français"),
        ("de", "Deutsch"),
        ("es", "Español"),
        ("pt", "Português"),
        ("it", "Italiano"),
        ("nl", "Nederlands"),
        ("ru", "Русский"),
        ("uk", "Українська"),
        ("pl", "Polski"),
        ("tr", "Türkçe"),
        ("ar", "العربية"),
        ("fa", "فارسی"),
        ("he", "עברית"),
        ("hi", "हिन्दी"),
        ("th", "ไทย"),
        ("vi", "Tiếng Việt"),
        ("id", "Bahasa Indonesia"),
        ("ms", "Bahasa Melayu"),
        ("sv", "Svenska"),
        ("da", "Dansk"),
        ("nb", "Norsk"),
        ("fi", "Suomi"),
        ("cs", "Čeština"),
        ("el", "Ελληνικά")
    ]

    private static let nonZhConcretePrefixes: [String] = [
        "en", "ja", "ko", "fr", "de", "es", "pt", "it", "nl", "ru", "uk", "pl", "tr",
        "ar", "fa", "he", "hi", "th", "vi", "id", "ms", "sv", "da", "nb", "fi", "cs", "el"
    ]

    public static func normalizeStandardCode(_ raw: String) -> String {
        let stripped = raw.split(whereSeparator: { $0 == "." || $0 == "@" }).first
            .map(String.init)?
            .trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        if stripped.isEmpty { return "system" }
        let norm = _flxLow(stripped).replacingOccurrences(of: "_", with: "-")
        if norm == "system" || norm == "auto" { return "system" }
        if norm == "zh-tw" || norm == "zh-hk" || norm == "zh-mo" || norm == "zh-hant"
            || norm.hasPrefix("zh-hant-") || norm.hasPrefix("zh-tw-")
            || norm.hasPrefix("zh-hk-") || norm.hasPrefix("zh-mo-") {
            return "zh-TW"
        }
        if norm == "zh" || norm == "zh-cn" || norm == "zh-sg" || norm == "zh-hans"
            || norm.hasPrefix("zh-hans-") || norm.hasPrefix("zh-cn-") || norm.hasPrefix("zh-sg-") {
            return "zh-CN"
        }
        if norm == "no" || norm.hasPrefix("no-") || norm == "nn" || norm.hasPrefix("nn-") { return "nb" }
        if norm == "iw" || norm.hasPrefix("iw-") { return "he" }
        if norm == "in" || norm.hasPrefix("in-") { return "id" }
        for prefix in nonZhConcretePrefixes {
            if norm == prefix || norm.hasPrefix("\(prefix)-") { return prefix }
        }
        return "system"
    }

    public static func normalizeConcreteCode(_ raw: String) -> String {
        let code = normalizeStandardCode(raw)
        return code == "system" ? "en" : code
    }

    public static func systemLabel(for activeCode: String, packStore: DynamicI18nPackStore = .shared) -> String {
        let canon = normalizeConcreteCode(activeCode)
        if canon == "zh-CN" { return "系统" }
        if canon == "en" { return "System" }
        return packStore.systemLabel(code: canon) ?? "System"
    }

    public static func nativeSelfName(for code: String) -> String {
        let canon = normalizeStandardCode(code)
        if canon == "system" { return "系统" }
        return concreteSpecs.first(where: { $0.code == canon })?.nativeName ?? code
    }

    public static func selectorOptions(
        activeCode: String,
        packStore: DynamicI18nPackStore = .shared
    ) -> [SovereignLanguageOption] {
        var out = [SovereignLanguageOption(code: "system", label: systemLabel(for: activeCode, packStore: packStore))]
        out.reserveCapacity(standardCodes.count)
        for spec in concreteSpecs {
            out.append(SovereignLanguageOption(code: spec.code, label: spec.nativeName))
        }
        return out
    }
}

/// Metadata for one entry in `locales/manifest.json` (200 global languages).
public struct GlobalLocaleEntry: FlxDecodeOnlyModel, FlxJsonDecodable, FlxTestEquatable, Identifiable {
    public let code: String
    public let endonym: String
    public let englishName: String
    public let dir: TextDirection
    public let fallback: [String]
    public let tier: String
    public let packFile: String?

    public var id: String { code }

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        code = d.reqStr("code"); endonym = d.reqStr("endonym"); englishName = d.reqStr("english_name")
        dir = d.reqEnum("dir", TextDirection.self, .ltr); fallback = d.reqArr("fallback")
        tier = d.reqStr("tier"); packFile = d.optStr("pack_file")
        guard d.ok else { return nil }
    }

    public init(
        code: String, endonym: String, englishName: String, dir: TextDirection,
        fallback: [String], tier: String, packFile: String?
    ) {
        self.code = code; self.endonym = endonym; self.englishName = englishName; self.dir = dir
        self.fallback = fallback; self.tier = tier; self.packFile = packFile
    }

    #if !FLX_LEAN_RELEASE
    enum CodingKeys: String, CodingKey {
        case code, endonym, englishName = "english_name", dir, fallback, tier, packFile = "pack_file"
    }
    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        code = try c.req("code"); endonym = try c.req("endonym"); englishName = try c.req("english_name")
        dir = try c.req("dir"); fallback = try c.req("fallback"); tier = try c.req("tier")
        packFile = try c.opt("pack_file")
    }
    #endif
}

/// Root schema of `locales/manifest.json`.
public struct LocaleManifest: FlxDecodeOnlyModel, FlxJsonDecodable, FlxTestEquatable {
    public let schemaVersion: Int
    public let defaultLocale: String
    public let sourcePack: String
    public let locales: [GlobalLocaleEntry]

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        schemaVersion = d.reqInt("schema_version"); defaultLocale = d.reqStr("default_locale")
        sourcePack = d.reqStr("source_pack"); locales = d.reqList("locales", GlobalLocaleEntry.self)
        guard d.ok else { return nil }
    }

    public init(schemaVersion: Int, defaultLocale: String, sourcePack: String, locales: [GlobalLocaleEntry]) {
        self.schemaVersion = schemaVersion; self.defaultLocale = defaultLocale
        self.sourcePack = sourcePack; self.locales = locales
    }

    #if !FLX_LEAN_RELEASE
    enum CodingKeys: String, CodingKey {
        case schemaVersion = "schema_version", defaultLocale = "default_locale", sourcePack = "source_pack", locales
    }
    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        schemaVersion = try c.req("schema_version"); defaultLocale = try c.req("default_locale")
        sourcePack = try c.req("source_pack"); locales = try c.req("locales")
    }
    #endif
}

extension GlobalLocaleStore {
    #if !FLX_LEAN_RELEASE
    private struct PackedLocalesArchive: Decodable {
        let manifest: LocaleManifest
        let keys: [String]
        let packs: [String: [String]]

        init(from decoder: Decoder) throws {
            let c = try decoder.container(keyedBy: FlxKey.self)
            manifest = try c.req("manifest"); keys = try c.req("keys"); packs = try c.req("packs")
        }
    }
    #endif

    internal nonisolated static func loadDirectoryAndArchiveOffMain(
        explicitDir: URL?
    ) -> (dir: URL?, manifest: LocaleManifest?, tables: [String: [String: String]]?) {
        guard let dir = explicitDir ?? discoverLocalesDirectory() else { return (nil, nil, nil) }
        let manifestURL = dir.appendingPathComponent("manifest.json")
        if let data = try? Data(contentsOf: manifestURL),
           let manifest = JSONValue.parseJsonData(data).flatMap(LocaleManifest.init(json:)) {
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
              let raw = BoundedLzma.decompress(compressed, maxOutputBytes: 2 * 1024 * 1024) else {
            return nil
        }
        if raw.starts(with: [0x46, 0x4C, 0x58, 0x4C, 0x31, 0x1E]),
           let text = String(data: raw, encoding: .utf8) {
            return decodeCompactArchive(text)
        }
        #if !FLX_LEAN_RELEASE
        guard let root = try? JSONDecoder().decode(PackedLocalesArchive.self, from: raw) else {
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
        #else
        return nil
        #endif
    }

    private nonisolated static func decodeCompactArchive(_ text: String) -> (LocaleManifest, [String: [String: String]])? {
        let secs = text.split(separator: "\u{1E}", omittingEmptySubsequences: false)
        guard secs.count >= 4 else { return nil }
        let hdr = secs[1].split(separator: "\u{1F}", omittingEmptySubsequences: false)
        guard hdr.count >= 3 else { return nil }
        let entries: [GlobalLocaleEntry] = secs[2].split(separator: "\u{1D}", omittingEmptySubsequences: true).compactMap { row in
            let f = row.split(separator: "\u{1F}", omittingEmptySubsequences: false)
            guard f.count >= 7 else { return nil }
            let pf = String(f[6])
            return GlobalLocaleEntry(
                code: String(f[0]), endonym: String(f[1]), englishName: String(f[2]),
                dir: f[3] == "rtl" ? .rtl : .ltr,
                fallback: f[5].isEmpty ? [] : f[5].split(separator: ",").map(String.init),
                tier: String(f[4]), packFile: pf.isEmpty ? nil : pf
            )
        }
        let manifest = LocaleManifest(
            schemaVersion: Int(hdr[0]) ?? 1, defaultLocale: String(hdr[1]),
            sourcePack: String(hdr[2]), locales: entries
        )
        let keys = secs[3].split(separator: "\u{1F}", omittingEmptySubsequences: false).map(String.init)
        var tables: [String: [String: String]] = [:]
        tables.reserveCapacity(max(0, secs.count - 4))
        for sec in secs.dropFirst(4) {
            let vals = sec.split(separator: "\u{1F}", omittingEmptySubsequences: false)
            guard let loc = vals.first else { continue }
            var dict: [String: String] = [:]
            dict.reserveCapacity(keys.count)
            for idx in 0..<min(keys.count, vals.count - 1) { dict[keys[idx]] = String(vals[idx + 1]) }
            tables[String(loc)] = dict
        }
        return (manifest, tables)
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

    internal static func minimalFallbackEntries() -> [GlobalLocaleEntry] {
        [
            GlobalLocaleEntry(code: "en", endonym: "English", englishName: "English", dir: .ltr, fallback: ["en"], tier: "builtin", packFile: "locales/en.json"),
            GlobalLocaleEntry(code: "zh-Hans", endonym: "简体中文", englishName: "Chinese (Simplified)", dir: .ltr, fallback: ["en"], tier: "builtin", packFile: "locales/zh-Hans.json"),
            GlobalLocaleEntry(code: "zh-Hant", endonym: "繁體中文", englishName: "Chinese (Traditional)", dir: .ltr, fallback: ["en"], tier: "external_pack", packFile: "locales/zh-Hant.json"),
            GlobalLocaleEntry(code: "ar", endonym: "العربية", englishName: "Arabic", dir: .rtl, fallback: ["en"], tier: "external_pack", packFile: "locales/ar.json")
        ]
    }
}
