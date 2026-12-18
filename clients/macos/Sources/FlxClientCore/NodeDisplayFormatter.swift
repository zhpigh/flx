// SPDX-License-Identifier: Apache-2.0

import Foundation

public extension AppPage {
    /// Clean, non-duplicated primary left-rail destinations for `MainControlWindow`.
    /// AI configuration lives exclusively in Settings -> AI & Models; operational logs live in
    /// Settings -> Advanced -> Activity Log; live traffic streams live in the Live Connections sheet.
    static let sidebarPrimaryPages: [AppPage] = [.home, .connect, .rules, .devices]
}

/// Humanizes raw outbound node names so users never see raw `https://...` or masked `a*******9.com` URLs
/// as their active exit label on Home, Nodes, Menu Bar, or Settings.
public enum NodeDisplayFormatter {
    private static let urlSchemes: [String] = [
        "https://", "http://", "vless://", "vmess://", "trojan://",
        "ss://", "ssr://", "hysteria2://", "hysteria://", "hy2://",
        "tuic://", "anytls://", "socks5://", "socks://", "wg://", "wireguard://", "flx://"
    ]

    private static let wrapperChars = CharacterSet(charactersIn: "()[]{}（）【】<>\"'`,;:")
    private static let trimEdgeChars = CharacterSet.whitespacesAndNewlines
        .union(CharacterSet(charactersIn: "-–—·|:/()[]（）【】"))

    /// Returns true if `raw` contains an HTTP/proxy URL, `[REDACTED]` marker, or masked domain (`a*******9.com`).
    public static func containsUrlOrMaskedHost(_ raw: String) -> Bool {
        let lower = raw.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        guard !lower.isEmpty else { return false }
        if lower.contains("[redacted]") { return true }
        for scheme in urlSchemes where lower.contains(scheme) {
            return true
        }
        for piece in lower.split(whereSeparator: \.isWhitespace) {
            let token = String(piece).trimmingCharacters(in: wrapperChars)
            if isMaskedOrUrlToken(token) {
                return true
            }
        }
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
    /// - Clean non-URL names are returned verbatim.
    /// - Raw or masked URLs (e.g. `https://a*******9.com #1`) are completely stripped and replaced with
    ///   either the clean descriptive remainder, the clean subscription alias, or a localized `Node #N` / protocol label.
    @MainActor
    public static func humanizedNodeLabel(
        rawName: String,
        group: String? = nil,
        protocolName: String? = nil,
        fallbackIndex: Int? = nil,
        localeStore: GlobalLocaleStore
    ) -> String {
        let trimmed = rawName.trimmingCharacters(in: .whitespacesAndNewlines)
        let lower = trimmed.lowercased()
        if lower == "direct" {
            return localeStore.ui("mode.direct")
        }
        if !trimmed.isEmpty && !containsUrlOrMaskedHost(trimmed) {
            return trimmed
        }

        let explicitIndex = extractTrailingIndex(from: trimmed)
        let cleaned = stripUrlsAndMaskedTokens(from: trimmed)
        if !cleaned.isEmpty {
            if let num = explicitIndex, !cleaned.contains("#\(num)") {
                return "\(cleaned) #\(num)"
            }
            return cleaned
        }

        let resolvedIndex = explicitIndex ?? fallbackIndex
        if let rawGroup = group?.trimmingCharacters(in: .whitespacesAndNewlines),
           !rawGroup.isEmpty,
           !containsUrlOrMaskedHost(rawGroup) {
            if let idx = resolvedIndex {
                return "\(rawGroup) #\(idx)"
            }
            return rawGroup
        }

        if let idx = resolvedIndex {
            return localeStore.ui("home.node_fallback_numbered", params: ["index": "\(idx)"])
        }

        if let proto = cleanProtocolBadge(protocolName) {
            return "\(proto) \(localeStore.ui("home.node_fallback_generic"))"
        }
        return localeStore.ui("home.node_fallback_generic")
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
        if lowerToken.contains("[redacted]") { return true }
        for scheme in urlSchemes where lowerToken.contains(scheme) {
            return true
        }
        if lowerToken.contains("**") { return true }
        if lowerToken.contains("*") && lowerToken.contains(".") { return true }
        if lowerToken.contains(".") && (lowerToken.contains("/") || lowerToken.contains("?")) {
            let asciiHost = lowerToken.prefix { $0 != "/" && $0 != "?" }
            if !asciiHost.isEmpty && asciiHost.allSatisfy({ $0.isASCII }) {
                return true
            }
        }
        return false
    }

    private static func stripUrlsAndMaskedTokens(from raw: String) -> String {
        var kept: [String] = []
        for piece in raw.split(whereSeparator: \.isWhitespace) {
            let token = String(piece)
            let stripped = token.trimmingCharacters(in: wrapperChars)
            let lower = stripped.lowercased()
            if stripped.isEmpty || isMaskedOrUrlToken(lower) {
                continue
            }
            if isPureIndexToken(stripped) {
                continue
            }
            kept.append(token)
        }
        return kept.joined(separator: " ").trimmingCharacters(in: trimEdgeChars)
    }

    private static func isPureIndexToken(_ token: String) -> Bool {
        guard token.hasPrefix("#"), token.count > 1 else { return false }
        return token.dropFirst().allSatisfy { $0.isASCII && $0.isNumber }
    }

    private static func cleanProtocolBadge(_ raw: String?) -> String? {
        guard let raw else { return nil }
        let lower = raw.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        guard !lower.isEmpty, lower != "direct", lower != "reject", lower != "unknown" else {
            return nil
        }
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
    /// Human-friendly display label for a node (never exposes raw/masked `https://` URLs).
    func humanizedNodeLabel(_ node: OutboundNode) -> String {
        let idx = routableUserNodes.firstIndex(where: { $0.name == node.name }).map { $0 + 1 }
        return NodeDisplayFormatter.humanizedNodeLabel(
            for: node,
            fallbackIndex: idx,
            localeStore: localeStore
        )
    }

    /// Human-friendly display label for a raw outbound identifier string.
    func humanizedNodeLabel(forOutboundName rawName: String) -> String {
        if let matched = nodes.first(where: { $0.name == rawName }) {
            return humanizedNodeLabel(matched)
        }
        return NodeDisplayFormatter.humanizedNodeLabel(
            rawName: rawName,
            group: nil,
            protocolName: nil,
            fallbackIndex: nil,
            localeStore: localeStore
        )
    }

    /// Top 4 routable low-latency nodes for Home one-click quick switching
    /// (excludes info placeholders & `.ruleOnly`; guarantees active concrete exit is included).
    var homeQuickSwitchNodes: [OutboundNode] {
        let eligible = routableUserNodes.filter { overridePolicy(for: $0.name) != .ruleOnly }
        guard !eligible.isEmpty else { return [] }

        var indexed: [(offset: Int, node: OutboundNode, tier: Int, rtt: UInt64)] = []
        indexed.reserveCapacity(eligible.count)
        for (idx, node) in eligible.enumerated() {
            if let rtt = latencyByNode[node.name] ?? node.lastRttMs, !latencyFailedNodes.contains(node.name) {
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
        if let active = effectiveDefaultExitNode,
           !active.isBuiltin,
           !active.isInfoPlaceholder,
           overridePolicy(for: active.name) != .ruleOnly,
           !top.contains(where: { $0.name == active.name }) {
            if top.count >= 4 {
                top[3] = active
            } else {
                top.append(active)
            }
        }
        return top
    }
}
