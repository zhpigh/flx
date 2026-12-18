// SPDX-License-Identifier: Apache-2.0

import Foundation

// MARK: - Wave 30B Sovereign Feedback Models (Direct JSONValue parsing, zero Codable bloat)

public enum FeedbackKind: String, CaseIterable, Identifiable, Equatable, Sendable {
    case bug
    case feature
    case friction

    public var id: String { rawValue }
}

public enum FeedbackChannel: String, CaseIterable, Identifiable, Equatable, Sendable {
    case anonymousRelay = "anonymous-relay"
    case githubUrl = "github-url"
    case mailto = "mailto"
    case localBundle = "local-bundle"

    public var id: String { rawValue }
}

public struct RedactionSummary: FlxTestEquatable {
    public let urlsStripped, secretsStripped, pathsStripped, ipsStripped, totalRedactions: Int
    public let verified: Bool

    public init(
        urlsStripped: Int = 0, secretsStripped: Int = 0, pathsStripped: Int = 0,
        ipsStripped: Int = 0, totalRedactions: Int = 0, verified: Bool = false
    ) {
        self.urlsStripped = urlsStripped; self.secretsStripped = secretsStripped
        self.pathsStripped = pathsStripped; self.ipsStripped = ipsStripped
        self.totalRedactions = totalRedactions; self.verified = verified
    }

    public init(json: JSONValue?) {
        self.urlsStripped = json?["urls_and_subs_stripped"]?.w31Int ?? 0
        self.secretsStripped = json?["secrets_and_keys_stripped"]?.w31Int ?? 0
        self.pathsStripped = json?["paths_and_users_stripped"]?.w31Int ?? 0
        self.ipsStripped = json?["ips_and_hosts_stripped"]?.w31Int ?? 0
        self.totalRedactions = json?["total_redactions"]?.w31Int ?? 0
        self.verified = json?["verified"]?.boolValue ?? false
    }
}

public struct FeedbackPreviewData: FlxTestEquatable {
    public let id, jsonPlaintext, markdownBundle, relayEndpoint: String
    public let redaction: RedactionSummary
    public let relayBytes, relayMaxBytes: Int
    public let relayWithinLimit: Bool
    public let githubIssueUrl, githubDiscussionUrl, mailtoUrl, mailtoRecipient: String

    public init?(json: JSONValue?) {
        guard let json, let id = json["payload"]?["id"]?.stringValue, !id.isEmpty else { return nil }
        self.id = id
        self.jsonPlaintext = json["json_plaintext"]?.stringValue ?? ""
        self.markdownBundle = json["markdown_bundle"]?.stringValue ?? ""
        self.redaction = RedactionSummary(json: json["redaction_report"])
        let ch = json["channels"]; let relay = ch?["anonymous_relay"]
        self.relayEndpoint = relay?["endpoint"]?.stringValue ?? ""
        self.relayBytes = relay?["payload_bytes"]?.w31Int ?? 0
        self.relayMaxBytes = relay?["max_bytes"]?.w31Int ?? 65_536
        self.relayWithinLimit = relay?["within_limit"]?.boolValue ?? true
        self.githubIssueUrl = ch?["github"]?["issue_url"]?.stringValue ?? ""
        self.githubDiscussionUrl = ch?["github"]?["discussion_url"]?.stringValue ?? ""
        self.mailtoUrl = ch?["mailto"]?["mailto_url"]?.stringValue ?? ""
        self.mailtoRecipient = ch?["mailto"]?["recipient"]?.stringValue ?? ""
    }
}

public struct CrashNoticeView: FlxTestEquatable, Identifiable {
    public let id, appVersion, os, module, errorCode, stackSummary: String
    public let exitCode: Int?
    public let createdUnixSecs: UInt64
    public let redactionVerified: Bool

    public init?(json: JSONValue?) {
        guard let json, let id = json["id"]?.stringValue, !id.isEmpty else { return nil }
        self.id = id
        self.appVersion = json["app_version"]?.stringValue ?? ""
        self.os = json["os"]?.stringValue ?? ""
        self.module = json["module"]?.stringValue ?? ""
        self.errorCode = json["error_code"]?.stringValue ?? ""
        self.exitCode = json["exit_code"]?.w31Int
        self.stackSummary = json["stack_summary"]?.stringValue ?? ""
        self.createdUnixSecs = json["created_unix_secs"]?.uint64Value ?? 0
        self.redactionVerified = json["redaction_verified"]?.boolValue ?? false
    }

    public init(
        id: String, appVersion: String, os: String, module: String, errorCode: String,
        exitCode: Int? = nil, stackSummary: String = "", createdUnixSecs: UInt64 = 0,
        redactionVerified: Bool = true
    ) {
        self.id = id; self.appVersion = appVersion; self.os = os; self.module = module
        self.errorCode = errorCode; self.exitCode = exitCode; self.stackSummary = stackSummary
        self.createdUnixSecs = createdUnixSecs; self.redactionVerified = redactionVerified
    }
}

