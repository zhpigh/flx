// SPDX-License-Identifier: Apache-2.0

import Foundation

// MARK: - Wave 30 Sovereign Feedback Models & Local Sanitizer (`sovereign.feedback.v1`)

public enum FlxFeedbackKind: String, CaseIterable, Identifiable, Codable, Sendable {
    case bug
    case feature
    case friction
    case crash

    public var id: String { rawValue }
    public static let userSelectable: [FlxFeedbackKind] = [.bug, .feature, .friction]
}

public enum FlxFeedbackChannel: String, CaseIterable, Identifiable, Codable, Sendable {
    case anonymousRelay = "anonymous-relay"
    case githubUrl = "github-url"
    case mailto = "mailto"
    case localBundle = "local-bundle"
    case dryRun = "dry-run"

    public var id: String { rawValue }
}

public struct FlxRedactionSummary: Codable, Equatable, Sendable {
    public let urlsStripped: Int
    public let secretsStripped: Int
    public let pathsStripped: Int
    public let ipsStripped: Int
    public let totalRedactions: Int
    public let verified: Bool

    public init(
        urlsStripped: Int = 0,
        secretsStripped: Int = 0,
        pathsStripped: Int = 0,
        ipsStripped: Int = 0,
        verified: Bool = true
    ) {
        self.urlsStripped = urlsStripped
        self.secretsStripped = secretsStripped
        self.pathsStripped = pathsStripped
        self.ipsStripped = ipsStripped
        self.totalRedactions = urlsStripped + secretsStripped + pathsStripped + ipsStripped
        self.verified = verified
    }
}

public struct FlxFeedbackPreview: Codable, Equatable, Sendable {
    public let id: String
    public let schemaVersion: String
    public let kind: FlxFeedbackKind
    public let sanitizedSummary: String
    public let jsonPlaintext: String
    public let markdownBundle: String
    public let redaction: FlxRedactionSummary
    public let relayEndpoint: String
    public let relayBytes: Int
    public let relayMaxBytes: Int
    public let relayWithinLimit: Bool
    public let githubIssueUrl: String
    public let mailtoUrl: String
    public let mailtoRecipient: String
}

public struct FlxCrashNotice: Identifiable, Codable, Equatable, Sendable {
    public let id: String
    public let appVersion: String
    public let os: String
    public let module: String
    public let errorCode: String
    public let stackSummary: String
    public let redactionVerified: Bool
}

public enum FlxFeedbackSubmitGateResult: Equatable, Sendable {
    case allowed(channel: FlxFeedbackChannel)
    case denied(code: String)
}

public enum FlxSovereignFeedbackSanitizer {
    public static let schemaVersion = "sovereign.feedback.v1"
    public static let defaultGithubRepo = "flx-network/flx"
    public static let defaultFeedbackEmail = "feedback@flx.network"
    public static let defaultRelayUrl = "https://feedback.flx.network/v1/submit"
    public static let maxAnonymousPayloadBytes = 16_384
    public static let maxSummaryChars = 500
    public static let maxGithubUrlLen = 2000
    public static let maxMailtoUrlLen = 1800

