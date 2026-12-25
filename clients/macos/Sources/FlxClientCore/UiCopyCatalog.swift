// SPDX-License-Identifier: Apache-2.0

import FlxCopyBlob
import Foundation

/// Human-friendly UI copy catalog covering all 12 concrete sovereign languages
/// (`en`, `zh-Hans`, `zh-Hant`, `ja`, `ko`, `fr`, `de`, `es`, `pt`, `ru`, `ar`, `hi`).
/// Loaded lazily once from the compressed `FlxCopyBlob` payload (zero external deps,
/// zero duplicated key literals, zero emoji, zero competitor names).
public enum UiCopyCatalog {
    private struct DecodedCatalog: Sendable {
        let keys: [String]
        let keyToIndex: [String: Int]
        let indexedTables: [String: [String]]
        let staticTables: [String]
        let v1TableText: String
        #if !FLX_LEAN_RELEASE
        let allEnglishKeys: Set<String>
        let waveKeys: [String: Set<String>]
        #endif
    }

    internal static func staticTable(_ index: Int) -> String {
        let t = loaded.staticTables
        return index >= 0 && index < t.count ? t[index] : ""
    }

    internal static var v1PackedTable: String { loaded.v1TableText }

    private static let loaded: DecodedCatalog = decodeCatalog()

    public static var bundledLocaleCodes: [String] { Array(loaded.indexedTables.keys).sorted() }

    #if !FLX_LEAN_RELEASE
    public static var allEnglishKeys: Set<String> {
        loaded.allEnglishKeys
    }

    private static let auditRepoPacks: [String: [String: String]] = {
        var out: [String: [String: String]] = [:]
        for spec in SovereignLanguages.concreteSpecs where !DynamicI18nPackStore.isBuiltin(spec.code) {
            if let pack = DynamicI18nPackStore.loadRepoPackForAudit(code: spec.code) {
                out[spec.code] = pack.ui
                if spec.code == "zh-TW" { out["zh-Hant"] = pack.ui }
            }
        }
        return out
    }()

    private static var allowDebugAuditPackLookup: Bool {
        let env = ProcessInfo.processInfo.environment
        return env["FLX_I18N_PACK_BASE_URL"] == nil && env["FLX_I18N_CACHE_DIR"] == nil
    }

    internal static var allTablesForAudit: [String: [String: String]] {
        var out: [String: [String: String]] = [:]
        for (loc, vals) in loaded.indexedTables {
            var d: [String: String] = [:]
            d.reserveCapacity(vals.count)
            for idx in 0..<min(loaded.keys.count, vals.count) where !vals[idx].isEmpty {
                d[loaded.keys[idx]] = vals[idx]
            }
            out[loc] = d
        }
        for loc in ["zh-Hant", "ja", "de", "ar", "ko", "fr", "es", "pt", "ru", "hi"] {
            if let dict = auditRepoPacks[loc] { out[loc] = dict }
        }
        return out
    }

    internal static func waveKeys(for wave: String) -> Set<String> {
        loaded.waveKeys[wave] ?? []
    }
    #endif

    public static func hasDirectTranslation(key: String, locale: String) -> Bool {
        if let idx = loaded.keyToIndex[key], let arr = loaded.indexedTables[locale], idx < arr.count, !arr[idx].isEmpty {
            return true
        }
        #if !FLX_LEAN_RELEASE
        if let v = auditRepoPacks[locale]?[key], !v.isEmpty { return true }
        #endif
        return false
    }

    @inline(never)
    public static func translate(
        id: Int,
        chain: [String],
        packStore: DynamicI18nPackStore = .shared
    ) -> String {
        guard id >= 0 && id < loaded.keys.count else { return "" }
        let key = loaded.keys[id]
        for tag in chain {
            if let arr = loaded.indexedTables[tag], id < arr.count {
                let v = arr[id]
                if !v.isEmpty { return v }
            }
            let canon = SovereignLanguages.normalizeStandardCode(tag)
            if canon != "system" && !DynamicI18nPackStore.isBuiltin(canon) {
                if let dyn = packStore.uiValue(code: canon, key: key), !dyn.isEmpty {
                    return dyn
                }
                #if !FLX_LEAN_RELEASE
                if packStore === DynamicI18nPackStore.shared && allowDebugAuditPackLookup,
                   let auditVal = auditRepoPacks[tag]?[key] ?? auditRepoPacks[canon]?[key], !auditVal.isEmpty {
                    return auditVal
                }
                #endif
            }
        }
        if let en = loaded.indexedTables["en"], id < en.count, !en[id].isEmpty { return en[id] }
        return key
    }

    @inline(never)
    public static func translate(
        id: Int,
        chain: [String],
        params: [String: String],
        packStore: DynamicI18nPackStore = .shared
    ) -> String {
        let template = translate(id: id, chain: chain, packStore: packStore)
        return params.isEmpty ? template : GlobalLocaleStore.interpolate(template, params: params)
    }

