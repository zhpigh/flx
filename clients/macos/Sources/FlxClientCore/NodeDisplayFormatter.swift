// SPDX-License-Identifier: Apache-2.0

import Foundation

public extension AppPage {
    /// Clean, non-duplicated primary left-rail destinations for `MainControlWindow`.
    /// V1 ships the 3 primary nav items (`首页`, `代理` [节点 | 规则], `组网`) + bottom `反馈` & pushed `设置`.
    static let sidebarPrimaryPages: [AppPage] = [.home, .connect, .devices]
    static let v2SidebarPrimaryPages: [AppPage] = [.home, .connect, .rules, .devices]
}

/// Humanizes raw outbound node names so users never see raw URLs, masked hosts,
/// `@shadowsockskeys` / email garbage, random UUIDs, or dry `Node #1` placeholders.
public enum NodeDisplayFormatter {
    private static let urlSchemes: [String] = _flxArr("https://,http://,vless://,vmess://,trojan://,ss://,ssr://,hysteria2://,hysteria://,hy2://,tuic://,anytls://,socks5://,socks://,wg://,wireguard://,flx://")
    private static let genericPlaceholderPrefixes: [String] = _flxArr("节点,節點,node,server,proxy")

    private static let wrapperChars = CharacterSet(charactersIn: "()[]{}（）【】<>\"'`,;:")
    private static let trimEdgeChars = CharacterSet.whitespacesAndNewlines
        .union(CharacterSet(charactersIn: "-–—·|:/()[]（）【】_"))

    /// Returns true if `raw` contains an HTTP/proxy URL, `[REDACTED]` marker, or masked domain (`a*******9.com`).
    public static func containsUrlOrMaskedHost(_ raw: String) -> Bool {
        let rawUtf8 = raw.utf8
        guard !rawUtf8.isEmpty,
              rawUtf8.contains(0x5B) || rawUtf8.contains(0x3A) || rawUtf8.contains(0x2A) || rawUtf8.contains(0x2E) else {
            return false
        }
        let lower = _flxTrimLow(raw)
        guard !lower.isEmpty else { return false }
        let utf8 = lower.utf8
        if utf8.contains(0x5B), lower.contains("[redacted]") { return true }
        if utf8.contains(0x3A) {
            for scheme in urlSchemes where lower.contains(scheme) {
                return true
            }
        }
        for piece in lower.split(whereSeparator: \.isWhitespace) {
            let token = String(piece).trimmingCharacters(in: wrapperChars)
            if isMaskedOrUrlToken(token) {
                return true
            }
        }
        return false
    }

    /// Returns true if `raw` is noisy (URL, masked host, bare/bracketed domain, protocol prefix,
    /// `@handle`/email, emoji/flag, ISO-2 code+digits, generic `节点 #1`, or random ID).
    public static func containsNoiseOrPlaceholder(_ raw: String) -> Bool {
        let trimmed = _flxTrim(raw)
        guard !trimmed.isEmpty else { return true }
        if containsUrlOrMaskedHost(trimmed) { return true }
        if trimmed.utf8.contains(0x40) { return true }
        if containsRegionalIndicatorFlag(trimmed) || containsDecorativeEmoji(trimmed) { return true }
        if containsBracketedOrBrokenDomain(trimmed) || containsProtocolPrefix(trimmed) { return true }
        if extractIsoRegionAndIndex(from: trimmed) != nil { return true }
        if isGenericNodePlaceholder(trimmed) { return true }
        if isPureNumeric(trimmed) || isRandomIdToken(trimmed) { return true }
        return false
    }

    /// Extracts a positive numeric tag like `#1` or `#12` if present.
    public static func extractTrailingIndex(from raw: String) -> Int? {
        let chars = Array(raw)
        var i = chars.count - 1
        while i >= 0 {
            if chars[i] == "#" {
                var j = i + 1
                var digits = ""
                while j < chars.count && chars[j].isASCII && chars[j].isNumber {
                    digits.append(chars[j])
                    j += 1
                }
                if let val = Int(digits), val > 0 {
                    return val
                }
            }
            i -= 1
        }
        return nil
    }

