// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 77 industrial-strength cleaning helpers for `NodeDisplayFormatter`:
/// - Strips decorative non-region emojis (white/black flags, globes, bolts, VS16/ZWJ)
/// - Strips paired and broken single-sided bracket domain tags (`[www.v2nodes.com]`, `www.v2nodes.com]`, `[foo.bar]`)
/// - Strips bare domain tokens (`*.com`, `*.net`, `*.org`, `*.io`, `*.lol`, etc.)
/// - Strips proxy protocol prefixes (`ss-`, `ssr-`, `vmess-`, `vless-`, `trojan-`, `hy2-`, `hysteria2-`, `tuic-`, `anytls-`, `wg-`)
/// - Extracts standalone/hyphen-wrapped ISO-2 country codes (`NL-1614`, `-US-`, `UK-07`) for localized region mapping
/// - Humanizes bare-domain subscription titles (`resourcemap.lol` -> `Resourcemap`)
extension NodeDisplayFormatter {
    static let protocolPrefixes: [String] = [
        "hysteria2-", "wireguard-", "hysteria-", "shadowsocks-",
        "anytls-", "trojan-", "socks5-", "vless-", "vmess-",
        "socks-", "tuic-", "hy2-", "ssr-", "ss-", "wg-"
    ]

    static let commonDomainTlds: Set<String> = [
        "com", "net", "org", "io", "co", "cc", "me", "tv", "pro", "dev", "app",
        "xyz", "top", "vip", "lol", "icu", "club", "shop", "site", "info", "biz",
        "cloud", "online", "store", "tech", "link", "live", "work", "page", "run",
        "gg", "ai", "uk", "de", "nl", "jp", "sg", "hk", "tw", "us", "ca", "au", "fr", "kr", "cn"
    ]

    static let isoRegionCodes: Set<String> = [
        "AE", "AR", "AT", "AU", "BE", "BG", "BR", "CA", "CH", "CL", "CN", "CO", "CZ",
        "DE", "DK", "EE", "EG", "ES", "FI", "FR", "GB", "GR", "HK", "HU", "ID", "IE",
        "IL", "IN", "IS", "IT", "JP", "KR", "KZ", "LT", "LU", "LV", "MO", "MX", "MY",
        "NG", "NL", "NO", "NZ", "PE", "PH", "PK", "PL", "PT", "RO", "RU", "SA", "SE",
        "SG", "SK", "TH", "TR", "TW", "UA", "UK", "US", "VN", "ZA"
    ]

    static func containsDecorativeEmoji(_ raw: String) -> Bool {
        for scalar in raw.unicodeScalars {
            if isDecorativeEmojiScalar(scalar.value) { return true }
        }
        return false
    }

    static func isDecorativeEmojiScalar(_ v: UInt32) -> Bool {
        (0x1F300...0x1FAFF).contains(v)
            || (0x2600...0x27BF).contains(v)
            || v == 0xFE0F
            || v == 0x200D
            || v == 0x20E3
    }

    static func stripAllFlagsAndDecorativeEmojis(from raw: String) -> String {
        var out = String.UnicodeScalarView()
        let scalars = Array(raw.unicodeScalars)
        var i = 0
        while i < scalars.count {
            let v = scalars[i].value
            if i + 1 < scalars.count,
               (0x1F1E6...0x1F1FF).contains(v),
               (0x1F1E6...0x1F1FF).contains(scalars[i + 1].value) {
                if let last = out.last, last != " " { out.append(" ") }
                i += 2
                continue
            }
            if isDecorativeEmojiScalar(v) {
                if let last = out.last, last != " " { out.append(" ") }
                i += 1
                continue
            }
            out.append(scalars[i])
            i += 1
        }
        return String(out).trimmingCharacters(in: .whitespacesAndNewlines)
    }

    static func containsBracketedOrBrokenDomain(_ raw: String) -> Bool {
        if raw.contains("[") || raw.contains("]") { return true }
        for piece in raw.split(whereSeparator: \.isWhitespace) {
            if isBareDomainToken(String(piece)) { return true }
        }
        return false
    }

