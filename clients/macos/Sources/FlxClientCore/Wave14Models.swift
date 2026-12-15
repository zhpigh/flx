// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Per-node routing override policy persisted locally without altering global mode defaults.
public enum NodeOverridePolicy: String, CaseIterable, Identifiable, Codable, Sendable {
    case followGlobal = "follow_global"
    case forceGlobal = "force_global"
    case ruleOnly = "rule_only"

    public var id: String { rawValue }
}

/// Safe local persistence for per-node override policies and global preferred routing mode.
public final class NodeOverrideStore {
    private let defaults: UserDefaults
    private let policiesKey = "flx.macos.node_override_policies.v1"
    private let globalModeKey = "flx.macos.global_preferred_mode.v1"

    public init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
    }

    public func loadPolicies() -> [String: NodeOverridePolicy] {
        guard let data = defaults.data(forKey: policiesKey),
              let rawMap = try? JSONDecoder().decode([String: String].self, from: data) else {
            return [:]
        }
        var result: [String: NodeOverridePolicy] = [:]
        for (nodeName, rawPolicy) in rawMap {
            if let policy = NodeOverridePolicy(rawValue: rawPolicy), policy != .followGlobal {
                result[nodeName] = policy
            }
        }
        return result
    }

    public func savePolicies(_ policies: [String: NodeOverridePolicy]) {
        var compact: [String: String] = [:]
        for (nodeName, policy) in policies where policy != .followGlobal {
            compact[nodeName] = policy.rawValue
        }
        if compact.isEmpty {
            defaults.removeObject(forKey: policiesKey)
        } else if let data = try? JSONEncoder().encode(compact) {
            defaults.set(data, forKey: policiesKey)
        }
    }

    public func loadGlobalPreferredMode() -> RoutingMode? {
        guard let raw = defaults.string(forKey: globalModeKey) else { return nil }
        return RoutingMode(rawValue: raw)
    }

    public func saveGlobalPreferredMode(_ mode: RoutingMode) {
        defaults.set(mode.rawValue, forKey: globalModeKey)
    }
}

/// Wire view of a persisted subscription returned by `sub.list` / `sub.refresh`
/// matching `flx_core::SubscriptionMetaView` (zero URL token exposure).
public struct SubscriptionMetaView: Codable, Equatable, Sendable, Identifiable {
    public let group: String
    public let urlHost: String
    public let nodeCount: Int
    public let uploadBytes: UInt64?
    public let downloadBytes: UInt64?
    public let totalBytes: UInt64?
    public let expireUnixSecs: UInt64?
    public let lastUpdatedUnixSecs: UInt64
    public let autoRefreshSecs: UInt64

    public var id: String { group }

    enum CodingKeys: String, CodingKey {
        case group
        case urlHost = "url_host"
        case nodeCount = "node_count"
        case uploadBytes = "upload_bytes"
        case downloadBytes = "download_bytes"
        case totalBytes = "total_bytes"
        case expireUnixSecs = "expire_unix_secs"
        case lastUpdatedUnixSecs = "last_updated_unix_secs"
        case autoRefreshSecs = "auto_refresh_secs"
    }

    public init(
        group: String,
        urlHost: String,
        nodeCount: Int,
        uploadBytes: UInt64? = nil,
        downloadBytes: UInt64? = nil,
        totalBytes: UInt64? = nil,
        expireUnixSecs: UInt64? = nil,
        lastUpdatedUnixSecs: UInt64 = 0,
        autoRefreshSecs: UInt64 = 0
    ) {
        self.group = group
        self.urlHost = urlHost
        self.nodeCount = nodeCount
        self.uploadBytes = uploadBytes
        self.downloadBytes = downloadBytes
        self.totalBytes = totalBytes
        self.expireUnixSecs = expireUnixSecs
        self.lastUpdatedUnixSecs = lastUpdatedUnixSecs
        self.autoRefreshSecs = autoRefreshSecs
    }
}

