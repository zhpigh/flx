// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Compact LZMA2-backed reactive V1 copy catalog with built-in `zh-CN` + `en` ONLY.
/// The other 27 languages are dynamically loaded & cached via `DynamicI18nPackStore`,
/// silently falling back to built-in `en` on failure or while loading (zero Chinese leaks).
public enum V1Copy {
    @MainActor @inline(never)
    public static func t(_ localeStore: GlobalLocaleStore, _ zh: String) -> String {
        _ = localeStore.dynamicPackRevision
        return resolve(code: localeStore.activeCanonicalLanguageCode, zh: zh, packStore: localeStore.packStore)
    }

    @MainActor @inline(never)
    public static func f(_ localeStore: GlobalLocaleStore, _ zh: String, _ args: String...) -> String {
        _ = localeStore.dynamicPackRevision
        var out = resolve(code: localeStore.activeCanonicalLanguageCode, zh: zh, packStore: localeStore.packStore)
        for (idx, val) in args.enumerated() {
            out = out.replacingOccurrences(of: "{\(idx)}", with: val)
        }
        return out
    }

    @inline(never)
    public static func resolve(
        code: String,
        zh: String,
        packStore: DynamicI18nPackStore = .shared
    ) -> String {
        let canon = SovereignLanguages.normalizeConcreteCode(code)
        if canon == "zh-CN" { return zh }
        if canon != "en", let dyn = packStore.v1Value(code: canon, zh: zh), !dyn.isEmpty {
            return dyn
        }
        let cat = catalog
        guard let idx = cat.keyToIndex[zh] else { return zh }
        if let enVals = cat.tables["en"], idx < enVals.count, !enVals[idx].isEmpty {
            return enVals[idx]
        }
        return zh
    }

    public static var allKeys: [String] { catalog.keys }

    public static var bundledLocaleCodes: [String] { Array(catalog.tables.keys).sorted() }

    public static let supportedConcreteCodes: [String] = SovereignLanguages.concreteSpecs.map(\.code)

    public static func containsHan(_ text: String) -> Bool {
        text.unicodeScalars.contains { sc in
            (0x4E00...0x9FFF).contains(sc.value) || (0x3400...0x4DBF).contains(sc.value)
        }
    }

    private struct DecodedV1Catalog {
        let keys: [String]
        let keyToIndex: [String: Int]
        let tables: [String: [String]]
    }

    private static let catalog: DecodedV1Catalog = {
        let text = UiCopyCatalog.v1PackedTable
        guard !text.isEmpty else { return DecodedV1Catalog(keys: [], keyToIndex: [:], tables: [:]) }
        let sections = text.split(separator: "\u{1E}", omittingEmptySubsequences: false)
        guard let keySec = sections.first else {
            return DecodedV1Catalog(keys: [], keyToIndex: [:], tables: [:])
        }
        let keys = keySec.split(separator: "\u{1F}", omittingEmptySubsequences: false).map(String.init)
        var keyToIndex: [String: Int] = [:]
        keyToIndex.reserveCapacity(keys.count)
        for (i, k) in keys.enumerated() { keyToIndex[k] = i }
        var tables: [String: [String]] = [:]
        tables.reserveCapacity(max(0, sections.count - 1))
        for sec in sections.dropFirst() {
            let fields = sec.split(separator: "\u{1F}", omittingEmptySubsequences: false)
            guard let loc = fields.first else { continue }
            var vals: [String] = []
            vals.reserveCapacity(keys.count)
            for v in fields.dropFirst() { vals.append(String(v)) }
            tables[String(loc)] = vals
        }
        return DecodedV1Catalog(keys: keys, keyToIndex: keyToIndex, tables: tables)
    }()
}