    /// Produces a clean, human-readable label for any outbound node.
    /// - Clean region/route names (e.g. `日本东京 01`, `SG-Direct-02`) are preserved.
    /// - Raw/masked URLs, `11@shadowsockskeys`, `@gmail.com`, UUIDs, and dry `节点 #1` are cleaned
    ///   or replaced with friendly localized `Preferred Route 1` / `Backup Route 2` labels.
    @MainActor
    public static func humanizedNodeLabel(
        rawName: String,
        group: String? = nil,
        protocolName: String? = nil,
        fallbackIndex: Int? = nil,
        localeStore: GlobalLocaleStore
    ) -> String {
        let trimmed = _flxTrim(rawName)
        let lower = _flxLow(trimmed)
        if lower == "direct" {
            return localeStore.ui(_Uk.mode_direct)
        }
        if !trimmed.isEmpty && !containsNoiseOrPlaceholder(trimmed) {
            return trimmed
        }

        let flagRegion = extractFlagRegionCode(from: trimmed)
        let strippedFlags = stripAllFlagsAndDecorativeEmojis(from: trimmed)
        let explicitIndex = extractTrailingIndex(from: strippedFlags) ?? extractPlaceholderIndex(from: strippedFlags)
        let cleaned = isGenericNodePlaceholder(strippedFlags) ? "" : stripNoisyTokens(from: strippedFlags)

        if let iso = extractIsoRegionAndIndex(from: cleaned),
           let regionName = localizedRegionName(for: iso.code, localeStore: localeStore) {
            if let num = iso.index ?? explicitIndex, num > 0 {
                return "\(regionName) \(num)"
            }
            return regionName
        }

        if !cleaned.isEmpty && !isPureNumeric(cleaned) && !isGenericNodePlaceholder(cleaned) {
            if let num = explicitIndex, !cleaned.contains("#\(num)") && !cleaned.hasSuffix(" \(num)") {
                return "\(cleaned) #\(num)"
            }
            return cleaned
        }

        if let regionCode = flagRegion,
           let regionName = localizedRegionName(for: regionCode, localeStore: localeStore) {
            let flagNum = explicitIndex
                ?? extractNumericOnly(from: cleaned)
                ?? extractAtPrefixIndex(from: strippedFlags)
            if let num = flagNum, num > 0 {
                return "\(regionName) \(num)"
            }
            return regionName
        }

        let resolvedIndex = explicitIndex ?? fallbackIndex
        if let rawGroup = group?.trimmingCharacters(in: .whitespacesAndNewlines),
           !rawGroup.isEmpty,
           !containsNoiseOrPlaceholder(rawGroup) {
            if let idx = resolvedIndex, idx > 0 {
                return "\(rawGroup) #\(idx)"
            }
            return rawGroup
        }

        if let idx = resolvedIndex, idx > 0 {
            return localeStore.ui(_Uk.home_route_preferred_numbered, "index", "\(idx)")
        }

        if let proto = cleanProtocolBadge(protocolName) {
            return "\(proto) \(localeStore.ui(_Uk.home_route_generic))"
        }
        return localeStore.ui(_Uk.home_route_generic)
    }

    @MainActor
    public static func humanizedNodeLabel(
        for node: OutboundNode,
        fallbackIndex: Int? = nil,
        localeStore: GlobalLocaleStore
    ) -> String {
        humanizedNodeLabel(
            rawName: node.name,
            group: node.group,
            protocolName: node.protocolName,
            fallbackIndex: fallbackIndex,
            localeStore: localeStore
        )
    }

    private static func isMaskedOrUrlToken(_ lowerToken: String) -> Bool {
        guard !lowerToken.isEmpty else { return false }
        let utf8 = lowerToken.utf8
        if utf8.contains(0x5B), lowerToken.contains("[redacted]") { return true }
        if utf8.contains(0x3A) {
            for scheme in urlSchemes where lowerToken.contains(scheme) {
                return true
            }
        }
        let hasStar = utf8.contains(0x2A)
        let hasDot = utf8.contains(0x2E)
        if hasStar && lowerToken.contains("**") { return true }
        if hasStar && hasDot { return true }
        if hasDot && (utf8.contains(0x2F) || utf8.contains(0x3F)) {
            let asciiHost = lowerToken.prefix { $0 != "/" && $0 != "?" }
            if !asciiHost.isEmpty && asciiHost.allSatisfy({ $0.isASCII }) {
                return true
            }
        }
        return false
    }