    public static func sanitizeText(
        _ input: String,
        knownHosts: [String] = [],
        maxChars: Int = maxSummaryChars
    ) -> (text: String, report: FlxRedactionSummary) {
        var urls = 0
        var secrets = 0
        var paths = 0
        var ips = 0
        let scanCap = min(FlxFeedbackSanitizerCore.maxSanitizeInputChars, max(512, maxChars * 4))
        var text = FlxFeedbackSanitizerCore.stripControlCharsBounded(input, maxChars: scanCap)
        text = FlxFeedbackSanitizerCore.redactPemBlocks(text, secrets: &secrets)
        text = FlxFeedbackSanitizerCore.redactUrlsAndProxyUris(text, urls: &urls)
        text = FlxFeedbackSanitizerCore.redactKnownTerms(text, terms: knownHosts, urls: &urls, ips: &ips)
        text = FlxFeedbackSanitizerCore.redactAuthHeaders(text, secrets: &secrets)
        text = FlxFeedbackSanitizerCore.redactSensitiveKv(
            text, keys: FlxFeedbackSanitizerCore.sensitiveKvKeys, tag: "[REDACTED_SECRET]", counter: &secrets
        )
        text = FlxFeedbackSanitizerCore.redactSensitiveKv(
            text, keys: FlxFeedbackSanitizerCore.nodeHostKvKeys, tag: "[REDACTED_NODE_HOST]", counter: &ips
        )
        text = FlxFeedbackSanitizerCore.redactPaths(text, paths: &paths)
        text = FlxFeedbackSanitizerTokens.redactTokensIpsAndHosts(text, secrets: &secrets, ips: &ips)
        if text.count > maxChars {
            text = String(text.prefix(maxChars))
        }
        let clean = FlxFeedbackSanitizerTokens.verifyClean(text, knownTerms: knownHosts) == nil
        let report = FlxRedactionSummary(
            urlsStripped: urls, secretsStripped: secrets, pathsStripped: paths, ipsStripped: ips, verified: clean
        )
        return (text, report)
    }

    public static func verifyClean(_ serialized: String, knownHosts: [String] = []) -> String? {
        FlxFeedbackSanitizerTokens.verifyClean(serialized, knownTerms: knownHosts)
    }

    public static func buildPreview(
        kind: FlxFeedbackKind,
        rawSummary: String,
        locale: String = "en",
        theme: String = "system",
        knownHosts: [String] = []
    ) -> FlxFeedbackPreview? {
        let trimmed = rawSummary.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }

