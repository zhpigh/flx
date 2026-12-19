// SPDX-License-Identifier: Apache-2.0

import FlxCopyBlob
import Foundation

/// Human-friendly UI copy catalog covering all 12 concrete sovereign languages
/// (`en`, `zh-Hans`, `zh-Hant`, `ja`, `ko`, `fr`, `de`, `es`, `pt`, `ru`, `ar`, `hi`).
/// Loaded lazily once from the compressed `FlxCopyBlob` payload (zero external deps,
/// zero duplicated key literals, zero emoji, zero competitor names).
public enum UiCopyCatalog {
    private struct DecodedCatalog: Sendable {
        let tables: [String: [String: String]]
        let allEnglishKeys: Set<String>
        let waveKeys: [String: Set<String>]
    }

    private static let loaded: DecodedCatalog = decodeCatalog()

    public static var allEnglishKeys: Set<String> {
        loaded.allEnglishKeys
    }

    internal static var allTablesForAudit: [String: [String: String]] {
        loaded.tables
    }

    internal static func waveKeys(for wave: String) -> Set<String> {
        loaded.waveKeys[wave] ?? []
    }

    public static func hasDirectTranslation(key: String, locale: String) -> Bool {
        loaded.tables[locale]?[key] != nil
    }

    @inline(never)
    public static func translate(key: String, chain: [String]) -> String {
        for tag in chain {
            if let template = loaded.tables[tag]?[key] { return template }
        }
        return loaded.tables["en"]?[key] ?? key
    }

    @inline(never)
    public static func translate(
        key: String,
        chain: [String],
        params: [String: String]
    ) -> String {
        let template = translate(key: key, chain: chain)
        return params.isEmpty ? template : GlobalLocaleStore.interpolate(template, params: params)
    }

    private static func decodeCatalog() -> DecodedCatalog {
        let compressed = Data(bytes: flx_ui_copy_lzma_ptr(), count: flx_ui_copy_lzma_len())
        guard let raw = BoundedLzma.decompress(compressed, maxOutputBytes: 1024 * 1024),
              let text = String(data: raw, encoding: .utf8) else {
            return DecodedCatalog(tables: [:], allEnglishKeys: [], waveKeys: [:])
        }
        let sections = text.split(separator: "\u{1E}", omittingEmptySubsequences: false)
        guard let keySec = sections.first else {
            return DecodedCatalog(tables: [:], allEnglishKeys: [], waveKeys: [:])
        }
        let keys = keySec.split(separator: "\u{1F}", omittingEmptySubsequences: false).map(String.init)
        var tables: [String: [String: String]] = [:]
        tables.reserveCapacity(max(0, sections.count - 1))
        for sec in sections.dropFirst() {
            let fields = sec.split(separator: "\u{1F}", omittingEmptySubsequences: false)
            guard let locSub = fields.first else { continue }
            var dict: [String: String] = [:]
            dict.reserveCapacity(keys.count)
            let limit = min(keys.count, fields.count - 1)
            for idx in 0..<limit {
                let v = fields[idx + 1]
                if !v.isEmpty { dict[keys[idx]] = String(v) }
            }
            tables[String(locSub)] = dict
        }

        var waveMap: [String: Set<String>] = [:]
        #if !FLX_LEAN_RELEASE
        let wComp = Data(bytes: flx_ui_copy_waves_lzma_ptr(), count: flx_ui_copy_waves_lzma_len())
        if let wRaw = BoundedLzma.decompress(wComp, maxOutputBytes: 128 * 1024),
           let wText = String(data: wRaw, encoding: .utf8) {
            for entry in wText.split(separator: "\u{1E}", omittingEmptySubsequences: true) {
                let parts = entry.split(separator: "\u{1F}", maxSplits: 1, omittingEmptySubsequences: false)
                guard parts.count == 2 else { continue }
                var set: Set<String> = []
                for idxTok in parts[1].split(separator: ",") {
                    if let idx = Int(idxTok), idx >= 0 && idx < keys.count { set.insert(keys[idx]) }
                }
                waveMap[String(parts[0])] = set
            }
        }
        #endif

        return DecodedCatalog(
            tables: tables,
            allEnglishKeys: Set(keys),
            waveKeys: waveMap
        )
    }
}

internal enum UiCopyCatalogWave11 {
    static var allEnglishKeys: Set<String> { UiCopyCatalog.waveKeys(for: "w11") }
}

internal enum UiCopyCatalogWave14 {
    static var allEnglishKeys: Set<String> { UiCopyCatalog.waveKeys(for: "w14") }
}

internal enum UiCopyCatalogWave15 {
    static var allEnglishKeys: Set<String> { UiCopyCatalog.waveKeys(for: "w15") }
}

internal enum UiCopyCatalogWave16 {
    static var allEnglishKeys: Set<String> { UiCopyCatalog.waveKeys(for: "w16") }
}

internal enum UiCopyCatalogWave3031 {
    static var allEnglishKeys: Set<String> { UiCopyCatalog.waveKeys(for: "w3031") }
}

internal enum UiCopyCatalogWave44 {
    static var allEnglishKeys: Set<String> { UiCopyCatalog.waveKeys(for: "w44") }
}

internal enum UiCopyCatalogWave45 {
    static var allEnglishKeys: Set<String> { UiCopyCatalog.waveKeys(for: "w45") }
}

internal enum UiCopyCatalogWave48 {
    static var allEnglishKeys: Set<String> { UiCopyCatalog.waveKeys(for: "w48") }
}

internal enum UiCopyCatalogWave54 {
    static var allEnglishKeys: Set<String> { UiCopyCatalog.waveKeys(for: "w54") }
}

internal enum UiCopyCatalogWave62 {
    static var allEnglishKeys: Set<String> { UiCopyCatalog.waveKeys(for: "w62") }
}

internal enum UiCopyCatalogWave67 {
    static var allEnglishKeys: Set<String> { UiCopyCatalog.waveKeys(for: "w67") }
}

internal enum UiCopyCatalogWave68 {
    static var allEnglishKeys: Set<String> { UiCopyCatalog.waveKeys(for: "w68") }
}

internal enum UiCopyCatalogWave69 {
    static var allEnglishKeys: Set<String> { UiCopyCatalog.waveKeys(for: "w69") }
}

internal enum UiCopyCatalogWave77 {
    static var allEnglishKeys: Set<String> { UiCopyCatalog.waveKeys(for: "w77") }
}

internal enum UiCopyCatalogWave78 {
    static var allEnglishKeys: Set<String> { UiCopyCatalog.waveKeys(for: "w78") }
}

internal enum UiCopyCatalogWave81 {
    static var allEnglishKeys: Set<String> { UiCopyCatalog.waveKeys(for: "w81") }
}

internal enum UiCopyCatalogWave83 {
    static var allEnglishKeys: Set<String> { UiCopyCatalog.waveKeys(for: "w83") }
}

internal enum UiCopyCatalogWave84 {
    static var allEnglishKeys: Set<String> { UiCopyCatalog.waveKeys(for: "w84") }
}

internal enum UiCopyCatalogWave87 {
    static var allEnglishKeys: Set<String> { UiCopyCatalog.waveKeys(for: "w87") }
}
