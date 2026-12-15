// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Foreground routing modes exposed in the UI segmented switch (Rule | Global).
/// `RoutingMode.direct` stays decodable for backend/legacy compatibility and rule actions.
public extension RoutingMode {
    static let uiModes: [RoutingMode] = [.rule, .global]
}

/// Transparent 4-layer routing attribution returned by Wave 16A `rules.test`.
public enum MatchedLayer: String, Decodable, Equatable, Sendable {
    case antiSelfLockout = "anti_self_lockout"
    case nodePolicy = "node_policy"
    case userRule = "user_rule"
    case globalDefault = "global_default"
}

/// Wire view of a condition inside `NodePolicyView` (`allow_only` / `direct_bypass`),
/// matching `flx_core::UserRuleConditionView`.
public struct UserRuleConditionView: Decodable, Equatable, Sendable, Identifiable {
    public let conditionType: String
    public let value: String
    public let host: String?
    public let port: UInt16?
    public let pathPrefix: String?
    public let process: String?
    public let targetHost: String?
    public let includeChildren: Bool?

    public var id: String { "\(conditionType):\(value)" }

    enum CodingKeys: String, CodingKey {
        case conditionType = "type"
        case value
        case host
        case port
        case pathPrefix = "path_prefix"
        case process
        case targetHost = "target_host"
        case includeChildren = "include_children"
    }

    public init(
        conditionType: String,
        value: String,
        host: String? = nil,
        port: UInt16? = nil,
        pathPrefix: String? = nil,
        process: String? = nil,
        targetHost: String? = nil,
        includeChildren: Bool? = nil
    ) {
        self.conditionType = conditionType
        self.value = value
        self.host = host
        self.port = port
        self.pathPrefix = pathPrefix
        self.process = process
        self.targetHost = targetHost
        self.includeChildren = includeChildren
    }

    public func toConditionInput() -> UserRuleConditionInput {
        switch conditionType.lowercased() {
        case "service_pack":
            return .servicePack(id: value)
        case "app_process":
            return .appProcess(nameOrBundle: value, includeChildren: includeChildren ?? true)
        case "ip_cidr":
            return .ipCidr(cidr: value)
        case "api_endpoint":
            return .apiEndpoint(
                host: host ?? RuleTargetFormatter.extractDisplayHost(from: value),
                port: port,
                pathPrefix: pathPrefix
            )
        case "process_and_target":
            return .processAndTarget(
                process: process ?? value,
                targetHost: targetHost ?? ""
            )
        default:
            return .domainSuffix(domain: value)
        }
    }
}

/// Persistent per-node exclusive policy returned by Wave 16A `rules.list` / `rules.set`,
/// matching `flx_core::NodePolicyView`.
public struct NodePolicyView: Decodable, Equatable, Sendable, Identifiable {
    public let nodeName: String
    public let modeOverride: NodeOverridePolicy
    public let allowOnly: [UserRuleConditionView]
    public let directBypass: [UserRuleConditionView]

    public var id: String { nodeName }

    public var isEmpty: Bool {
        modeOverride == .followGlobal && allowOnly.isEmpty && directBypass.isEmpty
    }

    public var customConditionCount: Int {
        allowOnly.count + directBypass.count
    }

    enum CodingKeys: String, CodingKey {
        case nodeName = "node_name"
        case modeOverride = "mode_override"
        case allowOnly = "allow_only"
        case directBypass = "direct_bypass"
    }

    public init(
        nodeName: String,
        modeOverride: NodeOverridePolicy = .followGlobal,
        allowOnly: [UserRuleConditionView] = [],
        directBypass: [UserRuleConditionView] = []
    ) {
        self.nodeName = nodeName
        self.modeOverride = modeOverride
        self.allowOnly = allowOnly
        self.directBypass = directBypass
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        self.nodeName = try c.decode(String.self, forKey: .nodeName)
        self.modeOverride = try c.decodeIfPresent(NodeOverridePolicy.self, forKey: .modeOverride) ?? .followGlobal
        self.allowOnly = try c.decodeIfPresent([UserRuleConditionView].self, forKey: .allowOnly) ?? []
        self.directBypass = try c.decodeIfPresent([UserRuleConditionView].self, forKey: .directBypass) ?? []
    }

