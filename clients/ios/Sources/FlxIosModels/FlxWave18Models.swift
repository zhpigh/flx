// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Routing modes matching `flx_core::RoutingMode` and Stage-1 SSOT (`rule | global | direct`).
public enum FlxRoutingMode: String, Codable, CaseIterable, Equatable, Sendable, Identifiable {
    case rule
    case global
    case direct

    public var id: String { rawValue }
    public static let uiModes: [FlxRoutingMode] = [.rule, .global, .direct]

    public static func normalizeForeground(_ raw: String) -> FlxRoutingMode {
        switch raw.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
        case "global": return .global
        case "direct": return .direct
        default: return .rule
        }
    }
}

public enum FlxNodeStrategy: String, Codable, CaseIterable, Equatable, Sendable, Identifiable {
    case fastest
    case failover
    case random

    public var id: String { rawValue }
}

public enum FlxNodeSortMode: String, Codable, CaseIterable, Equatable, Sendable, Identifiable {
    case `default`
    case latencyAsc = "latency"
    case nameAsc = "name"
    case regionAsc = "region"
    public var id: String { rawValue }
}

public enum FlxNodeFilterScope: String, Codable, CaseIterable, Equatable, Sendable, Identifiable {
    case all
    case reachable
    case region
    case proto = "protocol"
    public var id: String { rawValue }
}

/// Transparent 4-layer routing attribution aligned with `contracts/rpc-contract-vectors.json`.
public enum FlxMatchedLayer: String, Codable, CaseIterable, Equatable, Sendable {
    case antiSelfLockout = "anti_self_lockout"
    case nodePolicy = "node_policy"
    case userRule = "user_rule"
    case globalDefault = "global_default"
}

public enum FlxNodePolicyMode: String, Codable, CaseIterable, Equatable, Sendable, Identifiable {
    case followGlobal = "follow_global"
    case forceGlobal = "force_global"
    case ruleOnly = "rule_only"
    public var id: String { rawValue }
}

public enum FlxRuleConditionType: String, Codable, CaseIterable, Equatable, Sendable, Identifiable {
    case servicePack = "service_pack"
    case appProcess = "app_process"
    case domainSuffix = "domain_suffix"
    case ipCidr = "ip_cidr"
    case apiEndpoint = "api_endpoint"
    case processAndTarget = "process_and_target"
    public var id: String { rawValue }
}

/// Client-side mirror of `crates/flx-core/src/config/placeholder.rs` so airport announcement banners
/// and dummy loopback/Fake-IP placeholder records are never picked by Auto Select.
public enum FlxPlaceholderNodeDetector {
    private static let keywords: [String] = [
        "traffic reset", "expire date", "expiration", "remaining", "days left",
        "next reset", "reset date", "剩余流量", "流量剩余", "套餐到期",
        "到期时间", "过期时间", "距离下次重置", "下次重置", "官网", "重置",
        "永久域名", "最新地址", "公告", "续费", "有效期", "节点更新"
    ]

    public static func isPlaceholderName(_ name: String) -> Bool {
        let lower = name.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        guard !lower.isEmpty else { return false }
        if keywords.contains(where: { lower.contains($0) }) { return true }
        let compact = String(lower.filter { !$0.isWhitespace })
        return ["gb|", "tb|", "mb|", "gb/", "tb/", "mb/"].contains(where: { compact.contains($0) })
    }

    public static func isPlaceholderServer(_ server: String) -> Bool {
        let s = server.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        if s.isEmpty || s == "localhost" || s.hasSuffix(".localhost") { return true }
        if s == "::" || s == "::1" || s == "[::]" || s == "[::1]" { return true }
        let parts = s.split(separator: ".", omittingEmptySubsequences: false)
        if parts.count == 4, let o0 = UInt8(parts[0]), let o1 = UInt8(parts[1]),
           UInt8(parts[2]) != nil, UInt8(parts[3]) != nil {
            if o0 == 0 || o0 == 127 { return true }
            if o0 == 198 && (o1 == 18 || o1 == 19) { return true }
        }
        return false
    }

    public static func isPlaceholder(name: String, server: String, port: UInt16) -> Bool {
        let lower = name.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        if lower == "direct" || lower == "reject" { return false }
        return port == 0 || isPlaceholderServer(server) || isPlaceholderName(name)
    }
}

public struct FlxOutboundNode: Codable, Equatable, Sendable, Identifiable {
    public let name: String
    public let server: String
    public let port: UInt16
    public let proto: String
    public let regionIso: String
    public let group: String
    public let lastRttMs: Int?
    public let isBuiltin: Bool
    public let isInfoNode: Bool

