// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Client-side fallback detector mirroring `crates/flx-core/src/config/placeholder.rs`
/// so informational banner nodes (e.g. "Traffic Reset: 29 Days Left", "26.59 GB | 200 GB",
/// or dummy `127.0.0.53` / `0.0.0.0` / `198.18.x.x` records) are always demoted even when
/// speaking to an older daemon that does not emit `is_info_node`.
public enum PlaceholderNodeDetector {
    private static let keywordBytes: [[UInt8]] = _flxArr(
        "traffic reset,expire date,expiration,remaining,days left,next reset,reset date,剩余流量,流量剩余,套餐到期,到期时间,过期时间,距离下次重置,下次重置,官网,重置,永久域名,最新地址,公告,续费,有效期,节点更新"
    ).map { Array($0.utf8) }

    public static func isPlaceholderName(_ name: String) -> Bool {
        let lower = _flxTrimLow(name)
        guard !lower.isEmpty else { return false }
        let bytes = Array(lower.utf8)
        for needle in keywordBytes where utf8Contains(bytes, needle) {
            return true
        }
        let compact = bytes.filter { $0 != 0x20 && $0 != 0x09 && $0 != 0x0A && $0 != 0x0D }
        return hasNumericQuotaPattern(compact)
    }

    private static func utf8Contains(_ hay: [UInt8], _ needle: [UInt8]) -> Bool {
        let nLen = needle.count
        guard nLen > 0, hay.count >= nLen else { return false }
        let first = needle[0]
        let limit = hay.count - nLen
        var i = 0
        while i <= limit {
            if hay[i] == first {
                var j = 1
                while j < nLen && hay[i + j] == needle[j] { j += 1 }
                if j == nLen { return true }
            }
            i += 1
        }
        return false
    }

    public static func isPlaceholderServer(_ server: String) -> Bool {
        let trimmed = _flxTrimLow(server)
        if trimmed.isEmpty { return true }
        if trimmed == "localhost" || trimmed.hasSuffix(".localhost") { return true }
        let unbracketed: String
        if trimmed.hasPrefix("[") && trimmed.hasSuffix("]") {
            unbracketed = String(trimmed.dropFirst().dropLast())
        } else {
            unbracketed = trimmed
        }
        if unbracketed == "::" || unbracketed == "::1" || unbracketed == "0:0:0:0:0:0:0:0" || unbracketed == "0:0:0:0:0:0:0:1" {
            return true
        }
        let v4Candidate: String
        if unbracketed.hasPrefix("::ffff:") {
            v4Candidate = String(unbracketed.dropFirst("::ffff:".count))
        } else {
            v4Candidate = unbracketed
        }
        let parts = v4Candidate.split(separator: ".", omittingEmptySubsequences: false)
        guard parts.count == 4,
              let o0 = UInt8(parts[0]),
              let o1 = UInt8(parts[1]),
              UInt8(parts[2]) != nil,
              UInt8(parts[3]) != nil else {
            return false
        }
        if o0 == 127 || o0 == 0 { return true }
        if o0 == 198 && (o1 == 18 || o1 == 19) { return true }
        return false
    }

    public static func isPlaceholder(name: String, server: String, port: UInt16) -> Bool {
        let lower = _flxTrimLow(name)
        if lower == "direct" || lower == "reject" {
            return false
        }
        return port == 0 || isPlaceholderServer(server) || isPlaceholderName(name)
    }

    /// Parses subscription info banner nodes (e.g. `"Traffic Reset: 29 Days Left"`) into a clean localized group subtitle.
    @inline(never)
    public static func formatInfoBannerSummary(from infoNodes: [OutboundNode], locale: String) -> String? {
        for node in infoNodes {
            guard let days = parseResetDays(from: node.name) else { continue }
            let loc = _flxLow(locale)
            if loc.hasPrefix("zh-hant") || loc.hasPrefix("zh-tw") || loc.hasPrefix("zh-hk") { return "\(days) 天後重置流量" }
            if loc.hasPrefix("zh") { return "\(days) 天后重置流量" }
            if loc.hasPrefix("ja") { return "あと \(days) 日でリセット" }
            if loc.hasPrefix("ko") { return "\(days)일 후 초기화" }
            if loc.hasPrefix("fr") { return "Réinitialisation dans \(days) j" }
            if loc.hasPrefix("de") { return "Reset in \(days) Tagen" }
            if loc.hasPrefix("es") { return "Se reinicia en \(days) días" }
            if loc.hasPrefix("pt") { return "Reinicia em \(days) dias" }
            if loc.hasPrefix("ru") { return "Сброс через \(days) дн." }
            if loc.hasPrefix("ar") { return "إعادة التعيين خلال \(days) يومًا" }
            if loc.hasPrefix("hi") { return "\(days) दिनों में रीसेट" }
            return "Resets in \(days) days"
        }
        return nil
    }