    public func toInput() -> NodePolicyInput {
        NodePolicyInput(
            modeOverride: modeOverride,
            allowOnly: allowOnly.map { $0.toConditionInput() },
            directBypass: directBypass.map { $0.toConditionInput() }
        )
    }
}

/// Ingress payload sent to `rules.set` (`action: "set_node_policy"`).
public struct NodePolicyInput: Equatable, Sendable {
    public let modeOverride: NodeOverridePolicy
    public let allowOnly: [UserRuleConditionInput]
    public let directBypass: [UserRuleConditionInput]

    public var isEmpty: Bool {
        modeOverride == .followGlobal && allowOnly.isEmpty && directBypass.isEmpty
    }

    public init(
        modeOverride: NodeOverridePolicy = .followGlobal,
        allowOnly: [UserRuleConditionInput] = [],
        directBypass: [UserRuleConditionInput] = []
    ) {
        self.modeOverride = modeOverride
        self.allowOnly = allowOnly
        self.directBypass = directBypass
    }

    public func toJSONValue() -> JSONValue {
        .object([
            "mode_override": .string(modeOverride.rawValue),
            "allow_only": .array(allowOnly.map { $0.toJSONValue() }),
            "direct_bypass": .array(directBypass.map { $0.toJSONValue() })
        ])
    }
}

/// Structured breakdown of an API endpoint string (`host`, optional `port`, optional `pathPrefix`).
public struct ParsedApiEndpoint: Equatable, Sendable {
    public let host: String
    public let port: UInt16?
    public let pathPrefix: String?

    public var summary: String {
        let hostText = host.contains(":") ? "[\(host)]" : host
        var out = hostText
        if let port {
            out += ":\(port)"
        }
        if let pathPrefix {
            out += pathPrefix
        }
        return out
    }
}

public extension RuleTargetFormatter {
    /// Parse a user API endpoint input such as `api.openai.com:443/v1`,
    /// `https://generativelanguage.googleapis.com/v1beta`, or `[2001:db8::1]:8443/v1`
    /// into canonical `host`, optional `port`, and optional `pathPrefix` (zero regex).
    static func parseApiEndpoint(from raw: String) -> ParsedApiEndpoint? {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, !containsForbiddenEndpointChar(trimmed) else { return nil }

        let afterScheme: String
        if let schemeRange = trimmed.range(of: "://") {
            afterScheme = String(trimmed[schemeRange.upperBound...])
        } else {
            afterScheme = trimmed
        }
        guard !afterScheme.isEmpty else { return nil }

        let authority: String
        let remainder: String
        if let splitIdx = afterScheme.firstIndex(where: { $0 == "/" || $0 == "?" || $0 == "#" }) {
            authority = String(afterScheme[..<splitIdx])
            remainder = String(afterScheme[splitIdx...])
        } else {
            authority = afterScheme
            remainder = ""
        }
        let hostport: String
        if let atIdx = authority.lastIndex(of: "@") {
            hostport = String(authority[authority.index(after: atIdx)...])
        } else {
            hostport = authority
        }
        guard !hostport.isEmpty else { return nil }

        let host: String
        var explicitPort: UInt16?
        if hostport.hasPrefix("[") {
            guard let closeIdx = hostport.firstIndex(of: "]") else { return nil }
            host = String(hostport[hostport.index(after: hostport.startIndex)..<closeIdx]).lowercased()
            let suffix = String(hostport[hostport.index(after: closeIdx)...])
            if !suffix.isEmpty {
                guard suffix.hasPrefix(":"),
                      let p = parseStrictPort(String(suffix.dropFirst())) else {
                    return nil
                }
                explicitPort = p
            }
        } else if let colonIdx = hostport.firstIndex(of: ":"),
                  colonIdx == hostport.lastIndex(of: ":") {
            host = String(hostport[..<colonIdx]).lowercased()
            guard let p = parseStrictPort(String(hostport[hostport.index(after: colonIdx)...])) else {
                return nil
            }
            explicitPort = p
        } else {
            host = hostport.lowercased()
        }

        let cleanHost = host.trimmingCharacters(in: CharacterSet(charactersIn: "."))
        guard !cleanHost.isEmpty, cleanHost.utf8.count <= 253 else { return nil }
        guard !cleanHost.contains("\\") else { return nil }

        var pathPrefix: String?
        if remainder.hasPrefix("/") {
            let pathOnly = String(remainder.prefix { $0 != "?" && $0 != "#" })
            guard let normalized = normalizePathPrefix(pathOnly) else { return nil }
            pathPrefix = normalized
        }

        return ParsedApiEndpoint(host: cleanHost, port: explicitPort, pathPrefix: pathPrefix)
    }

