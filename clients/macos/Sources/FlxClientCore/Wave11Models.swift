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
public struct UserRuleView: FlxJsonDecodable, FlxTestEquatable, Identifiable {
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

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        id = d.reqStr("id"); enabled = d.reqBool("enabled")
        host = d.optStr("host"); port = d.optU16("port")
        process = d.optStr("process"); outbound = d.reqStr("outbound")
        note = d.optStr("note"); conditionType = d.reqStr("condition_type")
        conditionValue = d.reqStr("condition_value"); includeChildren = d.optBool("include_children")
        pathPrefix = d.optStr("path_prefix"); targetHost = d.optStr("target_host")
        guard d.ok else { return nil }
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
        switch _flxLow(conditionType) {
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
public struct ServicePackSummary: FlxJsonDecodable, FlxTestEquatable, Identifiable {
    public let id: String
    public let displayName: String
    public let category: String
    public let recommendedTarget: String
    public let domainCount: Int
    public let sampleDomains: [String]

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        id = d.reqStr("id"); displayName = d.reqStr("display_name")
        category = d.reqStr("category"); recommendedTarget = d.reqStr("recommended_target")
        domainCount = d.reqInt("domain_count"); sampleDomains = d.reqArr("sample_domains")
        guard d.ok else { return nil }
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
public struct RegionGroupSummary: FlxJsonDecodable, FlxTestEquatable, Identifiable {
    public let target: String
    public let region: String
    public let nodeCount: Int
    public let reachableCount: Int
    public let fastestNode: String?
    public let fastestRttMs: UInt64?
    public let candidates: [String]

    public var id: String { target }

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        target = d.reqStr("target"); region = d.reqStr("region")
        nodeCount = d.reqInt("node_count"); reachableCount = d.reqInt("reachable_count")
        fastestNode = d.optStr("fastest_node"); fastestRttMs = d.optU64("fastest_rtt_ms")
        candidates = d.reqArr("candidates")
        guard d.ok else { return nil }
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
public struct RulesListResult: FlxJsonDecodable, FlxTestEquatable {
    public let stateVersion: UInt64
    public let rules: [UserRuleView]
    public let nodePolicies: [String: NodePolicyView]
    public let servicePacks: [ServicePackSummary]
    public let regionGroups: [RegionGroupSummary]

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        stateVersion = d.reqU64("state_version")
        rules = d.list("rules", UserRuleView.self)
        nodePolicies = d.objMap("node_policies", NodePolicyView.self)
        servicePacks = d.list("service_packs", ServicePackSummary.self)
        regionGroups = d.list("region_groups", RegionGroupSummary.self)
        guard d.ok else { return nil }
    }
}

/// Decoded facts from `rules.set` (`upsert`, `delete`, `toggle`, `reorder`, `set_node_policy`, `delete_node_policy`).
public struct RulesSetResult: FlxJsonDecodable, FlxTestEquatable {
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

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        stateVersion = d.reqU64("state_version"); action = d.reqStr("action")
        ruleId = d.optStr("rule_id"); rule = d.optObj("rule", UserRuleView.self)
        order = d.optArr("order"); nodeName = d.optStr("node_name")
        nodePolicy = d.optObj("node_policy", NodePolicyView.self); rulesCount = d.int("rules_count")
        persisted = d.flag("persisted"); rules = d.list("rules", UserRuleView.self)
        nodePolicies = d.objMap("node_policies", NodePolicyView.self)
        guard d.ok else { return nil }
    }
}

/// Decoded facts from `rules.test`.
public struct RulesTestResult: FlxJsonDecodable, FlxTestEquatable {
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

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        stateVersion = d.reqU64("state_version"); inputTarget = d.reqStr("input_target")
        canonicalHost = d.reqStr("canonical_host"); port = d.optU16("port")
        path = d.optStr("path"); app = d.optStr("app")
        mode = d.reqStr("mode"); matchedLayer = d.optEnum("matched_layer", MatchedLayer.self)
        matchedRuleId = d.optStr("matched_rule_id"); matchedRule = d.reqStr("matched_rule")
        matchedSource = d.optStr("matched_source"); targetPolicy = d.reqStr("target_policy")
        resolvedOutbound = d.optStr("resolved_outbound"); failClosed = d.reqBool("fail_closed")
        failClosedReason = d.optStr("fail_closed_reason"); fallbackCandidates = d.reqArr("fallback_candidates")
        guard d.ok else { return nil }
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
public struct DroppedAppDraft: FlxTestEquatable {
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
        var text = _flxTrim(raw)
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