        let (text, sumReport) = sanitizeText(trimmed, knownHosts: knownHosts, maxChars: maxSummaryChars)
        guard !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return nil }
        let (cleanLocale, locReport) = sanitizeText(locale, knownHosts: knownHosts, maxChars: 32)
        let (cleanTheme, thmReport) = sanitizeText(theme, knownHosts: knownHosts, maxChars: 32)

        let fid = deterministicId(seed: "\(kind.rawValue):\(text)")
        let basePayload: [String: Any] = [
            "schema": schemaVersion,
            "id": fid,
            "source": "in_app",
            "product": "flx",
            "kind": kind.rawValue,
            "summary": text,
            "env": ["app_version": "0.1.0", "os": "ios", "locale": cleanLocale, "theme": cleanTheme],
            "redaction_verified": false
        ]
        let verifyData = (try? JSONSerialization.data(withJSONObject: basePayload, options: [.sortedKeys])) ?? Data()
        let verifyText = String(data: verifyData, encoding: .utf8) ?? "{}"
        let verified = verifyClean(verifyText, knownHosts: knownHosts) == nil

        let report = FlxRedactionSummary(
            urlsStripped: sumReport.urlsStripped + locReport.urlsStripped + thmReport.urlsStripped,
            secretsStripped: sumReport.secretsStripped + locReport.secretsStripped + thmReport.secretsStripped,
            pathsStripped: sumReport.pathsStripped + locReport.pathsStripped + thmReport.pathsStripped,
            ipsStripped: sumReport.ipsStripped + locReport.ipsStripped + thmReport.ipsStripped,
            verified: verified
        )
        var finalPayload = basePayload
        finalPayload["redaction_verified"] = verified
        let jsonData = (try? JSONSerialization.data(withJSONObject: finalPayload, options: [.sortedKeys])) ?? Data()
        let jsonText = String(data: jsonData, encoding: .utf8) ?? "{}"
        let md = """
        ## [flx][\(kind.rawValue)] \(text)

        - Schema: `\(schemaVersion)`
        - ID: `\(fid)`
        - Redaction Verified: `\(verified)`

        ### Sanitized Payload (`\(schemaVersion)`)
        ```json
        \(jsonText)
        ```
        """
        let titleEnc = urlEncode("[flx][\(kind.rawValue)] \(String(text.prefix(80)))")
        let ghPrefix = "https://github.com/\(defaultGithubRepo)/issues/new?labels=\(kind.rawValue)&title=\(titleEnc)&body="
        let ghUrl = cappedUrl(prefix: ghPrefix, body: md, maxLen: maxGithubUrlLen)
        let subjEnc = urlEncode("[flx][\(kind.rawValue)][\(fid)] \(String(text.prefix(60)))")
        let mailPrefix = "mailto:\(defaultFeedbackEmail)?subject=\(subjEnc)&body="
        let mailUrl = cappedUrl(prefix: mailPrefix, body: md, maxLen: maxMailtoUrlLen)

        return FlxFeedbackPreview(
            id: fid,
            schemaVersion: schemaVersion,
            kind: kind,
            sanitizedSummary: text,
            jsonPlaintext: jsonText,
            markdownBundle: md,
            redaction: report,
            relayEndpoint: defaultRelayUrl,
            relayBytes: jsonData.count,
            relayMaxBytes: maxAnonymousPayloadBytes,
            relayWithinLimit: jsonData.count <= maxAnonymousPayloadBytes,
            githubIssueUrl: ghUrl,
            mailtoUrl: mailUrl,
            mailtoRecipient: defaultFeedbackEmail
        )
    }

    public static func evaluateConsentGate(
        userConsented: Bool,
        channel: FlxFeedbackChannel,
        preview: FlxFeedbackPreview?
    ) -> FlxFeedbackSubmitGateResult {
        guard userConsented else { return .denied(code: "UNAUTHORIZED:ConsentRequired") }
        guard let preview, preview.redaction.verified, verifyClean(preview.jsonPlaintext) == nil else {
            return .denied(code: "INVALID_ARGUMENT:RedactionVerificationFailed")
        }
        if channel == .anonymousRelay && !preview.relayWithinLimit {
            return .denied(code: "INVALID_ARGUMENT:PayloadTooLarge")
        }
        return .allowed(channel: channel)
    }

    private static func deterministicId(seed: String) -> String {
        var h: UInt64 = 0xcbf29ce484222325
        for b in seed.utf8 {
            h ^= UInt64(b)
            h &*= 0x100000001b3
        }
        return String(format: "fb_%016llx", h)
    }

    private static func urlEncode(_ s: String) -> String {
        var allowed = CharacterSet.urlQueryAllowed
        allowed.remove(charactersIn: "&+=?#")
        return s.addingPercentEncoding(withAllowedCharacters: allowed) ?? ""
    }

    private static func cappedUrl(prefix: String, body: String, maxLen: Int) -> String {
        let budget = max(0, maxLen - prefix.count)
        let enc = urlEncode(body)
        if enc.count <= budget { return prefix + enc }
        var clipped = String(enc.prefix(budget))
        while clipped.hasSuffix("%") || (clipped.count >= 2 && clipped[clipped.index(clipped.endIndex, offsetBy: -2)] == "%") {
            clipped.removeLast()
        }
        return prefix + clipped
    }
}

// MARK: - Wave 31 Multi-Circle Hard Isolation & Custom Outbound Group Models

public enum FlxOutboundGroupStrategy: String, CaseIterable, Identifiable, Codable, Sendable {
    case fastest = "fastest"
    case failover = "failover"
    case loadBalance = "load_balance"
    public var id: String { rawValue }
}

public enum FlxOutagePolicy: String, CaseIterable, Identifiable, Codable, Sendable {
    case strictHold = "strict_hold"
    case fallbackDefault = "fallback_default"
    public var id: String { rawValue }
}

public enum FlxVpnShareMode: String, CaseIterable, Identifiable, Codable, Sendable {
    case disabled = "disabled"
    case exitOnly = "exit_only"
    case fullSubSync = "full_sub_sync"
    public var id: String { rawValue }
}

public struct FlxCircle: Identifiable, Codable, Equatable, Sendable {
    public let circleId: String
    public var displayName: String
    public var enabled: Bool
    public let subnetSlot: Int
    public let subnetCidr: String
    public let gatewayIp: String
    public let dnsSuffix: String
    public let isolationPolicy: String
    public var vpnShareMode: FlxVpnShareMode
    public var vpnShareTargetGroupId: String?
    public var peerCount: Int

