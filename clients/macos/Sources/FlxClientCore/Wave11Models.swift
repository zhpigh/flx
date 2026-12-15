// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Condition input sent to `rules.set` matching `UntrustedConditionDto` in
/// `crates/flx-core/src/routing/rules_store.rs`.
public enum UserRuleConditionInput: Equatable, Sendable {
    case servicePack(id: String)
    case appProcess(nameOrBundle: String, includeChildren: Bool = true)
    case domainSuffix(domain: String)
    case ipCidr(cidr: String)

    public func toJSONValue() -> JSONValue {
        switch self {
        case .servicePack(let id):
            return .object([
                "type": .string("service_pack"),
                "id": .string(id)
            ])
        case .appProcess(let nameOrBundle, let includeChildren):
            return .object([
                "type": .string("app_process"),
                "name_or_bundle": .string(nameOrBundle),
                "include_children": .bool(includeChildren)
            ])
        case .domainSuffix(let domain):
            return .object([
                "type": .string("domain_suffix"),
                "domain": .string(domain)
            ])
        case .ipCidr(let cidr):
            return .object([
                "type": .string("ip_cidr"),
                "cidr": .string(cidr)
            ])
        }
    }
}

/// Wire view of a persistent user routing rule returned by `rules.list` / `rules.set`.
public struct UserRuleView: Codable, Equatable, Sendable, Identifiable {
    public let id: String
    public let enabled: Bool
    public let conditionType: String
    public let conditionValue: String
    public let includeChildren: Bool?
    public let outbound: String
    public let note: String?

    enum CodingKeys: String, CodingKey {
        case id
        case enabled
        case conditionType = "condition_type"
        case conditionValue = "condition_value"
        case includeChildren = "include_children"
        case outbound
        case note
    }

    public init(
        id: String,
        enabled: Bool = true,
        conditionType: String,
        conditionValue: String,
        includeChildren: Bool? = nil,
        outbound: String,
        note: String? = nil
    ) {
        self.id = id
        self.enabled = enabled
        self.conditionType = conditionType
        self.conditionValue = conditionValue
        self.includeChildren = includeChildren
        self.outbound = outbound
        self.note = note
    }

    public func toConditionInput() -> UserRuleConditionInput {
        switch conditionType.lowercased() {
        case "service_pack":
            return .servicePack(id: conditionValue)
        case "app_process":
            return .appProcess(
                nameOrBundle: conditionValue,
                includeChildren: includeChildren ?? true
            )
        case "ip_cidr":
            return .ipCidr(cidr: conditionValue)
        default:
            return .domainSuffix(domain: conditionValue)
        }
    }
}

/// Wire summary of a built-in zero-regex service pack returned by `rules.list`.
public struct ServicePackSummary: Codable, Equatable, Sendable, Identifiable {
    public let id: String
    public let displayName: String
    public let category: String
    public let recommendedTarget: String
    public let domainCount: Int
    public let sampleDomains: [String]

    enum CodingKeys: String, CodingKey {
        case id
        case displayName = "display_name"
        case category
        case recommendedTarget = "recommended_target"
        case domainCount = "domain_count"
        case sampleDomains = "sample_domains"
    }

    public init(
        id: String,
        displayName: String,
        category: String,
        recommendedTarget: String,
        domainCount: Int,
        sampleDomains: [String] = []
    ) {
        self.id = id
        self.displayName = displayName
        self.category = category
        self.recommendedTarget = recommendedTarget
        self.domainCount = domainCount
        self.sampleDomains = sampleDomains
    }
}

/// Wire summary of an auto-region or `auto:fastest` policy group returned by `rules.list`.
public struct RegionGroupSummary: Codable, Equatable, Sendable, Identifiable {
    public let target: String
    public let region: String
    public let nodeCount: Int
    public let reachableCount: Int
    public let fastestNode: String?
    public let fastestRttMs: UInt64?
    public let candidates: [String]

