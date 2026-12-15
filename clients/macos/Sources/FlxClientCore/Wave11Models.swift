// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Condition input sent to `rules.set` matching `UntrustedConditionDto` in
/// `crates/flx-core/src/routing/rules_store.rs`.
public enum UserRuleConditionInput: Equatable, Sendable {
    case servicePack(id: String)
    case appProcess(nameOrBundle: String, includeChildren: Bool = true)
    case domainSuffix(domain: String)
    case ipCidr(cidr: String)
    case apiEndpoint(host: String, port: UInt16? = nil, pathPrefix: String? = nil)
    case processAndTarget(process: String, targetHost: String)

    public func toJSONValue() -> JSONValue {
        switch self {
        case .servicePack(let id):
            return .object(["type": .string("service_pack"), "id": .string(id)])
        case .appProcess(let nameOrBundle, let includeChildren):
            return .object([
                "type": .string("app_process"),
                "name_or_bundle": .string(nameOrBundle),
                "include_children": .bool(includeChildren)
            ])
        case .domainSuffix(let domain):
            return .object(["type": .string("domain_suffix"), "domain": .string(domain)])
        case .ipCidr(let cidr):
            return .object(["type": .string("ip_cidr"), "cidr": .string(cidr)])
        case .apiEndpoint(let host, let port, let pathPrefix):
            var obj: [String: JSONValue] = ["type": .string("api_endpoint"), "host": .string(host)]
            if let port { obj["port"] = .int(Int64(port)) }
            if let pathPrefix, !pathPrefix.isEmpty { obj["path_prefix"] = .string(pathPrefix) }
            return .object(obj)
        case .processAndTarget(let process, let targetHost):
            return .object([
                "type": .string("process_and_target"),
                "process": .string(process),
                "target_host": .string(targetHost)
            ])
        }
    }
}

/// Wire view of a persistent user routing rule returned by `rules.list` / `rules.set`.
public struct UserRuleView: Decodable, Equatable, Sendable, Identifiable {
    public let id: String
    public let enabled: Bool
    public let conditionType: String
    public let conditionValue: String
    public let includeChildren: Bool?
    public let host: String?
    public let port: UInt16?
    public let pathPrefix: String?
    public let process: String?
    public let targetHost: String?
    public let outbound: String
    public let note: String?

    enum CodingKeys: String, CodingKey {
        case id, enabled, host, port, process, outbound, note
        case conditionType = "condition_type"
        case conditionValue = "condition_value"
        case includeChildren = "include_children"
        case pathPrefix = "path_prefix"
        case targetHost = "target_host"
    }

    public init(
        id: String,
        enabled: Bool = true,
        conditionType: String,
        conditionValue: String,
        includeChildren: Bool? = nil,
        host: String? = nil,
        port: UInt16? = nil,
        pathPrefix: String? = nil,
        process: String? = nil,
        targetHost: String? = nil,
        outbound: String,
        note: String? = nil
    ) {
        self.id = id
        self.enabled = enabled
        self.conditionType = conditionType
        self.conditionValue = conditionValue
        self.includeChildren = includeChildren
        self.host = host
        self.port = port
        self.pathPrefix = pathPrefix
        self.process = process
        self.targetHost = targetHost
        self.outbound = outbound
        self.note = note
    }

    public func toConditionInput() -> UserRuleConditionInput {
        switch conditionType.lowercased() {
        case "service_pack":
            return .servicePack(id: conditionValue)
        case "app_process":
            return .appProcess(nameOrBundle: conditionValue, includeChildren: includeChildren ?? true)
        case "ip_cidr":
            return .ipCidr(cidr: conditionValue)
        case "api_endpoint":
            return .apiEndpoint(
                host: host ?? RuleTargetFormatter.extractDisplayHost(from: conditionValue),
                port: port,
                pathPrefix: pathPrefix
            )
        case "process_and_target":
            return .processAndTarget(process: process ?? conditionValue, targetHost: targetHost ?? "")
        default:
            return .domainSuffix(domain: conditionValue)
        }
    }
}

/// Wire summary of a built-in zero-regex service pack returned by `rules.list`.
public struct ServicePackSummary: Decodable, Equatable, Sendable, Identifiable {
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
public struct RegionGroupSummary: Decodable, Equatable, Sendable, Identifiable {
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
public struct RulesListResult: Decodable, Equatable, Sendable {
    public let stateVersion: UInt64
    public let rules: [UserRuleView]
    public let nodePolicies: [String: NodePolicyView]
    public let servicePacks: [ServicePackSummary]
    public let regionGroups: [RegionGroupSummary]

