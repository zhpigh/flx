// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Pure BCP-47 canonicalization, explicit multi-level fallback chain, RTL detection,
/// system locale detection, and `{var}` named placeholder interpolation.
public enum BCP47Resolver {
    private static let rtlPrimaryLangs: Set<String> = [
        "ae", "ar", "ckb", "dv", "fa", "he", "ks", "ps", "sd", "ug", "ur", "yi"
    ]

    /// Canonicalize a BCP-47 or POSIX locale tag matching `flx_i18n::canonicalize_bcp47`.
    public static func canonicalize(_ input: String) -> String? {
        let trimmed = input.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, trimmed.lowercased() != "system" else { return nil }
        let core = trimmed.split(whereSeparator: { $0 == "." || $0 == "@" }).first
            .map(String.init)?
            .trimmingCharacters(in: .whitespaces) ?? ""
        guard !core.isEmpty, core.uppercased() != "C", core.uppercased() != "POSIX" else {
            return nil
        }

        let rawParts = core.split(whereSeparator: { $0 == "-" || $0 == "_" }).map(String.init)
        guard !rawParts.isEmpty, rawParts.count <= 4 else { return nil }
        let primary = rawParts[0]
        guard (2...3).contains(primary.count), primary.allSatisfy(\.isASCII), primary.allSatisfy(\.isLetter) else {
            return nil
        }

        var formatted = [primary.lowercased()]
        for part in rawParts.dropFirst() {
            guard !part.isEmpty, part.allSatisfy({ $0.isASCII && ($0.isLetter || $0.isNumber) }) else {
                return nil
            }
            if part.count == 4 && part.allSatisfy(\.isLetter) {
                formatted.append(part.prefix(1).uppercased() + part.dropFirst().lowercased())
            } else if (part.count == 2 && part.allSatisfy(\.isLetter))
                        || (part.count == 3 && part.allSatisfy(\.isNumber)) {
                formatted.append(part.uppercased())
            } else if (5...8).contains(part.count) {
                formatted.append(part.lowercased())
            } else {
                return nil
            }
        }

        let joined = formatted.joined(separator: "-")
        switch joined {
        case "zh-CN", "zh-Hans-CN": return "zh-Hans"
        case "zh-SG", "zh-Hans-SG": return "zh-SG"
        case "zh-Hant-TW": return "zh-TW"
        case "zh-Hant-HK": return "zh-HK"
        case "zh-Hant-MO": return "zh-MO"
        default: return joined
        }
    }

    /// Compute explicit BCP-47 fallback chain matching `flx_i18n::fallback_chain`.
    /// Guarantees `zh-TW`/`zh-HK`/`zh-MO` -> `zh-Hant` -> `en` (NEVER `zh-Hans`).
    public static func fallbackChain(
        for tag: String,
        manifestEntry: GlobalLocaleEntry? = nil
    ) -> [String] {
        guard let canon = canonicalize(tag) else {
            return ["en"]
        }
        switch canon {
        case "zh-TW": return ["zh-TW", "zh-Hant", "en"]
        case "zh-HK": return ["zh-HK", "zh-Hant", "en"]
        case "zh-MO": return ["zh-MO", "zh-Hant", "en"]
        case "zh-Hant": return ["zh-Hant", "en"]
        case "zh-SG": return ["zh-SG", "zh-Hans", "en"]
        case "zh-Hans": return ["zh-Hans", "en"]
        case "zh": return ["zh-Hans", "en"]
        case "pt": return ["pt", "pt-BR", "en"]
        case "pt-BR": return ["pt-BR", "pt", "en"]
        case "pt-PT": return ["pt-PT", "pt", "pt-BR", "en"]
        case "es-MX": return ["es-MX", "es", "en"]
        case "es-419": return ["es-419", "es", "en"]
        case "ar-SA": return ["ar-SA", "ar", "en"]
        case "ar-EG": return ["ar-EG", "ar", "en"]
        case "nb": return ["nb", "no", "en"]
        case "nn": return ["nn", "no", "en"]
        default: break
        }

        if let manifestEntry {
            var out = [manifestEntry.code]
            for fb in manifestEntry.fallback where !out.contains(fb) {
                out.append(fb)
            }
            if !out.contains("en") {
                out.append("en")
            }
            return out
        }

        var chain = [canon]
        let parts = canon.split(separator: "-").map(String.init)
        if parts.count == 3 {
            let langScript = "\(parts[0])-\(parts[1])"
            if !chain.contains(langScript) {
                chain.append(langScript)
            }
        }
        if parts.count >= 2 {
            let primary = parts[0]
            if primary != "zh" && !chain.contains(primary) {
                chain.append(primary)
            }
        }
        if !chain.contains("en") {
            chain.append("en")
        }
        return chain
    }

    public static func direction(for tag: String, manifestEntry: GlobalLocaleEntry? = nil) -> TextDirection {
        guard let canon = canonicalize(tag) else { return .ltr }
        if let manifestEntry {
            return manifestEntry.dir
        }
        let primary = String(canon.split(separator: "-").first ?? "")
        if canon.contains("-Arab") || canon.contains("-Hebr") || rtlPrimaryLangs.contains(primary) {
            return .rtl
        }
        return .ltr
    }

    public static func detectSystemLocale(preferredLanguages: [String]) -> String {
        if let envLocale = ProcessInfo.processInfo.environment["FLX_LOCALE"],
           let canon = canonicalize(envLocale) {
            return canon
        }
        for lang in preferredLanguages {
            if let canon = canonicalize(lang) {
                return canon
            }
        }
        return "en"
    }

    public static func interpolate(_ template: String, params: [String: String]) -> String {
        var output = template
        for (key, value) in params {
            output = output.replacingOccurrences(of: "{\(key)}", with: value)
        }
        return output
    }
}