public struct FeedbackSubmitOutcome: FlxTestEquatable {
    public let feedbackId, channel: String
    public let outboundSent, pendingCrashCleared: Bool
    public let githubIssueUrl, mailtoUrl, bundleJsonPath, bundleMarkdownPath: String?

    public init?(facts: JSONValue) {
        guard let fid = facts["feedback_id"]?.stringValue, !fid.isEmpty else { return nil }
        self.feedbackId = fid
        self.channel = facts["channel"]?.stringValue ?? ""
        self.outboundSent = facts["outbound_sent"]?.boolValue ?? false
        self.pendingCrashCleared = facts["pending_crash_cleared"]?.boolValue ?? false
        self.githubIssueUrl = facts["github"]?["issue_url"]?.stringValue
        self.mailtoUrl = facts["mailto"]?["mailto_url"]?.stringValue
        self.bundleJsonPath = facts["bundle_files"]?["json_path"]?.stringValue
        self.bundleMarkdownPath = facts["bundle_files"]?["markdown_path"]?.stringValue
    }
}

// MARK: - Wave 31B Multi-Circle & Custom Outbound Group Models

public enum OutboundGroupStrategy: String, CaseIterable, Identifiable, Equatable, Sendable {
    case fastest = "fastest"
    case failover = "failover"
    case loadBalance = "load_balance"

    public var id: String { rawValue }
}

public enum OutagePolicy: String, CaseIterable, Identifiable, Equatable, Sendable {
    case strictHold = "strict_hold"
    case fallbackDefault = "fallback_default"

    public var id: String { rawValue }
}

public enum VpnShareMode: String, CaseIterable, Identifiable, Equatable, Sendable {
    case disabled = "disabled"
    case exitOnly = "exit_only"
    case fullSubSync = "full_sub_sync"

    public var id: String { rawValue }
    public static let activeModes: [VpnShareMode] = [.exitOnly, .fullSubSync]
}

public struct OutboundGroupView: FlxTestEquatable, Identifiable {
    public let groupId, name, kind: String
    public let enabled: Bool
    public let nodeIds: [String]
    public let strategy: OutboundGroupStrategy
    public let outagePolicy: OutagePolicy
    public let bindings: [String]
    public let updatedAtMs: UInt64
    public var id: String { groupId }

    public init?(json: JSONValue?) {
        guard let json, let gid = json["group_id"]?.stringValue, !gid.isEmpty else { return nil }
        self.groupId = gid
        self.name = json["name"]?.stringValue ?? gid
        self.kind = json["kind"]?.stringValue ?? "named"
        self.enabled = json["enabled"]?.boolValue ?? true
        self.nodeIds = json["node_ids"]?.w31StringArray ?? []
        self.strategy = OutboundGroupStrategy(rawValue: json["strategy"]?.stringValue ?? "") ?? .fastest
        self.outagePolicy = OutagePolicy(rawValue: json["outage_policy"]?.stringValue ?? "") ?? .strictHold
        self.bindings = json["bindings"]?.w31StringArray ?? []
        self.updatedAtMs = json["updated_at_ms"]?.uint64Value ?? 0
    }

    public init(
        groupId: String, name: String, kind: String = "named", enabled: Bool = true,
        nodeIds: [String], strategy: OutboundGroupStrategy = .fastest,
        outagePolicy: OutagePolicy = .strictHold, bindings: [String] = [], updatedAtMs: UInt64 = 0
    ) {
        self.groupId = groupId; self.name = name; self.kind = kind; self.enabled = enabled
        self.nodeIds = nodeIds; self.strategy = strategy; self.outagePolicy = outagePolicy
        self.bindings = bindings; self.updatedAtMs = updatedAtMs
    }
}

public struct CircleItemView: FlxTestEquatable, Identifiable {
    public let circleId, displayName, ownerActor, rootKeyId, pairCodeId: String
    public let enabled: Bool
    public let subnetSlot, peerCount: Int
    public let subnetCidr, gatewayIp, dnsSuffix, isolationPolicy: String
    public let vpnShareMode: VpnShareMode
    public let vpnShareTargetGroupId: String?
    public var id: String { circleId }
    public var isPersonal: Bool { circleId == "personal" }
    public var isVpnShareEnabled: Bool { vpnShareMode != .disabled }