/// Decoded facts from `sub.list`.
public struct SubListResult: Codable, Equatable, Sendable {
    public let stateVersion: UInt64
    public let count: Int
    public let subscriptions: [SubscriptionMetaView]

    enum CodingKeys: String, CodingKey {
        case stateVersion = "state_version"
        case count
        case subscriptions
    }
}

/// Decoded facts from `sub.refresh`.
public struct SubRefreshResult: Codable, Equatable, Sendable {
    public let group: String
    public let importedCount: Int
    public let removedCount: Int
    public let skippedCount: Int
    public let totalNodes: Int
    public let warnings: [String]
    public let subscription: SubscriptionMetaView?
    public let stateVersion: UInt64

    enum CodingKeys: String, CodingKey {
        case group
        case importedCount = "imported_count"
        case removedCount = "removed_count"
        case skippedCount = "skipped_count"
        case totalNodes = "total_nodes"
        case warnings
        case subscription
        case stateVersion = "state_version"
    }
}

/// Filter category for the standalone Logs page (`All / Connection / Rule / Warning`).
public enum RuntimeLogCategory: String, CaseIterable, Identifiable, Sendable {
    case all
    case connection
    case rule
    case warning

    public var id: String { rawValue }
}

/// Origin tag for a sanitized runtime log entry.
public enum RuntimeLogSource: String, Sendable {
    case connection
    case rule
    case audit
    case system
}

/// Sanitized, immutable runtime log entry rendered in `LogsView`.
public struct RuntimeLogEntry: Equatable, Identifiable, Sendable {
    public let id: String
    public let timestampMs: UInt64
    public let category: RuntimeLogCategory
    public let source: RuntimeLogSource
    public let summary: String
    public let detail: String?
    public let actorId: String?

    public init(
        id: String,
        timestampMs: UInt64,
        category: RuntimeLogCategory,
        source: RuntimeLogSource,
        summary: String,
        detail: String? = nil,
        actorId: String? = nil
    ) {
        self.id = id
        self.timestampMs = timestampMs
        self.category = category == .all ? .connection : category
        self.source = source
        self.summary = LogSanitizer.sanitize(summary)
        self.detail = detail.map { LogSanitizer.sanitize($0) }
        self.actorId = actorId.map { LogSanitizer.sanitize($0) }
    }
}

/// Strict log redactor ensuring subscription URL tokens, proxy share credentials,
/// and plaintext passwords can NEVER appear in runtime logs or clipboard exports.
public enum LogSanitizer {
    private static let proxyUriPattern = #"(?i)\b(vless|vmess|trojan|ss|ssr|hy2|hysteria2|tuic|anytls|socks5|socks|wg|wireguard)://[^\s'"<>]+"#
    private static let httpUrlPattern = #"(?i)\b(https?)://([^\s'"<>]+)"#
    private static let authBearerPattern = #"(?i)(authorization\s*:\s*bearer\s+)[^\s,;'"<>]+"#
    private static let bareBearerPattern = #"(?i)\b(bearer\s+)[A-Za-z0-9._\-]{8,}"#
    private static let secretKvPattern = #"(?i)\b(password|passwd|pwd|token|secret|auth|api[_-]?key|private[_-]?key|psk|uuid|key)(\s*[:=]\s*)[^\s,;'"&)>]+"#

    private static let proxyUriRegex = try? NSRegularExpression(pattern: proxyUriPattern)
    private static let httpUrlRegex = try? NSRegularExpression(pattern: httpUrlPattern)
    private static let authBearerRegex = try? NSRegularExpression(pattern: authBearerPattern)
    private static let bareBearerRegex = try? NSRegularExpression(pattern: bareBearerPattern)
    private static let secretKvRegex = try? NSRegularExpression(pattern: secretKvPattern)