    public var id: String { circleId }
    public var isPersonal: Bool { circleId == "personal" }
    public var isVpnShareEnabled: Bool { vpnShareMode != .disabled }
    public var exposesSubscriptionSecrets: Bool { vpnShareMode == .fullSubSync }

    public init(
        circleId: String,
        displayName: String,
        enabled: Bool = true,
        subnetSlot: Int = 1,
        vpnShareMode: FlxVpnShareMode = .disabled,
        vpnShareTargetGroupId: String? = nil,
        peerCount: Int = 0
    ) {
        let slot = max(1, min(250, subnetSlot))
        self.circleId = circleId
        self.displayName = displayName
        self.enabled = enabled
        self.subnetSlot = slot
        self.subnetCidr = "100.64.\(slot).0/24"
        self.gatewayIp = "100.64.\(slot).1"
        self.dnsSuffix = "\(circleId).flx"
        self.isolationPolicy = "hard_isolated"
        self.vpnShareMode = vpnShareMode
        self.vpnShareTargetGroupId = vpnShareTargetGroupId
        self.peerCount = peerCount
    }

    public static let defaultPersonal = FlxCircle(circleId: "personal", displayName: "Personal", subnetSlot: 1)

    public static func shouldShowSwitcher(circles: [FlxCircle]) -> Bool {
        circles.count > 1
    }
}

public struct FlxOutboundGroup: Identifiable, Codable, Equatable, Sendable {
    public static let strictHoldRejectOutbound = "reject:strict_hold"

    public let groupId: String
    public var name: String
    public var kind: String
    public var enabled: Bool
    public var nodeIds: [String]
    public var strategy: FlxOutboundGroupStrategy
    public var outagePolicy: FlxOutagePolicy
    public var bindings: [String]

    public var id: String { groupId }
    public var isStrictHold: Bool { outagePolicy == .strictHold }

    public init(
        groupId: String,
        name: String,
        kind: String = "named",
        enabled: Bool = true,
        nodeIds: [String],
        strategy: FlxOutboundGroupStrategy = .fastest,
        outagePolicy: FlxOutagePolicy = .strictHold,
        bindings: [String] = []
    ) {
        self.groupId = groupId
        self.name = name
        self.kind = kind
        self.enabled = enabled
        self.nodeIds = nodeIds
        self.strategy = strategy
        self.outagePolicy = outagePolicy
        self.bindings = bindings
    }

    public func resolveExit(nodes: [FlxOutboundNode], defaultOutbound: String) -> String {
        guard enabled else { return defaultOutbound }
        let pool = nodes.filter { n in
            nodeIds.contains(n.name) && (n.lastRttMs ?? 0) > 0 && !n.isInfoPlaceholder
        }
        guard !pool.isEmpty else {
            return isStrictHold ? Self.strictHoldRejectOutbound : defaultOutbound
        }
        if strategy == .fastest {
            return pool.min(by: { ($0.lastRttMs ?? Int.max) < ($1.lastRttMs ?? Int.max) })?.name ?? pool[0].name
        }
        return pool[0].name
    }
}

public struct FlxActiveExitSummary: Codable, Equatable, Sendable {
    public let activeGroupCount: Int
    public let borrowedCircleCount: Int
    public let ephemeralPoolActive: Bool
    public let capsuleVisible: Bool

    public static func compute(groups: [FlxOutboundGroup], circles: [FlxCircle]) -> FlxActiveExitSummary {
        let activeG = groups.filter { $0.enabled && !$0.nodeIds.isEmpty }.count
        let ephemeral = groups.contains { $0.enabled && $0.kind == "ephemeral_pool" && !$0.nodeIds.isEmpty }
        let sharedC = circles.filter { $0.enabled && $0.isVpnShareEnabled }.count
        return FlxActiveExitSummary(
            activeGroupCount: activeG,
            borrowedCircleCount: sharedC,
            ephemeralPoolActive: ephemeral,
            capsuleVisible: activeG > 0 || sharedC > 0 || ephemeral
        )
    }
}
