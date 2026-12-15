// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Per-node routing override policy persisted locally without altering global mode defaults.
public enum NodeOverridePolicy: String, CaseIterable, Identifiable, FlxDecodeOnlyModel, Sendable {
    case followGlobal = "follow_global"
    case forceGlobal = "force_global"
    case ruleOnly = "rule_only"

    public var id: String { rawValue }
}

/// Safe local persistence for per-node override policies and global preferred routing mode.
public final class NodeOverrideStore {
    public static let subscriptionGroupOrderKey = "flx.subscription_group_order"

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

    public func loadSubscriptionGroupOrder() -> [String] {
        guard let raw = defaults.stringArray(forKey: Self.subscriptionGroupOrderKey) else { return [] }
        var seen = Set<String>()
        return raw.compactMap { item in
            let trimmed = item.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !trimmed.isEmpty, seen.insert(trimmed).inserted else { return nil }
            return trimmed
        }
    }

    public func saveSubscriptionGroupOrder(_ order: [String]) {
        var seen = Set<String>()
        let sanitized = order.compactMap { item -> String? in
            let trimmed = item.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !trimmed.isEmpty, seen.insert(trimmed).inserted else { return nil }
            return trimmed
        }
        if sanitized.isEmpty {
            defaults.removeObject(forKey: Self.subscriptionGroupOrderKey)
        } else {
            defaults.set(sanitized, forKey: Self.subscriptionGroupOrderKey)
        }
    }
}

/// Wire view of a persisted subscription returned by `sub.list` / `sub.refresh`
/// matching `flx_core::SubscriptionMetaView` (zero URL token exposure).
public struct SubscriptionMetaView: FlxDecodeOnlyModel, Equatable, Sendable, Identifiable {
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

    #if !FLX_LEAN_RELEASE
    enum CodingKeys: String, CodingKey {
        case group, urlHost = "url_host", nodeCount = "node_count", uploadBytes = "upload_bytes"
        case downloadBytes = "download_bytes", totalBytes = "total_bytes", expireUnixSecs = "expire_unix_secs"
        case lastUpdatedUnixSecs = "last_updated_unix_secs", autoRefreshSecs = "auto_refresh_secs"
    }
    #endif

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        group = try c.req("group"); urlHost = try c.req("url_host"); nodeCount = try c.req("node_count")
        uploadBytes = try c.opt("upload_bytes"); downloadBytes = try c.opt("download_bytes")
        totalBytes = try c.opt("total_bytes"); expireUnixSecs = try c.opt("expire_unix_secs")
        lastUpdatedUnixSecs = try c.req("last_updated_unix_secs"); autoRefreshSecs = try c.req("auto_refresh_secs")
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

    /// Total consumed bytes (`upload + download`) if reported by `Subscription-Userinfo`.
    public var usedBytes: UInt64? {
        if uploadBytes == nil && downloadBytes == nil { return nil }
        let (sum, overflow) = (uploadBytes ?? 0).addingReportingOverflow(downloadBytes ?? 0)
        return overflow ? UInt64.max : sum
    }

    /// Normalized 0.0...1.0 traffic usage ratio when both used and total bytes are available.
    public var usageRatio: Double? {
        guard let used = usedBytes, let total = totalBytes, total > 0 else { return nil }
        return min(1.0, max(0.0, Double(used) / Double(total)))
    }

    /// Concise monospaced traffic quota string, e.g. `"26.59 GB / 200.00 GB"`.
    public var formattedQuota: String? {
        guard let total = totalBytes, total > 0 else { return nil }
        let used = usedBytes ?? 0
        return "\(TrafficFormatter.formatBytes(used)) / \(TrafficFormatter.formatBytes(total))"
    }

    /// Concise `YYYY-MM-DD` expiry date string when `expireUnixSecs` is valid (> 0).
    public var formattedExpiryDate: String? {
        guard let exp = expireUnixSecs, exp > 0 else { return nil }
        let date = Date(timeIntervalSince1970: TimeInterval(exp))
        let comps = Calendar.current.dateComponents([.year, .month, .day], from: date)
        guard let y = comps.year, let m = comps.month, let d = comps.day else { return nil }
        return String(format: "%04d-%02d-%02d", y, m, d)
    }
}

/// Decoded facts from `sub.remove` matching `crates/flx-daemon/src/handlers_sub_remove.rs`.
public struct SubRemoveResult: Decodable, Equatable, Sendable {
    public let group: String
    public let removeNodes: Bool
    public let removedSubscription: Bool
    public let removedNodesCount: Int
    public let remainingNodesCount: Int
    public let selectedOutbound: String
    public let switchedOutbound: Bool
    public let stateVersion: UInt64

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        group = try c.req("group"); removeNodes = try c.req("remove_nodes")
        removedSubscription = try c.req("removed_subscription"); removedNodesCount = try c.req("removed_nodes_count")
        remainingNodesCount = try c.req("remaining_nodes_count"); selectedOutbound = try c.req("selected_outbound")
        switchedOutbound = try c.req("switched_outbound"); stateVersion = try c.req("state_version")
    }
}

/// Visual tone for a page-scoped transient Toast notification.
public enum ToastTone: String, Equatable, Sendable {
    case info
    case success
    case warning
    case error
}

/// Page-scoped transient Toast notification that clears on primary navigation switch
/// and auto-dismisses after 5 seconds while recording history into runtime logs.
public struct PageToast: Equatable, Sendable, Identifiable {
    public let id: UUID
    public let page: AppPage
    public let message: String
    public let tone: ToastTone
    public let createdAt: Date

    public init(
        id: UUID = UUID(),
        page: AppPage,
        message: String,
        tone: ToastTone,
        createdAt: Date = Date()
    ) {
        self.id = id
        self.page = page
        self.message = message
        self.tone = tone
        self.createdAt = createdAt
    }
}