    static func isBareDomainToken(_ rawToken: String) -> Bool {
        let trimmed = rawToken.trimmingCharacters(in: CharacterSet(charactersIn: "()[]{}（）【】<>\"'`,;:"))
        let lower = trimmed.lowercased()
        guard !lower.isEmpty, lower.contains("."), lower.allSatisfy({ $0.isASCII }) else { return false }
        let host = String(lower.prefix { $0 != "/" && $0 != "?" && $0 != ":" })
        let parts = host.split(separator: ".", omittingEmptySubsequences: false)
        guard parts.count >= 2 else { return false }
        for label in parts {
            guard !label.isEmpty,
                  label.allSatisfy({ $0.isLetter || $0.isNumber || $0 == "-" }) else {
                return false
            }
        }
        guard let tld = parts.last.map(String.init),
              tld.count >= 2, tld.count <= 8,
              tld.allSatisfy({ $0.isLetter }) else {
            return false
        }
        if commonDomainTlds.contains(tld) { return true }
        let wasBracketed = rawToken.contains("[") || rawToken.contains("]")
            || rawToken.contains("【") || rawToken.contains("】")
        return wasBracketed
    }

    static func containsProtocolPrefix(_ raw: String) -> Bool {
        for piece in raw.split(whereSeparator: \.isWhitespace) {
            let lower = String(piece).trimmingCharacters(in: CharacterSet(charactersIn: "()[]{}（）【】")).lowercased()
            for prefix in protocolPrefixes where lower.hasPrefix(prefix) {
                return true
            }
        }
        return false
    }

    static func stripProtocolPrefix(from token: String) -> String {
        var current = token
        var changed = true
        while changed {
            changed = false
            let lower = current.lowercased()
            for prefix in protocolPrefixes where lower.hasPrefix(prefix) {
                current = String(current.dropFirst(prefix.count))
                changed = true
                break
            }
        }
        return current
    }

    /// Parses a pure ISO-2 country code + optional numeric suffix (e.g. `NL-1614`, `-US-01`, `UK 07`, `JP`).
    /// Deliberately leaves multi-word human labels like `HK-Fast` or `SG-Direct-02` untouched.
    static func extractIsoRegionAndIndex(from raw: String) -> (code: String, index: Int?)? {
        let cleaned = raw.trimmingCharacters(
            in: CharacterSet.whitespacesAndNewlines.union(CharacterSet(charactersIn: "-–—·|:/()[]（）【】_"))
        )
        guard !cleaned.isEmpty else { return nil }
        let parts = cleaned
            .split(whereSeparator: { $0 == "-" || $0 == "_" || $0 == " " || $0 == "#" || $0 == "·" })
            .map(String.init)
            .filter { !$0.isEmpty }
        guard !parts.isEmpty, parts.count <= 2 else { return nil }

        let firstUpper = parts[0].uppercased()
        guard firstUpper.count == 2,
              firstUpper.allSatisfy({ $0.isASCII && $0.isLetter }),
              isoRegionCodes.contains(firstUpper) else {
            return nil
        }
        let normalizedCode = firstUpper == "UK" ? "GB" : firstUpper
        if parts.count == 1 {
            return (normalizedCode, nil)
        }
        let second = parts[1]
        guard second.allSatisfy({ $0.isASCII && $0.isNumber }), let num = Int(second), num > 0 else {
            return nil
        }
        return (normalizedCode, num)
    }

    /// Humanizes a subscription group title for headers & detail views:
    /// - Clean names (`亚洲专线`, `欧美节点`, `手动导入`) stay verbatim.
    /// - Bare domains (`resourcemap.lol`, `www.v2nodes.com`, `eu-backup.net`) strip redundant TLD/www prefix -> `Resourcemap`.
    /// - Raw or masked URLs (`https://a*******9.com`) fall back to localized `"订阅节点"` / `"Subscription"`.
    @MainActor
    public static func humanizedSubscriptionTitle(
        _ rawTitle: String,
        localeStore: GlobalLocaleStore
    ) -> String {
        let trimmed = rawTitle.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return localeStore.ui("nodes.sub_fallback_title") }
        let noEmoji = stripAllFlagsAndDecorativeEmojis(from: trimmed)
        if noEmoji.isEmpty || containsUrlOrMaskedHost(noEmoji) {
            return localeStore.ui("nodes.sub_fallback_title")
        }
        if isBareDomainToken(noEmoji) {
            let host = noEmoji
                .trimmingCharacters(in: CharacterSet(charactersIn: "()[]{}（）【】"))
                .lowercased()
            var labels = host.split(separator: ".").map(String.init)
            if labels.count >= 3, labels[0] == "www" || labels[0] == "sub" || labels[0] == "api" {
                labels.removeFirst()
            }
            if labels.count >= 2 {
                labels.removeLast()
            }
            let stem = labels.joined(separator: " ").replacingOccurrences(of: "-", with: " ").trimmingCharacters(in: .whitespaces)
            if !stem.isEmpty {
                return stem.prefix(1).uppercased() + stem.dropFirst()
            }
            return localeStore.ui("nodes.sub_fallback_title")
        }
        return noEmoji
    }
}