    /// Redact URLs (preserving only scheme + host), proxy URIs, tokens, and plaintext passwords.
    public static func sanitize(_ raw: String) -> String {
        var text = raw.replacingOccurrences(of: "\r\n", with: " ")
            .replacingOccurrences(of: "\n", with: " ")
            .replacingOccurrences(of: "\r", with: " ")
            .replacingOccurrences(of: "\t", with: " ")

        // Strip ASCII control characters to prevent log line injection
        text = String(text.unicodeScalars.map { scalar in
            scalar.value < 0x20 || scalar.value == 0x7F ? Character(" ") : Character(scalar)
        })

        // 1. Proxy share URIs -> <scheme>://[REDACTED]
        if let regex = proxyUriRegex {
            let range = NSRange(text.startIndex..., in: text)
            text = regex.stringByReplacingMatches(in: text, range: range, withTemplate: "$1://[REDACTED]")
        }

        // 2. HTTP(S) URLs -> keep scheme + host(:port) only; strip userinfo, path, query, fragment
        if let regex = httpUrlRegex {
            let nsText = text as NSString
            let matches = regex.matches(in: text, range: NSRange(location: 0, length: nsText.length))
            var rebuilt = text
            for match in matches.reversed() {
                guard let fullRange = Range(match.range, in: rebuilt) else { continue }
                let rawUrl = String(rebuilt[fullRange])
                let redacted = redactHttpUrl(rawUrl)
                rebuilt.replaceSubrange(fullRange, with: redacted)
            }
            text = rebuilt
        }

        // 3. Authorization: Bearer <secret>
        if let regex = authBearerRegex {
            let range = NSRange(text.startIndex..., in: text)
            text = regex.stringByReplacingMatches(in: text, range: range, withTemplate: "$1[REDACTED]")
        }

        // 4. Bare Bearer <token>
        if let regex = bareBearerRegex {
            let range = NSRange(text.startIndex..., in: text)
            text = regex.stringByReplacingMatches(in: text, range: range, withTemplate: "$1[REDACTED]")
        }

        // 5. Key-value secrets (`password=...`, `token=...`, etc.)
        if let regex = secretKvRegex {
            let range = NSRange(text.startIndex..., in: text)
            text = regex.stringByReplacingMatches(in: text, range: range, withTemplate: "$1$2[REDACTED]")
        }

        return text.trimmingCharacters(in: .whitespaces)
    }

    private static func redactHttpUrl(_ rawUrl: String) -> String {
        guard let components = URLComponents(string: rawUrl),
              let scheme = components.scheme?.lowercased(),
              let host = components.host, !host.isEmpty else {
            if let range = rawUrl.range(of: "://") {
                return "\(rawUrl[..<range.upperBound])[REDACTED]"
            }
            return "[REDACTED]"
        }
        let portSuffix = components.port.map { ":\($0)" } ?? ""
        let hasSensitiveTail = components.user != nil
            || components.password != nil
            || !(components.query ?? "").isEmpty
            || !(components.fragment ?? "").isEmpty
            || (components.path != "" && components.path != "/")
        if hasSensitiveTail {
            return "\(scheme)://\(host)\(portSuffix)/[REDACTED]"
        }
        return "\(scheme)://\(host)\(portSuffix)"
    }

    /// Format epoch milliseconds as monospaced `HH:mm:ss` in the current local timezone.
    public static func formatTimestamp(_ timestampMs: UInt64) -> String {
        let date = Date(timeIntervalSince1970: Double(timestampMs) / 1000.0)
        let cal = Calendar.current
        let comps = cal.dateComponents([.hour, .minute, .second], from: date)
        let h = comps.hour ?? 0
        let m = comps.minute ?? 0
        let s = comps.second ?? 0
        return String(format: "%02d:%02d:%02d", h, m, s)
    }

    /// Format a sanitized single line for clipboard export.
    public static func formatCopyLine(_ entry: RuntimeLogEntry) -> String {
        let ts = formatTimestamp(entry.timestampMs)
        let tag = entry.category.rawValue.uppercased()
        if let detail = entry.detail, !detail.isEmpty {
            return "[\(ts)] [\(tag)] \(entry.summary) — \(detail)"
        }
        return "[\(ts)] [\(tag)] \(entry.summary)"
    }
}