/// Decoded facts from `sub.list`.
public struct SubListResult: Decodable, Equatable, Sendable {
    public let stateVersion: UInt64
    public let count: Int
    public let subscriptions: [SubscriptionMetaView]

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        stateVersion = try c.req("state_version"); count = try c.req("count")
        subscriptions = try c.req("subscriptions")
    }
}

/// Decoded facts from `sub.refresh`.
public struct SubRefreshResult: Decodable, Equatable, Sendable {
    public let group: String
    public let importedCount: Int
    public let removedCount: Int
    public let skippedCount: Int
    public let totalNodes: Int
    public let warnings: [String]
    public let subscription: SubscriptionMetaView?
    public let stateVersion: UInt64

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        group = try c.req("group"); importedCount = try c.req("imported_count")
        removedCount = try c.req("removed_count"); skippedCount = try c.req("skipped_count")
        totalNodes = try c.req("total_nodes"); warnings = try c.req("warnings")
        subscription = try c.opt("subscription"); stateVersion = try c.req("state_version")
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
    private static let pairUriRegex = try? NSRegularExpression(pattern: #"(?i)\bflx://pair\?[^\s'"<>]+"#)
    private static let proxyUriRegex = try? NSRegularExpression(pattern: #"(?i)\b(vless|vmess|trojan|ss|ssr|hy2|hysteria2|tuic|anytls|socks5|socks|wg|wireguard)://[^\s'"<>]+"#)
    private static let httpUrlRegex = try? NSRegularExpression(pattern: #"(?i)\b(https?)://([^\s'"<>]+)"#)
    private static let authBearerRegex = try? NSRegularExpression(pattern: #"(?i)(authorization\s*:\s*bearer\s+)[^\s,;'"<>]+"#)
    private static let bareBearerRegex = try? NSRegularExpression(pattern: #"(?i)\b(bearer\s+)[A-Za-z0-9._\-]{8,}"#)
    private static let quotedSecretKvRegex = try? NSRegularExpression(pattern: #"(?i)(["'](?:password|passwd|pwd|token|secret|auth|wire_auth|api[_-]?key|private[_-]?key|psk|uuid|key)["']\s*[:=]\s*)(["'])(?:\\.|[^"'\\])*\2"#)
    private static let secretKvRegex = try? NSRegularExpression(pattern: #"(?i)\b(password|passwd|pwd|token|secret|auth|wire_auth|api[_-]?key|private[_-]?key|psk|uuid|key)(\s*[:=]\s*)(?:(["'])(?:\\.|[^"'\\])*\3|[^\s,;'"&)>}]+)"#)

    /// Redact pairing URIs, proxy URIs, HTTP(S) query/path tokens, bearer headers, and quoted/unquoted secrets.
    public static func sanitize(_ raw: String) -> String {
        var text = String(raw.unicodeScalars.map { scalar in
            scalar.value < 0x20 || scalar.value == 0x7F ? Character(" ") : Character(scalar)
        })

        text = replace(pairUriRegex, in: text, with: "flx://pair?[REDACTED]")
        text = replace(proxyUriRegex, in: text, with: "$1://[REDACTED]")

        if let regex = httpUrlRegex {
            let matches = regex.matches(in: text, range: NSRange(text.startIndex..., in: text))
            for match in matches.reversed() {
                guard let range = Range(match.range, in: text) else { continue }
                text.replaceSubrange(range, with: redactHttpUrl(String(text[range])))
            }
        }

        text = replace(authBearerRegex, in: text, with: "$1[REDACTED]")
        text = replace(bareBearerRegex, in: text, with: "$1[REDACTED]")
        text = replace(quotedSecretKvRegex, in: text, with: "$1$2[REDACTED]$2")
        text = replace(secretKvRegex, in: text, with: "$1$2[REDACTED]")
        return text.trimmingCharacters(in: .whitespaces)
    }

    private static func replace(_ regex: NSRegularExpression?, in text: String, with template: String) -> String {
        guard let regex else { return text }
        return regex.stringByReplacingMatches(in: text, range: NSRange(text.startIndex..., in: text), withTemplate: template)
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

public extension ServicePackSummary {
    /// Shared built-in service pack fallback list (single source of truth across Add Rule sheet & fixtures).
    static let builtinFallbacks: [ServicePackSummary] = [
        ServicePackSummary(id: "gemini", displayName: "Google Gemini", category: "ai", recommendedTarget: "auto:US", domainCount: 11),
        ServicePackSummary(id: "openai", displayName: "OpenAI / ChatGPT", category: "ai", recommendedTarget: "auto:US", domainCount: 7),
        ServicePackSummary(id: "claude", displayName: "Anthropic Claude", category: "ai", recommendedTarget: "auto:US", domainCount: 3),
        ServicePackSummary(id: "tiktok", displayName: "TikTok", category: "media", recommendedTarget: "auto:JP", domainCount: 16),
        ServicePackSummary(id: "netflix", displayName: "Netflix", category: "media", recommendedTarget: "auto:US", domainCount: 8),
        ServicePackSummary(id: "youtube", displayName: "YouTube", category: "media", recommendedTarget: "auto:SG", domainCount: 7),
        ServicePackSummary(id: "github", displayName: "GitHub", category: "developer", recommendedTarget: "auto:fastest", domainCount: 7),
        ServicePackSummary(id: "china_direct", displayName: "China Direct", category: "direct", recommendedTarget: "direct", domainCount: 31),
        ServicePackSummary(id: "sensitive_direct", displayName: "Sensitive Direct (Banking / Gov / LAN)", category: "direct", recommendedTarget: "direct", domainCount: 28)
    ]
}
