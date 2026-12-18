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

    @inline(never)
    public init(json: JSONValue?) {
        self.urlsStripped = json.w31I("urls_and_subs_stripped")
        self.secretsStripped = json.w31I("secrets_and_keys_stripped")
        self.pathsStripped = json.w31I("paths_and_users_stripped")
        self.ipsStripped = json.w31I("ips_and_hosts_stripped")
        self.totalRedactions = json.w31I("total_redactions")
        self.verified = json.w31B("verified")
    }
}

public struct FeedbackPreviewData: FlxTestEquatable {
    public let id, jsonPlaintext, markdownBundle, relayEndpoint: String
    public let redaction: RedactionSummary
    public let relayBytes, relayMaxBytes: Int
    public let relayWithinLimit: Bool
    public let githubIssueUrl, githubDiscussionUrl, mailtoUrl, mailtoRecipient: String

    @inline(never)
    public init?(json: JSONValue?) {
        guard let json, let id = json["payload"]?["id"]?.stringValue, !id.isEmpty else { return nil }
        self.id = id
        self.jsonPlaintext = json.w31S("json_plaintext")
        self.markdownBundle = json.w31S("markdown_bundle")
        self.redaction = RedactionSummary(json: json["redaction_report"])
        let ch = json["channels"], relay = ch?["anonymous_relay"], gh = ch?["github"], ml = ch?["mailto"]
        self.relayEndpoint = relay.w31S("endpoint")
        self.relayBytes = relay.w31I("payload_bytes")
        self.relayMaxBytes = relay.w31I("max_bytes", 65_536)
        self.relayWithinLimit = relay.w31B("within_limit", true)
        self.githubIssueUrl = gh.w31S("issue_url")
        self.githubDiscussionUrl = gh.w31S("discussion_url")
        self.mailtoUrl = ml.w31S("mailto_url")
        self.mailtoRecipient = ml.w31S("recipient")
    }
}

public struct CrashNoticeView: FlxTestEquatable, Identifiable {
    public let id, appVersion, os, module, errorCode, stackSummary: String
    public let exitCode: Int?
    public let createdUnixSecs: UInt64
    public let redactionVerified: Bool