    @inline(never)
    public static func translate(
        key: String,
        chain: [String],
        packStore: DynamicI18nPackStore = .shared
    ) -> String {
        guard let idx = loaded.keyToIndex[key] else { return key }
        return translate(id: idx, chain: chain, packStore: packStore)
    }

    @inline(never)
    public static func translate(
        key: String,
        chain: [String],
        params: [String: String],
        packStore: DynamicI18nPackStore = .shared
    ) -> String {
        let template = translate(key: key, chain: chain, packStore: packStore)
        return params.isEmpty ? template : GlobalLocaleStore.interpolate(template, params: params)
    }

    private static func decodeCatalog() -> DecodedCatalog {
        let compressed = Data(bytes: flx_ui_copy_lzma_ptr(), count: flx_ui_copy_lzma_len())
        guard let raw = BoundedLzma.decompress(compressed, maxOutputBytes: 1024 * 1024),
              let text = String(data: raw, encoding: .utf8) else {
            #if FLX_LEAN_RELEASE
            return DecodedCatalog(keys: [], keyToIndex: [:], indexedTables: [:], staticTables: [], v1TableText: "")
            #else
            return DecodedCatalog(keys: [], keyToIndex: [:], indexedTables: [:], staticTables: [], v1TableText: "", allEnglishKeys: [], waveKeys: [:])
            #endif
        }
        let uiAndV1 = text.split(separator: "\u{1C}", maxSplits: 1, omittingEmptySubsequences: false)
        let uiText = uiAndV1.first ?? Substring()
        let v1TableText = uiAndV1.count > 1 ? String(uiAndV1[1]) : ""
        let mainAndTables = uiText.split(separator: "\u{1D}", maxSplits: 1, omittingEmptySubsequences: false)
        let mainText = mainAndTables.first ?? Substring()
        let staticTables: [String] = mainAndTables.count > 1
            ? mainAndTables[1].split(separator: "\u{1F}", omittingEmptySubsequences: false).map(String.init)
            : []
        let sections = mainText.split(separator: "\u{1E}", omittingEmptySubsequences: false)
        guard let keySec = sections.first else {
            #if FLX_LEAN_RELEASE
            return DecodedCatalog(keys: [], keyToIndex: [:], indexedTables: [:], staticTables: staticTables, v1TableText: v1TableText)
            #else
            return DecodedCatalog(keys: [], keyToIndex: [:], indexedTables: [:], staticTables: staticTables, v1TableText: v1TableText, allEnglishKeys: [], waveKeys: [:])
            #endif
        }
        var keys: [String] = []
        var prevKey = ""
        for rawTok in keySec.split(separator: "\u{1F}", omittingEmptySubsequences: false) {
            let s = String(rawTok)
            if let colon = s.firstIndex(of: ":"), let n = Int(s[..<colon]), n <= prevKey.count {
                let full = String(prevKey.prefix(n)) + s[s.index(after: colon)...]
                keys.append(full); prevKey = full
            } else {
                keys.append(s); prevKey = s
            }
        }
        var keyToIndex: [String: Int] = [:]
        keyToIndex.reserveCapacity(keys.count)
        for (i, k) in keys.enumerated() { keyToIndex[k] = i }
        var indexedTables: [String: [String]] = [:]
        indexedTables.reserveCapacity(max(0, sections.count - 1))
        for sec in sections.dropFirst() {
            let fields = sec.split(separator: "\u{1F}", omittingEmptySubsequences: false)
            guard let locSub = fields.first else { continue }
            var vals: [String] = []
            vals.reserveCapacity(keys.count)
            let limit = min(keys.count, fields.count - 1)
            for idx in 0..<limit { vals.append(String(fields[idx + 1])) }
            indexedTables[String(locSub)] = vals
        }

        #if !FLX_LEAN_RELEASE
        var waveMap: [String: Set<String>] = [:]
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
        return DecodedCatalog(
            keys: keys,
            keyToIndex: keyToIndex,
            indexedTables: indexedTables,
            staticTables: staticTables,
            v1TableText: v1TableText,
            allEnglishKeys: Set(keys),
            waveKeys: waveMap
        )
        #else
        return DecodedCatalog(keys: keys, keyToIndex: keyToIndex, indexedTables: indexedTables, staticTables: staticTables, v1TableText: v1TableText)
        #endif
    }
}

#if !FLX_LEAN_RELEASE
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

internal enum UiCopyCatalogWave89 {
    static var allEnglishKeys: Set<String> { UiCopyCatalog.waveKeys(for: "w89") }
}

internal enum UiCopyCatalogWave90 {
    static var allEnglishKeys: Set<String> { UiCopyCatalog.waveKeys(for: "w90") }
}
#endif