    public init?(json: JSONValue?) {
        guard let json, let cid = json["circle_id"]?.stringValue, !cid.isEmpty else { return nil }
        self.circleId = cid
        self.displayName = json["display_name"]?.stringValue ?? cid
        self.ownerActor = json["owner_actor"]?.stringValue ?? ""
        self.enabled = json["enabled"]?.boolValue ?? true
        self.rootKeyId = json["root_key_id"]?.stringValue ?? ""
        self.pairCodeId = json["pair_code_id"]?.stringValue ?? ""
        self.subnetSlot = json["subnet_slot"]?.w31Int ?? 0
        self.subnetCidr = json["subnet_cidr"]?.stringValue ?? ""
        self.gatewayIp = json["gateway_ip"]?.stringValue ?? ""
        self.dnsSuffix = json["dns_suffix"]?.stringValue ?? ""
        self.isolationPolicy = json["isolation_policy"]?.stringValue ?? "hard_isolated"
        let pol = json["vpn_share_policy"]
        self.vpnShareMode = VpnShareMode(rawValue: pol?["mode"]?.stringValue ?? "") ?? .disabled
        self.vpnShareTargetGroupId = pol?["target_group_id"]?.stringValue
        self.peerCount = json["peer_count"]?.w31Int ?? 0
    }

    public init(
        circleId: String, displayName: String, enabled: Bool = true, subnetCidr: String = "100.64.1.0/24",
        dnsSuffix: String = "personal.flx", vpnShareMode: VpnShareMode = .disabled,
        vpnShareTargetGroupId: String? = nil, peerCount: Int = 0
    ) {
        self.circleId = circleId; self.displayName = displayName; self.ownerActor = "human"
        self.enabled = enabled; self.rootKeyId = ""; self.pairCodeId = ""
        self.subnetSlot = 1; self.subnetCidr = subnetCidr; self.gatewayIp = "100.64.1.1"
        self.dnsSuffix = dnsSuffix; self.isolationPolicy = "hard_isolated"
        self.vpnShareMode = vpnShareMode; self.vpnShareTargetGroupId = vpnShareTargetGroupId
        self.peerCount = peerCount
    }
}

public struct ActiveExitGroupItem: FlxTestEquatable, Identifiable {
    public let groupId, name, kind: String
    public let strategy: OutboundGroupStrategy
    public let outagePolicy: OutagePolicy
    public let poolSize, healthyCount, bindingCount: Int
    public var id: String { groupId }

    public init?(json: JSONValue?) {
        guard let json, let gid = json["group_id"]?.stringValue, !gid.isEmpty else { return nil }
        self.groupId = gid
        self.name = json["name"]?.stringValue ?? gid
        self.kind = json["kind"]?.stringValue ?? "named"
        self.strategy = OutboundGroupStrategy(rawValue: json["strategy"]?.stringValue ?? "") ?? .fastest
        self.outagePolicy = OutagePolicy(rawValue: json["outage_policy"]?.stringValue ?? "") ?? .strictHold
        self.poolSize = json["pool_size"]?.w31Int ?? 0
        self.healthyCount = json["healthy_count"]?.w31Int ?? 0
        self.bindingCount = json["binding_count"]?.w31Int ?? 0
    }

    public init(
        groupId: String, name: String, kind: String = "named", strategy: OutboundGroupStrategy = .fastest,
        outagePolicy: OutagePolicy = .strictHold, poolSize: Int, healthyCount: Int, bindingCount: Int = 0
    ) {
        self.groupId = groupId; self.name = name; self.kind = kind; self.strategy = strategy
        self.outagePolicy = outagePolicy; self.poolSize = poolSize
        self.healthyCount = healthyCount; self.bindingCount = bindingCount
    }
}

public struct BorrowedCircleItem: FlxTestEquatable, Identifiable {
    public let circleId, displayName, shareMode, targetGroupId: String
    public let exposesSubscriptionSecrets: Bool
    public var id: String { circleId }

    public init?(json: JSONValue?) {
        guard let json, let cid = json["circle_id"]?.stringValue, !cid.isEmpty else { return nil }
        self.circleId = cid
        self.displayName = json["display_name"]?.stringValue ?? cid
        self.shareMode = json["share_mode"]?.stringValue ?? "exit_only"
        self.targetGroupId = json["target_group_id"]?.stringValue ?? ""
        self.exposesSubscriptionSecrets = json["exposes_subscription_secrets"]?.boolValue ?? false
    }

    public init(
        circleId: String, displayName: String, shareMode: String = "exit_only",
        targetGroupId: String, exposesSubscriptionSecrets: Bool = false
    ) {
        self.circleId = circleId; self.displayName = displayName; self.shareMode = shareMode
        self.targetGroupId = targetGroupId; self.exposesSubscriptionSecrets = exposesSubscriptionSecrets
    }
}

public struct ActiveExitSummaryView: FlxTestEquatable {
    public static let empty = ActiveExitSummaryView()

    public let activeGroupCount, borrowedCircleCount: Int
    public let ephemeralPoolActive, capsuleVisible: Bool
    public let activeGroups: [ActiveExitGroupItem]
    public let borrowedCircles: [BorrowedCircleItem]