    public var id: String { target }

    enum CodingKeys: String, CodingKey {
        case target
        case region
        case nodeCount = "node_count"
        case reachableCount = "reachable_count"
        case fastestNode = "fastest_node"
        case fastestRttMs = "fastest_rtt_ms"
        case candidates
    }

    public init(
        target: String,
        region: String,
        nodeCount: Int,
        reachableCount: Int,
        fastestNode: String? = nil,
        fastestRttMs: UInt64? = nil,
        candidates: [String] = []
    ) {
        self.target = target
        self.region = region
        self.nodeCount = nodeCount
        self.reachableCount = reachableCount
        self.fastestNode = fastestNode
        self.fastestRttMs = fastestRttMs
        self.candidates = candidates
    }
}

/// Decoded facts from `rules.list`.
public struct RulesListResult: Codable, Equatable, Sendable {
    public let stateVersion: UInt64
    public let rules: [UserRuleView]
    public let servicePacks: [ServicePackSummary]
    public let regionGroups: [RegionGroupSummary]

    enum CodingKeys: String, CodingKey {
        case stateVersion = "state_version"
        case rules
        case servicePacks = "service_packs"
        case regionGroups = "region_groups"
    }
}

/// Decoded facts from `rules.set` (`upsert` or `delete`).
public struct RulesSetResult: Codable, Equatable, Sendable {
    public let stateVersion: UInt64
    public let action: String
    public let ruleId: String
    public let rule: UserRuleView?
    public let rulesCount: Int
    public let persisted: Bool
    public let rules: [UserRuleView]

    enum CodingKeys: String, CodingKey {
        case stateVersion = "state_version"
        case action
        case ruleId = "rule_id"
        case rule
        case rulesCount = "rules_count"
        case persisted
        case rules
    }
}

/// Decoded facts from `rules.test`.
public struct RulesTestResult: Codable, Equatable, Sendable {
    public let stateVersion: UInt64
    public let inputTarget: String
    public let canonicalHost: String
    public let app: String?
    public let mode: String
    public let matchedRule: String
    public let targetPolicy: String
    public let resolvedOutbound: String?
    public let failClosed: Bool
    public let failClosedReason: String?
    public let fallbackCandidates: [String]

    enum CodingKeys: String, CodingKey {
        case stateVersion = "state_version"
        case inputTarget = "input_target"
        case canonicalHost = "canonical_host"
        case app
        case mode
        case matchedRule = "matched_rule"
        case targetPolicy = "target_policy"
        case resolvedOutbound = "resolved_outbound"
        case failClosed = "fail_closed"
        case failClosedReason = "fail_closed_reason"
        case fallbackCandidates = "fallback_candidates"
    }

    public init(
        stateVersion: UInt64,
        inputTarget: String,
        canonicalHost: String,
        app: String? = nil,
        mode: String = "rule",
        matchedRule: String,
        targetPolicy: String,
        resolvedOutbound: String? = nil,
        failClosed: Bool = false,
        failClosedReason: String? = nil,
        fallbackCandidates: [String] = []
    ) {
        self.stateVersion = stateVersion
        self.inputTarget = inputTarget
        self.canonicalHost = canonicalHost
        self.app = app
        self.mode = mode
        self.matchedRule = matchedRule
        self.targetPolicy = targetPolicy
        self.resolvedOutbound = resolvedOutbound
        self.failClosed = failClosed
        self.failClosedReason = failClosedReason
        self.fallbackCandidates = fallbackCandidates
    }
}

/// Draft payload when dragging a `.app` bundle onto the Rules tab.
public struct DroppedAppDraft: Equatable, Sendable {
    public let displayName: String
    public let matchIdentifier: String
    public let bundleId: String?
    public let appPath: String
    public let includeChildren: Bool