    enum CodingKeys: String, CodingKey {
        case stateVersion = "state_version"
        case rules
        case nodePolicies = "node_policies"
        case servicePacks = "service_packs"
        case regionGroups = "region_groups"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        self.stateVersion = try c.decode(UInt64.self, forKey: .stateVersion)
        self.rules = try c.decodeIfPresent([UserRuleView].self, forKey: .rules) ?? []
        self.nodePolicies = try c.decodeIfPresent([String: NodePolicyView].self, forKey: .nodePolicies) ?? [:]
        self.servicePacks = try c.decodeIfPresent([ServicePackSummary].self, forKey: .servicePacks) ?? []
        self.regionGroups = try c.decodeIfPresent([RegionGroupSummary].self, forKey: .regionGroups) ?? []
    }
}

/// Decoded facts from `rules.set` (`upsert`, `delete`, `toggle`, `reorder`, `set_node_policy`, `delete_node_policy`).
public struct RulesSetResult: Decodable, Equatable, Sendable {
    public let stateVersion: UInt64
    public let action: String
    public let ruleId: String?
    public let rule: UserRuleView?
    public let order: [String]?
    public let nodeName: String?
    public let nodePolicy: NodePolicyView?
    public let rulesCount: Int
    public let persisted: Bool
    public let rules: [UserRuleView]
    public let nodePolicies: [String: NodePolicyView]

    enum CodingKeys: String, CodingKey {
        case stateVersion = "state_version"
        case action
        case ruleId = "rule_id"
        case rule, order, persisted, rules
        case nodeName = "node_name"
        case nodePolicy = "node_policy"
        case rulesCount = "rules_count"
        case nodePolicies = "node_policies"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        self.stateVersion = try c.decode(UInt64.self, forKey: .stateVersion)
        self.action = try c.decode(String.self, forKey: .action)
        self.ruleId = try c.decodeIfPresent(String.self, forKey: .ruleId)
        self.rule = try c.decodeIfPresent(UserRuleView.self, forKey: .rule)
        self.order = try c.decodeIfPresent([String].self, forKey: .order)
        self.nodeName = try c.decodeIfPresent(String.self, forKey: .nodeName)
        self.nodePolicy = try c.decodeIfPresent(NodePolicyView.self, forKey: .nodePolicy)
        self.rulesCount = try c.decodeIfPresent(Int.self, forKey: .rulesCount) ?? 0
        self.persisted = try c.decodeIfPresent(Bool.self, forKey: .persisted) ?? false
        self.rules = try c.decodeIfPresent([UserRuleView].self, forKey: .rules) ?? []
        self.nodePolicies = try c.decodeIfPresent([String: NodePolicyView].self, forKey: .nodePolicies) ?? [:]
    }
}

/// Decoded facts from `rules.test`.
public struct RulesTestResult: Decodable, Equatable, Sendable {
    public let stateVersion: UInt64
    public let inputTarget: String
    public let canonicalHost: String
    public let port: UInt16?
    public let path: String?
    public let app: String?
    public let mode: String
    public let matchedLayer: MatchedLayer?
    public let matchedRuleId: String?
    public let matchedRule: String
    public let matchedSource: String?
    public let targetPolicy: String
    public let resolvedOutbound: String?
    public let failClosed: Bool
    public let failClosedReason: String?
    public let fallbackCandidates: [String]

    enum CodingKeys: String, CodingKey {
        case stateVersion = "state_version"
        case inputTarget = "input_target"
        case canonicalHost = "canonical_host"
        case port, path, app, mode
        case matchedLayer = "matched_layer"
        case matchedRuleId = "matched_rule_id"
        case matchedRule = "matched_rule"
        case matchedSource = "matched_source"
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
        port: UInt16? = nil,
        path: String? = nil,
        app: String? = nil,
        mode: String = "rule",
        matchedLayer: MatchedLayer? = nil,
        matchedRuleId: String? = nil,
        matchedRule: String,
        matchedSource: String? = nil,
        targetPolicy: String,
        resolvedOutbound: String? = nil,
        failClosed: Bool = false,
        failClosedReason: String? = nil,
        fallbackCandidates: [String] = []
    ) {
        self.stateVersion = stateVersion
        self.inputTarget = inputTarget
        self.canonicalHost = canonicalHost
        self.port = port
        self.path = path
        self.app = app
        self.mode = mode
        self.matchedLayer = matchedLayer
        self.matchedRuleId = matchedRuleId
        self.matchedRule = matchedRule
        self.matchedSource = matchedSource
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
}