    @inline(never)
    public static func parseResetDays(from name: String) -> Int? {
        let lower = _flxLow(name)
        guard lower.contains("reset") || lower.contains("days left") || lower.contains("重置") else {
            return nil
        }
        var current = 0
        var inDigits = false
        for byte in lower.utf8 {
            if byte >= 48 && byte <= 57 {
                current = current * 10 + Int(byte - 48)
                inDigits = true
            } else if inDigits {
                return current > 0 ? current : nil
            }
        }
        return inDigits && current > 0 ? current : nil
    }

    private static func hasNumericQuotaPattern(_ bytes: [UInt8]) -> Bool {
        let patterns: [[UInt8]] = [
            Array("gb|".utf8), Array("tb|".utf8), Array("mb|".utf8),
            Array("gb/".utf8), Array("tb/".utf8), Array("mb/".utf8)
        ]
        for pat in patterns {
            let pLen = pat.count
            guard bytes.count > pLen else { continue }
            for idx in 1...(bytes.count - pLen) {
                let prev = bytes[idx - 1]
                guard prev >= 48 && prev <= 57 else { continue }
                var matched = true
                for j in 0..<pLen where bytes[idx + j] != pat[j] {
                    matched = false
                    break
                }
                if matched { return true }
            }
        }
        return false
    }
}

public extension OutboundNode {
    /// True if flagged by daemon (`is_info_node`) or matched by the backward-compatible
    /// placeholder detector (e.g. "Traffic Reset", "26.59 GB | 200 GB", `127.0.0.53`).
    var isInfoPlaceholder: Bool {
        if isBuiltin { return false }
        return isInfoNode || PlaceholderNodeDetector.isPlaceholder(name: name, server: server, port: port)
    }
}

/// O(N)-once, O(1)-lookup cache for `routableUserNodes`, 1-based node indices, and humanized labels.
/// Invalidated automatically whenever `AppViewModel.nodes` or active locale changes.
public final class V1NodeLookupCache: @unchecked Sendable {
    private var hasRoutable: Bool = false
    private var cachedRoutable: [OutboundNode] = []
    private var cachedIndexByName: [String: Int] = [:]
    private var cachedLocale: String = ""
    private var cachedLabels: [String: String] = [:]

    public init() {}

    public func invalidate() {
        hasRoutable = false
        cachedRoutable.removeAll(keepingCapacity: true)
        cachedIndexByName.removeAll(keepingCapacity: true)
        cachedLabels.removeAll(keepingCapacity: true)
    }

    public func routableNodes(from nodes: [OutboundNode]) -> [OutboundNode] {
        ensureBuilt(from: nodes)
        return cachedRoutable
    }

    public func routableOneBasedIndex(for name: String, from nodes: [OutboundNode]) -> Int? {
        ensureBuilt(from: nodes)
        return cachedIndexByName[name]
    }

    public func humanizedLabel(
        for node: OutboundNode,
        locale: String,
        from nodes: [OutboundNode],
        compute: (Int?) -> String
    ) -> String {
        ensureBuilt(from: nodes)
        if cachedLocale != locale {
            cachedLocale = locale
            cachedLabels.removeAll(keepingCapacity: true)
        }
        if let hit = cachedLabels[node.name] { return hit }
        let label = compute(cachedIndexByName[node.name])
        cachedLabels[node.name] = label
        return label
    }

    private func ensureBuilt(from nodes: [OutboundNode]) {
        guard !hasRoutable else { return }
        var out: [OutboundNode] = []
        out.reserveCapacity(nodes.count)
        var idxMap: [String: Int] = [:]
        idxMap.reserveCapacity(nodes.count)
        for node in nodes where !node.isBuiltin && !node.isInfoPlaceholder {
            out.append(node)
            if idxMap[node.name] == nil {
                idxMap[node.name] = out.count
            }
        }
        cachedRoutable = out
        cachedIndexByName = idxMap
        hasRoutable = true
    }
}
