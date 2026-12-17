// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Metadata for one entry in `locales/manifest.json` (200 global languages).
public struct GlobalLocaleEntry: FlxDecodeOnlyModel, FlxTestEquatable, Identifiable {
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
public struct LocaleManifest: FlxDecodeOnlyModel, FlxTestEquatable {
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

extension GlobalLocaleStore {
    private struct PackedLocalesArchive: Decodable {
        let manifest: LocaleManifest
        let keys: [String]
        let packs: [String: [String]]

        init(from decoder: Decoder) throws {
            let c = try decoder.container(keyedBy: FlxKey.self)
            manifest = try c.req("manifest"); keys = try c.req("keys"); packs = try c.req("packs")
        }
    }

    internal nonisolated static func loadDirectoryAndArchiveOffMain(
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