    public init(
        displayName: String,
        matchIdentifier: String,
        bundleId: String? = nil,
        appPath: String,
        includeChildren: Bool = true
    ) {
        self.displayName = displayName
        self.matchIdentifier = matchIdentifier
        self.bundleId = bundleId
        self.appPath = appPath
        self.includeChildren = includeChildren
    }
}

/// Pure helpers for zero-regex domain stripping & human-friendly policy target formatting.
public enum RuleTargetFormatter {
    public static let quickAutoTargets: [String] = [
        "auto:US",
        "auto:JP",
        "auto:HK",
        "auto:SG",
        "auto:fastest",
        "direct",
        "reject"
    ]

    /// Strip scheme, path, query, fragment, leading wildcard/dot, and port from user URL or connection target.
    public static func extractDisplayHost(from raw: String) -> String {
        var text = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return "" }
        if text.hasPrefix("*.") {
            text = String(text.dropFirst(2))
        }
        while text.hasPrefix(".") {
            text = String(text.dropFirst())
        }
        if let schemeRange = text.range(of: "://") {
            text = String(text[schemeRange.upperBound...])
        }
        if let slashIdx = text.firstIndex(where: { $0 == "/" || $0 == "?" || $0 == "#" }) {
            text = String(text[..<slashIdx])
        }
        if let atIdx = text.lastIndex(of: "@") {
            text = String(text[text.index(after: atIdx)...])
        }
        if text.hasPrefix("["), let closeIdx = text.firstIndex(of: "]") {
            return String(text[text.index(after: text.startIndex)..<closeIdx]).lowercased()
        }
        if let colonIdx = text.firstIndex(of: ":"),
           text.firstIndex(of: ":") == text.lastIndex(of: ":") {
            text = String(text[..<colonIdx])
        }
        return text.trimmingCharacters(in: CharacterSet(charactersIn: ". ")).lowercased()
    }

    /// Translate wire target (`auto:US`, `auto:JP`, `auto:fastest`, `direct`, `reject`, or node name)
    /// into calm human-friendly copy using the active locale.
    @MainActor
    public static func humanOutboundLabel(
        for target: String,
        localeStore: GlobalLocaleStore
    ) -> String {
        let trimmed = target.trimmingCharacters(in: .whitespacesAndNewlines)
        let lower = trimmed.lowercased()
        switch lower {
        case "direct":
            return localeStore.ui("rules.target.direct")
        case "reject":
            return localeStore.ui("rules.target.reject")
        case "auto:fastest", "auto:any":
            return localeStore.ui("rules.target.auto_fastest")
        default:
            if lower.hasPrefix("auto:") {
                let code = String(trimmed.dropFirst(5)).uppercased()
                let regionKey = "rules.region.\(code)"
                let regionName = UiCopyCatalog.hasDirectTranslation(key: regionKey, locale: "en")
                    ? localeStore.ui(regionKey)
                    : code
                return localeStore.ui("rules.target.auto_region", params: ["region": regionName])
            }
            return trimmed
        }
    }

    /// Resolve a rule's display name (human-friendly service name, app name, or clean domain).
    @MainActor
    public static func humanRuleTitle(
        for rule: UserRuleView,
        servicePacks: [ServicePackSummary],
        localeStore: GlobalLocaleStore
    ) -> String {
        switch rule.conditionType.lowercased() {
        case "service_pack":
            let packKey = "rules.pack.\(rule.conditionValue.lowercased())"
            if UiCopyCatalog.hasDirectTranslation(key: packKey, locale: "en") {
                return localeStore.ui(packKey)
            }
            if let pack = servicePacks.first(where: { $0.id.caseInsensitiveCompare(rule.conditionValue) == .orderedSame }) {
                return pack.displayName
            }
            return rule.conditionValue.capitalized
        case "app_process":
            if let note = rule.note?.trimmingCharacters(in: .whitespacesAndNewlines), !note.isEmpty {
                return note
            }
            return rule.conditionValue
        default:
            return rule.conditionValue
        }
    }
}