    private static func stripNoisyTokens(from raw: String) -> String {
        var kept: [String] = []
        for piece in raw.split(whereSeparator: \.isWhitespace) {
            let token = String(piece)
            let stripped = token.trimmingCharacters(in: wrapperChars)
            let lower = _flxLow(stripped)
            if stripped.isEmpty
                || isMaskedOrUrlToken(lower)
                || isBareDomainToken(token)
                || isPureIndexToken(stripped)
                || isRandomIdToken(stripped) {
                continue
            }
            if let atIdx = stripped.firstIndex(of: "@") {
                let prefix = String(stripped[..<atIdx]).trimmingCharacters(in: trimEdgeChars)
                let suffix = String(stripped[stripped.index(after: atIdx)...])
                // Drop email addresses (`user@gmail.com`) and meaningless numeric/random prefixes (`11@shadowsockskeys`)
                if suffix.contains(".") || prefix.isEmpty || isPureNumeric(prefix) || isRandomIdToken(prefix) || isGenericNodePlaceholder(prefix) {
                    continue
                }
                let cleanedPrefix = stripProtocolPrefix(from: prefix).trimmingCharacters(in: trimEdgeChars)
                if !cleanedPrefix.isEmpty { kept.append(cleanedPrefix) }
                continue
            }
            let withoutProto = stripProtocolPrefix(from: stripped)
                .trimmingCharacters(in: CharacterSet(charactersIn: "[]（）【】"))
                .trimmingCharacters(in: trimEdgeChars)
            if withoutProto.isEmpty || isPureIndexToken(withoutProto) || isBareDomainToken(withoutProto) {
                continue
            }
            kept.append(withoutProto)
        }
        return kept.joined(separator: " ").trimmingCharacters(in: trimEdgeChars)
    }

    private static func isGenericNodePlaceholder(_ raw: String) -> Bool {
        guard let first = raw.utf8.first else { return false }
        // Fast reject: only trimmed strings starting with whitespace, n/N/s/S/p/P, or CJK 节(0xE8)/節(0xE7) can match.
        if first >= 0x21 && first < 0x80 && first != 0x6E && first != 0x4E && first != 0x73 && first != 0x53 && first != 0x70 && first != 0x50 {
            return false
        }
        let lower = _flxTrimLow(raw)
        for prefix in genericPlaceholderPrefixes where lower.hasPrefix(prefix) {
            let tail = String(lower.dropFirst(prefix.count))
                .trimmingCharacters(in: CharacterSet.whitespacesAndNewlines.union(CharacterSet(charactersIn: "#-_:")))
            if tail.isEmpty || tail.allSatisfy({ $0.isASCII && $0.isNumber }) {
                return true
            }
        }
        return false
    }

    private static func extractPlaceholderIndex(from raw: String) -> Int? {
        guard isGenericNodePlaceholder(raw) else { return nil }
        let digits = raw.filter { $0.isASCII && $0.isNumber }
        guard let val = Int(digits), val > 0 else { return nil }
        return val
    }

    private static func isPureNumeric(_ token: String) -> Bool {
        if token.utf8.contains(where: { ($0 >= 0x41 && $0 <= 0x5A) || ($0 >= 0x61 && $0 <= 0x7A) || $0 >= 0xE4 }) {
            return false
        }
        let s = token.trimmingCharacters(in: trimEdgeChars)
        return !s.isEmpty && s.allSatisfy { $0.isASCII && $0.isNumber }
    }

    private static func isRandomIdToken(_ token: String) -> Bool {
        guard token.utf8.count >= 16, token.utf8.allSatisfy({ $0 < 0x80 }) else { return false }
        let s = token.trimmingCharacters(in: wrapperChars)
        guard s.count >= 16 else { return false }
        let hexChars = CharacterSet(charactersIn: "0123456789abcdefABCDEF-")
        if s.unicodeScalars.allSatisfy({ hexChars.contains($0) }) {
            return true
        }
        // Long unspaced mixed alphanumeric hash without common separators
        if s.count >= 24 && s.allSatisfy({ $0.isLetter || $0.isNumber }) {
            let hasDigit = s.contains(where: \.isNumber)
            let hasLetter = s.contains(where: \.isLetter)
            return hasDigit && hasLetter
        }
        return false
    }

    private static func isPureIndexToken(_ token: String) -> Bool {
        guard token.hasPrefix("#"), token.count > 1 else { return false }
        return token.dropFirst().allSatisfy { $0.isASCII && $0.isNumber }
    }

    /// Decodes the first ISO 3166-1 alpha-2 country code from a Unicode Regional Indicator flag pair.
    public static func extractFlagRegionCode(from raw: String) -> String? {
        var prev: UInt32 = 0
        for scalar in raw.unicodeScalars {
            let v = scalar.value
            if v >= 0x1F1E6 && v <= 0x1F1FF {
                if prev >= 0x1F1E6 && prev <= 0x1F1FF,
                   let sa = UnicodeScalar(0x41 + (prev - 0x1F1E6)),
                   let sb = UnicodeScalar(0x41 + (v - 0x1F1E6)) {
                    return "\(Character(sa))\(Character(sb))"
                }
                prev = v
            } else {
                prev = 0
            }
        }
        return nil
    }

