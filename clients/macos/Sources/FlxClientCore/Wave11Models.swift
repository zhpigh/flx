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

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        id = try c.req("id"); enabled = try c.req("enabled")
        host = try c.opt("host"); port = try c.opt("port")
        process = try c.opt("process"); outbound = try c.req("outbound")
        note = try c.opt("note"); conditionType = try c.req("condition_type")
        conditionValue = try c.req("condition_value"); includeChildren = try c.opt("include_children")
        pathPrefix = try c.opt("path_prefix"); targetHost = try c.opt("target_host")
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

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        id = try c.req("id"); displayName = try c.req("display_name")
        category = try c.req("category"); recommendedTarget = try c.req("recommended_target")
        domainCount = try c.req("domain_count"); sampleDomains = try c.req("sample_domains")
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

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        target = try c.req("target"); region = try c.req("region")
        nodeCount = try c.req("node_count"); reachableCount = try c.req("reachable_count")
        fastestNode = try c.opt("fastest_node"); fastestRttMs = try c.opt("fastest_rtt_ms")
        candidates = try c.req("candidates")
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

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        self.stateVersion = try c.req("state_version")
        self.rules = try c.opt("rules") ?? []
        self.nodePolicies = try c.opt("node_policies") ?? [:]
        self.servicePacks = try c.opt("service_packs") ?? []
        self.regionGroups = try c.opt("region_groups") ?? []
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

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        self.stateVersion = try c.req("state_version"); self.action = try c.req("action")
        self.ruleId = try c.opt("rule_id"); self.rule = try c.opt("rule")
        self.order = try c.opt("order"); self.nodeName = try c.opt("node_name")
        self.nodePolicy = try c.opt("node_policy"); self.rulesCount = try c.int("rules_count")
        self.persisted = try c.flag("persisted"); self.rules = try c.opt("rules") ?? []
        self.nodePolicies = try c.opt("node_policies") ?? [:]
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

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        stateVersion = try c.req("state_version"); inputTarget = try c.req("input_target")
        canonicalHost = try c.req("canonical_host"); port = try c.opt("port")
        path = try c.opt("path"); app = try c.opt("app")
        mode = try c.req("mode"); matchedLayer = try c.opt("matched_layer")
        matchedRuleId = try c.opt("matched_rule_id"); matchedRule = try c.req("matched_rule")
        matchedSource = try c.opt("matched_source"); targetPolicy = try c.req("target_policy")
        resolvedOutbound = try c.opt("resolved_outbound"); failClosed = try c.req("fail_closed")
        failClosedReason = try c.opt("fail_closed_reason"); fallbackCandidates = try c.req("fallback_candidates")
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