    public init(
        activeGroupCount: Int = 0, borrowedCircleCount: Int = 0,
        ephemeralPoolActive: Bool = false, capsuleVisible: Bool = false,
        activeGroups: [ActiveExitGroupItem] = [], borrowedCircles: [BorrowedCircleItem] = []
    ) {
        self.activeGroupCount = activeGroupCount; self.borrowedCircleCount = borrowedCircleCount
        self.ephemeralPoolActive = ephemeralPoolActive; self.capsuleVisible = capsuleVisible
        self.activeGroups = activeGroups; self.borrowedCircles = borrowedCircles
    }

    public init(json: JSONValue?) {
        self.activeGroupCount = json?["active_group_count"]?.w31Int ?? 0
        self.borrowedCircleCount = json?["borrowed_circle_count"]?.w31Int ?? 0
        self.ephemeralPoolActive = json?["ephemeral_pool_active"]?.boolValue ?? false
        self.capsuleVisible = json?["capsule_visible"]?.boolValue ?? false
        self.activeGroups = (json?["active_groups"]?.w31Array ?? []).compactMap(ActiveExitGroupItem.init(json:))
        self.borrowedCircles = (json?["borrowed_circles"]?.w31Array ?? []).compactMap(BorrowedCircleItem.init(json:))
    }
}

/// Consolidated Wave 30B + 31B UI state held in a single `@Published` slot on `AppViewModel`
/// to keep Combine reflection metadata and Swift binary footprint minimal.
public struct Wave3031State: Sendable {
    public var isFeedbackSheetPresented: Bool = false
    public var feedbackFromPendingCrash: Bool = false
    public var pendingCrashNotice: CrashNoticeView? = nil
    public var pendingCrashPreview: FeedbackPreviewData? = nil
    public var feedbackPreview: FeedbackPreviewData? = nil
    public var isLoadingFeedbackPreview: Bool = false
    public var isSubmittingFeedback: Bool = false
    public var feedbackError: String? = nil
    public var lastFeedbackOutcome: FeedbackSubmitOutcome? = nil

    public var outboundGroups: [OutboundGroupView] = []
    public var isGroupSheetPresented: Bool = false
    public var editingGroup: OutboundGroupView? = nil
    public var draftGroupNodeIds: [String] = []
    public var selectedNodeIdsForPool: Set<String> = []
    public var isMutatingGroup: Bool = false

    public var circles: [CircleItemView] = []
    public var selectedCircleId: String = "personal"
    public var circlePeersByCircleId: [String: [MeshPeerRecord]] = [:]
    public var isNewCircleSheetPresented: Bool = false
    public var isMutatingCircle: Bool = false
    public var vpnShareNoticeCircleId: String? = nil

    public var activeExits: ActiveExitSummaryView = .empty
    public var masterSwitchInlineHint: MasterSwitchInlineHint? = nil
    public var isApplyingRecommendedRules: Bool = false

    public init() {}
}

public enum Wave3031Slug {
    private static let reserved: Set<String> = [
        "localhost", "local", "flx", "mesh", "default", "all", "any", "system", "admin", "root", "direct", "reject"
    ]

    /// Convert arbitrary localized display text into a strict 1..=32 ASCII `[a-z0-9-]` slug.
    public static func makeSlug(from displayName: String, prefix: String, existing: Set<String> = []) -> String {
        var out = ""
        var prevDash = false
        for scalar in displayName.lowercased().unicodeScalars {
            if (scalar.value >= 97 && scalar.value <= 122) || (scalar.value >= 48 && scalar.value <= 57) {
                out.unicodeScalars.append(scalar)
                prevDash = false
            } else if !out.isEmpty && !prevDash {
                out.append("-")
                prevDash = true
            }
        }
        while out.hasSuffix("-") { out.removeLast() }
        if out.isEmpty || reserved.contains(out) {
            var hash: UInt32 = 2166136261
            for b in displayName.utf8 { hash = (hash ^ UInt32(b)) &* 16777619 }
            out = "\(prefix)-\(String(hash & 0xFFFF, radix: 16))"
        }
        if out.count > 26 { out = String(out.prefix(26)) }
        while out.hasSuffix("-") { out.removeLast() }
        var candidate = out
        var suffix = 2
        while existing.contains(candidate) || reserved.contains(candidate) {
            candidate = "\(String(out.prefix(24)))-\(suffix)"
            suffix += 1
        }
        return candidate
    }
}

internal extension JSONValue {
    var w31Int: Int? {
        switch self {
        case .int(let i): return Int(i)
        case .double(let d): return Int(d)
        default: return nil
        }
    }

    var w31Array: [JSONValue]? {
        if case .array(let arr) = self { return arr }
        return nil
    }

    var w31StringArray: [String] {
        (w31Array ?? []).compactMap(\.stringValue)
    }
}