    private static func containsRegionalIndicatorFlag(_ raw: String) -> Bool { extractFlagRegionCode(from: raw) != nil }

    @MainActor
    private static func localizedRegionName(for code: String, localeStore: GlobalLocaleStore) -> String? {
        let key = "region.\(_flxLow(code))"
        if UiCopyCatalog.hasDirectTranslation(key: key, locale: "en") {
            let translated = localeStore.ui(key).trimmingCharacters(in: .whitespacesAndNewlines)
            if !translated.isEmpty && translated != key { return translated }
        }
        if let name = Locale(identifier: localeStore.activeLocale).localizedString(forRegionCode: code)?
            .trimmingCharacters(in: .whitespacesAndNewlines),
           !name.isEmpty, name.caseInsensitiveCompare(code) != .orderedSame {
            return name
        }
        return nil
    }

    private static func extractNumericOnly(from raw: String) -> Int? {
        let s = raw.trimmingCharacters(in: trimEdgeChars)
        guard !s.isEmpty, s.allSatisfy({ $0.isASCII && $0.isNumber }), let val = Int(s), val > 0 else { return nil }
        return val
    }

    private static func extractAtPrefixIndex(from raw: String) -> Int? {
        for piece in raw.split(whereSeparator: \.isWhitespace) {
            let stripped = String(piece).trimmingCharacters(in: wrapperChars)
            guard let atIdx = stripped.firstIndex(of: "@") else { continue }
            if let val = extractNumericOnly(from: String(stripped[..<atIdx])) { return val }
        }
        return nil
    }

    private static func cleanProtocolBadge(_ raw: String?) -> String? {
        guard let raw else { return nil }
        let lower = _flxTrimLow(raw)
        guard !lower.isEmpty, lower != "direct", lower != "reject", lower != "unknown" else { return nil }
        switch lower {
        case "hysteria2", "hy2": return "HY2"
        case "shadowsocks", "ss": return "SS"
        case "wireguard", "wg": return "WG"
        default: return lower.uppercased()
        }
    }
}

@MainActor
public extension AppViewModel {
    /// Human-friendly display label for a node (never exposes raw/masked URLs or `@` garbage).
    /// Uses O(1) cached lookup on `v1State.nodeCache` so rendering 500+ nodes stays sub-millisecond.
    func humanizedNodeLabel(_ node: OutboundNode) -> String {
        v1State.nodeCache.humanizedLabel(for: node, locale: localeStore.activeLocale, from: nodes) { idx in
            NodeDisplayFormatter.humanizedNodeLabel(for: node, fallbackIndex: idx, localeStore: localeStore)
        }
    }

    /// Human-friendly display label for a raw outbound identifier string.
    func humanizedNodeLabel(forOutboundName rawName: String) -> String {
        if let matched = nodes.first(where: { $0.name == rawName }) { return humanizedNodeLabel(matched) }
        return NodeDisplayFormatter.humanizedNodeLabel(rawName: rawName, group: nil, protocolName: nil, fallbackIndex: nil, localeStore: localeStore)
    }

    /// Top 4 routable low-latency nodes for Home one-click quick switching
    /// (excludes info placeholders & `.ruleOnly`; guarantees active concrete exit is included).
    var homeQuickSwitchNodes: [OutboundNode] {
        let eligible = routableUserNodes.filter { overridePolicy(for: $0.name) != .ruleOnly }
        guard !eligible.isEmpty else { return [] }
        var indexed: [(offset: Int, node: OutboundNode, tier: Int, rtt: UInt64)] = []
        indexed.reserveCapacity(eligible.count)
        for (idx, node) in eligible.enumerated() {
            if let rtt = latencyByNode[node.name] ?? node.lastRttMs, rtt > 0, !latencyFailedNodes.contains(node.name) {
                indexed.append((idx, node, 0, rtt))
            } else if latencyFailedNodes.contains(node.name) {
                indexed.append((idx, node, 2, UInt64.max))
            } else {
                indexed.append((idx, node, 1, UInt64.max))
            }
        }
        indexed.sort { lhs, rhs in
            if lhs.tier != rhs.tier { return lhs.tier < rhs.tier }
            if lhs.rtt != rhs.rtt { return lhs.rtt < rhs.rtt }
            return lhs.offset < rhs.offset
        }
        var top = Array(indexed.prefix(4).map(\.node))
        if let active = effectiveDefaultExitNode, !active.isBuiltin, !active.isInfoPlaceholder,
           overridePolicy(for: active.name) != .ruleOnly, !top.contains(where: { $0.name == active.name }) {
            if top.count >= 4 { top[3] = active } else { top.append(active) }
        }
        return top
    }
}