    static func parseApiEndpointCondition(from raw: String) -> UserRuleConditionInput? {
        guard let parsed = parseApiEndpoint(from: raw) else { return nil }
        return .apiEndpoint(host: parsed.host, port: parsed.port, pathPrefix: parsed.pathPrefix)
    }

    static func parseProcessAndTargetCondition(
        process rawProcess: String,
        target rawTarget: String
    ) -> UserRuleConditionInput? {
        let proc = rawProcess.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !proc.isEmpty,
              proc.utf8.count <= 256,
              !proc.unicodeScalars.contains(where: { $0.value < 0x20 || $0.value == 0x7F }) else {
            return nil
        }
        let host = extractDisplayHost(from: rawTarget)
        guard !host.isEmpty, host.utf8.count <= 253, !containsForbiddenEndpointChar(host) else {
            return nil
        }
        return .processAndTarget(process: proc, targetHost: host)
    }

    /// Classify a quick per-node policy entry (for `allow_only` / `direct_bypass`):
    /// - When `isApp` is true -> `app_process`
    /// - When input has a non-root path or explicit `:port` on a domain (not CIDR/IP) -> `api_endpoint`
    /// - Otherwise -> `ip_cidr` or `domain_suffix` via `parseHostOrCidrCondition`.
    static func parseNodePolicyCondition(from raw: String, isApp: Bool = false) -> UserRuleConditionInput? {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }
        if isApp {
            guard trimmed.utf8.count <= 256,
                  !trimmed.unicodeScalars.contains(where: { $0.value < 0x20 || $0.value == 0x7F }) else {
                return nil
            }
            return .appProcess(nameOrBundle: trimmed, includeChildren: true)
        }
        // Check CIDR first so `10.0.0.0/8` is never mistaken for an API path
        if let hostOrCidr = parseHostOrCidrCondition(from: trimmed),
           case .ipCidr = hostOrCidr {
            return hostOrCidr
        }
        if let ep = parseApiEndpoint(from: trimmed),
           (ep.port != nil || (ep.pathPrefix != nil && ep.pathPrefix != "/")) {
            return .apiEndpoint(host: ep.host, port: ep.port, pathPrefix: ep.pathPrefix)
        }
        return parseHostOrCidrCondition(from: trimmed)
    }

    private static func containsForbiddenEndpointChar(_ text: String) -> Bool {
        text.unicodeScalars.contains { scalar in
            scalar.value <= 0x20
                || scalar.value == 0x7F
                || scalar == "\\"
                || (scalar.value >= 0x200B && scalar.value <= 0x200F)
                || scalar.value == 0xFEFF
        }
    }

    private static func parseStrictPort(_ raw: String) -> UInt16? {
        guard !raw.isEmpty, raw.allSatisfy({ $0 >= "0" && $0 <= "9" }),
              let value = UInt16(raw), value >= 1 else {
            return nil
        }
        return value
    }

    private static func normalizePathPrefix(_ raw: String) -> String? {
        guard raw.hasPrefix("/"),
              raw.utf8.count <= 512,
              !containsForbiddenEndpointChar(raw),
              !raw.contains("?"),
              !raw.contains("#"),
              !raw.contains("//") else {
            return nil
        }
        let segments = raw.split(separator: "/", omittingEmptySubsequences: true)
        if segments.contains(where: { $0 == "." || $0 == ".." }) {
            return nil
        }
        if segments.isEmpty {
            return "/"
        }
        return "/" + segments.joined(separator: "/")
    }
}