    @inline(never)
    public init?(json: JSONValue?) {
        guard let json, let id = json["id"]?.stringValue, !id.isEmpty else { return nil }
        self.id = id
        self.appVersion = json.w31S("app_version")
        self.os = json.w31S("os")
        self.module = json.w31S("module")
        self.errorCode = json.w31S("error_code")
        self.exitCode = json["exit_code"]?.w31Int
        self.stackSummary = json.w31S("stack_summary")
        self.createdUnixSecs = json["created_unix_secs"]?.uint64Value ?? 0
        self.redactionVerified = json.w31B("redaction_verified")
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

    @inline(never)
    public init?(facts: JSONValue) {
        guard let fid = facts["feedback_id"]?.stringValue, !fid.isEmpty else { return nil }
        self.feedbackId = fid
        self.channel = facts.w31S("channel")
        self.outboundSent = facts.w31B("outbound_sent")
        self.pendingCrashCleared = facts.w31B("pending_crash_cleared")
        self.githubIssueUrl = facts["github"]?["issue_url"]?.stringValue
        self.mailtoUrl = facts["mailto"]?["mailto_url"]?.stringValue
        let bf = facts["bundle_files"]
        self.bundleJsonPath = bf?["json_path"]?.stringValue
        self.bundleMarkdownPath = bf?["markdown_path"]?.stringValue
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

    @inline(never)
    public init?(json: JSONValue?) {
        guard let json, let gid = json["group_id"]?.stringValue, !gid.isEmpty else { return nil }
        self.groupId = gid
        self.name = json.w31S("name", gid)
        self.kind = json.w31S("kind", "named")
        self.enabled = json.w31B("enabled", true)
        self.nodeIds = json["node_ids"]?.w31StringArray ?? []
        self.strategy = OutboundGroupStrategy(rawValue: json.w31S("strategy")) ?? .fastest
        self.outagePolicy = OutagePolicy(rawValue: json.w31S("outage_policy")) ?? .strictHold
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

    @inline(never)
    public init?(json: JSONValue?) {
        guard let json, let cid = json["circle_id"]?.stringValue, !cid.isEmpty else { return nil }
        self.circleId = cid
        self.displayName = json.w31S("display_name", cid)
        self.ownerActor = json.w31S("owner_actor")
        self.enabled = json.w31B("enabled", true)
        self.rootKeyId = json.w31S("root_key_id")
        self.pairCodeId = json.w31S("pair_code_id")
        self.subnetSlot = json.w31I("subnet_slot")
        self.subnetCidr = json.w31S("subnet_cidr")
        self.gatewayIp = json.w31S("gateway_ip")
        self.dnsSuffix = json.w31S("dns_suffix")
        self.isolationPolicy = json.w31S("isolation_policy", "hard_isolated")
        let pol = json["vpn_share_policy"]
        self.vpnShareMode = VpnShareMode(rawValue: pol.w31S("mode")) ?? .disabled
        self.vpnShareTargetGroupId = pol?["target_group_id"]?.stringValue
        self.peerCount = json.w31I("peer_count")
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

    @inline(never)
    public init?(json: JSONValue?) {
        guard let json, let gid = json["group_id"]?.stringValue, !gid.isEmpty else { return nil }
        self.groupId = gid
        self.name = json.w31S("name", gid)
        self.kind = json.w31S("kind", "named")
        self.strategy = OutboundGroupStrategy(rawValue: json.w31S("strategy")) ?? .fastest
        self.outagePolicy = OutagePolicy(rawValue: json.w31S("outage_policy")) ?? .strictHold
        self.poolSize = json.w31I("pool_size")
        self.healthyCount = json.w31I("healthy_count")
        self.bindingCount = json.w31I("binding_count")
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

    @inline(never)
    public init?(json: JSONValue?) {
        guard let json, let cid = json["circle_id"]?.stringValue, !cid.isEmpty else { return nil }
        self.circleId = cid
        self.displayName = json.w31S("display_name", cid)
        self.shareMode = json.w31S("share_mode", "exit_only")
        self.targetGroupId = json.w31S("target_group_id")
        self.exposesSubscriptionSecrets = json.w31B("exposes_subscription_secrets")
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

    @inline(never)
    public init(json: JSONValue?) {
        self.activeGroupCount = json.w31I("active_group_count")
        self.borrowedCircleCount = json.w31I("borrowed_circle_count")
        self.ephemeralPoolActive = json.w31B("ephemeral_pool_active")
        self.capsuleVisible = json.w31B("capsule_visible")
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
    var w31Int: Int? { if case .int(let i) = self { return Int(i) }; if case .double(let d) = self { return Int(d) }; return nil }
    var w31Array: [JSONValue]? { if case .array(let arr) = self { return arr }; return nil }
    var w31StringArray: [String] { (w31Array ?? []).compactMap(\.stringValue) }
    @inline(never) func w31S(_ k: String, _ def: String = "") -> String { self[k]?.stringValue ?? def }
    @inline(never) func w31B(_ k: String, _ def: Bool = false) -> Bool { self[k]?.boolValue ?? def }
    @inline(never) func w31I(_ k: String, _ def: Int = 0) -> Int { self[k]?.w31Int ?? def }
}
internal extension Optional where Wrapped == JSONValue {
    @inline(never) func w31S(_ k: String, _ def: String = "") -> String { self?[k]?.stringValue ?? def }
    @inline(never) func w31B(_ k: String, _ def: Bool = false) -> Bool { self?[k]?.boolValue ?? def }
    @inline(never) func w31I(_ k: String, _ def: Int = 0) -> Int { self?[k]?.w31Int ?? def }
}
