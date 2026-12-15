// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Client-side fallback detector mirroring `crates/flx-core/src/config/placeholder.rs`
/// so informational banner nodes (e.g. "Traffic Reset: 29 Days Left", "26.59 GB | 200 GB",
/// or dummy `127.0.0.53` / `0.0.0.0` / `198.18.x.x` records) are always demoted even when
/// speaking to an older daemon that does not emit `is_info_node`.
public enum PlaceholderNodeDetector {
    private static let keywords: [String] = [
        "traffic reset",
        "expire date",
        "expiration",
        "remaining",
        "days left",
        "next reset",
        "reset date",
        "剩余流量",
        "流量剩余",
        "套餐到期",
        "到期时间",
        "过期时间",
        "距离下次重置",
        "下次重置",
        "官网",
        "重置",
        "永久域名",
        "最新地址",
        "公告",
        "续费",
        "有效期",
        "节点更新"
    ]

    public static func isPlaceholderName(_ name: String) -> Bool {
        let lower = name.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        guard !lower.isEmpty else { return false }
        if keywords.contains(where: { lower.contains($0) }) {
            return true
        }
        let compact = String(lower.filter { !$0.isWhitespace })
        return hasNumericQuotaPattern(compact)
    }

    public static func isPlaceholderServer(_ server: String) -> Bool {
        let trimmed = server.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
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
        let lower = name.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        if lower == "direct" || lower == "reject" {
            return false
        }
        return port == 0 || isPlaceholderServer(server) || isPlaceholderName(name)
    }

    private static func hasNumericQuotaPattern(_ compact: String) -> Bool {
        let bytes = Array(compact.utf8)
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
