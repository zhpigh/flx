// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Compact reactive V1 multi-language copy catalog shared by all macOS V1 views, modals,
/// Settings 6 tabs, and Menubar popover. Keyed on the canonical active language code from
/// `GlobalLocaleStore` so switching language immediately re-renders every view with zero
/// untranslated Chinese leftovers in non-Chinese locales (`en`, `ja`, `ko`, etc.).
public enum V1Copy {
    /// Resolve localized text for a V1 Chinese source string `zh`.
    @MainActor @inline(never)
    public static func t(_ localeStore: GlobalLocaleStore, _ zh: String) -> String {
        resolve(code: localeStore.activeCanonicalLanguageCode, zh: zh)
    }

    /// Resolve localized text with `{0}`, `{1}`, `{2}` positional placeholders.
    @MainActor @inline(never)
    public static func f(_ localeStore: GlobalLocaleStore, _ zh: String, _ args: String...) -> String {
        var out = resolve(code: localeStore.activeCanonicalLanguageCode, zh: zh)
        for (idx, val) in args.enumerated() {
            out = out.replacingOccurrences(of: "{\(idx)}", with: val)
        }
        return out
    }

    /// Pure lookup by canonical concrete language code (`zh-CN`, `zh-TW`, `en`, `ja`, etc.).
    @inline(never)
    public static func resolve(code: String, zh: String) -> String {
        let canon = SovereignLanguages.normalizeConcreteCode(code)
        if canon == "zh-CN" { return zh }
        guard let entry = table[zh] else { return zh }
        switch canon {
        case "zh-TW": return entry.tw.isEmpty ? zh : entry.tw
        case "ja": return entry.ja
        default: return entry.en
        }
    }

    /// All registered V1 source keys (used by automated parity & zero-CJK-leakage unit tests).
    public static var allKeys: [String] { Array(table.keys) }

    /// True if `text` contains any Han (CJK Unified Ideograph) scalar.
    public static func containsHan(_ text: String) -> Bool {
        text.unicodeScalars.contains { sc in
            (0x4E00...0x9FFF).contains(sc.value) || (0x3400...0x4DBF).contains(sc.value)
        }
    }

    private struct Entry {
        let en: String
        let ja: String
        let tw: String
    }

    private static let table: [String: Entry] = {
        var map: [String: Entry] = [:]
        map.reserveCapacity(460)
        for blob in [packedA, packedB] {
            for line in blob.split(separator: "\n", omittingEmptySubsequences: true) {
                let cols = line.split(separator: "\t", omittingEmptySubsequences: false)
                if cols.count >= 3 {
                    let tw = cols.count >= 4 ? String(cols[3]) : ""
                    map[String(cols[0])] = Entry(en: String(cols[1]), ja: String(cols[2]), tw: tw)
                }
            }
        }
        return map
    }()
}