    public var id: String { name }

    public var isInfoPlaceholder: Bool {
        !isBuiltin && (isInfoNode || FlxPlaceholderNodeDetector.isPlaceholder(name: name, server: server, port: port))
    }

    public init(
        name: String,
        server: String,
        port: UInt16,
        proto: String,
        regionIso: String,
        group: String = "default",
        lastRttMs: Int? = nil,
        isBuiltin: Bool = false,
        isInfoNode: Bool = false
    ) {
        self.name = name
        self.server = server
        self.port = port
        self.proto = proto
        self.regionIso = regionIso
        self.group = group
        self.lastRttMs = lastRttMs
        self.isBuiltin = isBuiltin
        self.isInfoNode = isInfoNode
    }
}

public struct FlxRuleCondition: Codable, Equatable, Sendable, Identifiable {
    public let type: FlxRuleConditionType
    public let value: String
    public let host: String?
    public let port: UInt16?
    public let pathPrefix: String?
    public let process: String?
    public let targetHost: String?
    public let includeChildren: Bool?

    public var id: String { "\(type.rawValue):\(value)" }

    public init(
        type: FlxRuleConditionType,
        value: String,
        host: String? = nil,
        port: UInt16? = nil,
        pathPrefix: String? = nil,
        process: String? = nil,
        targetHost: String? = nil,
        includeChildren: Bool? = nil
    ) {
        self.type = type
        self.value = value
        self.host = host
        self.port = port
        self.pathPrefix = pathPrefix
        self.process = process
        self.targetHost = targetHost
        self.includeChildren = includeChildren
    }

    public func toWireDict() -> [String: Any] {
        switch type {
        case .servicePack:
            return ["type": "service_pack", "id": value]
        case .appProcess:
            return ["type": "app_process", "name_or_bundle": value, "include_children": includeChildren ?? true]
        case .ipCidr:
            return ["type": "ip_cidr", "cidr": value]
        case .apiEndpoint:
            var d: [String: Any] = ["type": "api_endpoint", "host": host ?? value]
            if let port { d["port"] = Int(port) }
            if let pathPrefix, !pathPrefix.isEmpty { d["path_prefix"] = pathPrefix }
            return d
        case .processAndTarget:
            return ["type": "process_and_target", "process": process ?? value, "target_host": targetHost ?? ""]
        case .domainSuffix:
            return ["type": "domain_suffix", "domain": value]
        }
    }
}

public struct FlxUserRule: Codable, Equatable, Sendable, Identifiable {
    public let id: String
    public var enabled: Bool
    public var condition: FlxRuleCondition
    public var outbound: String

    public init(id: String, enabled: Bool = true, condition: FlxRuleCondition, outbound: String) {
        self.id = id
        self.enabled = enabled
        self.condition = condition
        self.outbound = outbound
    }
}

public struct FlxNodePolicy: Codable, Equatable, Sendable, Identifiable {
    public let nodeName: String
    public var modeOverride: FlxNodePolicyMode
    public var allowOnly: [FlxRuleCondition]
    public var directBypass: [FlxRuleCondition]

    public var id: String { nodeName }

    public init(
        nodeName: String,
        modeOverride: FlxNodePolicyMode = .followGlobal,
        allowOnly: [FlxRuleCondition] = [],
        directBypass: [FlxRuleCondition] = []
    ) {
        self.nodeName = nodeName
        self.modeOverride = modeOverride
        self.allowOnly = allowOnly
        self.directBypass = directBypass
    }
}

public struct FlxRuleTestOutcome: Codable, Equatable, Sendable {
    public let inputTarget: String
    public let canonicalHost: String
    public let matchedLayer: FlxMatchedLayer
    public let matchedRuleId: String?
    public let resolvedOutbound: String
    public let failClosed: Bool
    public let fallbackCandidates: [String]

    public init(
        inputTarget: String,
        canonicalHost: String,
        matchedLayer: FlxMatchedLayer,
        matchedRuleId: String?,
        resolvedOutbound: String,
        failClosed: Bool = false,
        fallbackCandidates: [String] = []
    ) {
        self.inputTarget = inputTarget
        self.canonicalHost = canonicalHost
        self.matchedLayer = matchedLayer
        self.matchedRuleId = matchedRuleId
        self.resolvedOutbound = resolvedOutbound
        self.failClosed = failClosed
        self.fallbackCandidates = fallbackCandidates
    }
}
