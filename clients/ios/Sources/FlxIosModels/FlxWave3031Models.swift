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

    public static func buildPreview(
        kind: FlxFeedbackKind,
        rawSummary: String,
        locale: String = "en",
        theme: String = "system",
        knownHosts: [String] = []
    ) -> FlxFeedbackPreview? {
        let trimmed = rawSummary.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }

        var urls = 0
        var secrets = 0
        var paths = 0
        var ips = 0

        var text = trimmed
        let pemPat = "-----BEGIN [A-Za-z0-9 ]*PRIVATE KEY-----[\\s\\S]*?-----END [A-Za-z0-9 ]*PRIVATE KEY-----"
        text = replace(text, pattern: pemPat, with: "[REDACTED_PRIVATE_KEY]", caseInsensitive: true, counter: &secrets)
        let proxyPat = "\\b(?:vless|vmess|trojan|ss|ssr|hysteria2|hy2|tuic|anytls|flx|socks5h?|ssh|tls)://\\S+"
        text = replace(text, pattern: proxyPat, with: "[REDACTED_PROXY_URI]", caseInsensitive: true, counter: &urls)
        text = replace(text, pattern: "https?://\\S+", with: "[REDACTED_SUB_URL]", caseInsensitive: true, counter: &urls)
        text = replace(text, pattern: "\\bBearer\\s+[A-Za-z0-9._~+/=-]{8,}", with: "[REDACTED_AUTH]", caseInsensitive: true, counter: &secrets)
        text = replaceGroup1(text, pattern: "(\\b(?:password|passwd|secret|api_key|apikey)\\s*=\\s*)\\S+", tail: "[REDACTED_SECRET]", caseInsensitive: true, counter: &secrets)
        text = replace(text, pattern: "\\b(?:ghp_[A-Za-z0-9]{12,}|sk-[A-Za-z0-9]{16,})\\b", with: "[REDACTED_TOKEN]", caseInsensitive: false, counter: &secrets)
        text = replace(text, pattern: "\\b[A-Za-z0-9+/]{43}=", with: "[REDACTED_WG_KEY]", caseInsensitive: false, counter: &secrets)
        text = replace(text, pattern: "\\b[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}\\b", with: "[REDACTED_UUID]", caseInsensitive: false, counter: &secrets)
        text = replaceGroup1(text, pattern: "(/(?:Users|home)/)[^/\\s\"']+", tail: "[REDACTED_USER]", caseInsensitive: false, counter: &paths)
        text = replaceGroup1(text, pattern: "([A-Za-z]:\\\\Users\\\\)[^\\\\\\s\"']+", tail: "[REDACTED_USER]", caseInsensitive: false, counter: &paths)
        text = replace(text, pattern: "\\b(?:(?:25[0-5]|2[0-4]\\d|[01]?\\d\\d?)\\.){3}(?:25[0-5]|2[0-4]\\d|[01]?\\d\\d?)(?::\\d{1,5})?\\b", with: "[REDACTED_IP]", caseInsensitive: false, counter: &ips)

        for host in knownHosts where host.count >= 4 {
            if text.contains(host) {
                text = text.replacingOccurrences(of: host, with: "[REDACTED_NODE_HOST]")
                ips += 1
            }
        }
        if text.count > maxSummaryChars {
            text = String(text.prefix(maxSummaryChars))
        }

        let fid = deterministicId(seed: "\(kind.rawValue):\(text)")
        let report = FlxRedactionSummary(
            urlsStripped: urls, secretsStripped: secrets, pathsStripped: paths, ipsStripped: ips, verified: true
        )
        let payloadObj: [String: Any] = [
            "schema": schemaVersion,
            "id": fid,
            "source": "in_app",
            "product": "flx",
            "kind": kind.rawValue,
            "summary": text,
            "env": ["app_version": "0.1.0", "os": "ios", "locale": locale, "theme": theme],
            "redaction_verified": true
        ]
        let jsonData = (try? JSONSerialization.data(withJSONObject: payloadObj, options: [.sortedKeys])) ?? Data()
        let jsonText = String(data: jsonData, encoding: .utf8) ?? "{}"
        let md = """
        ## [flx][\(kind.rawValue)] \(text)

        - Schema: `\(schemaVersion)`
        - ID: `\(fid)`
        - Redaction Verified: `true`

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
        guard let preview, preview.redaction.verified else { return .denied(code: "INVALID_ARGUMENT:PreviewRequired") }
        if channel == .anonymousRelay && !preview.relayWithinLimit {
            return .denied(code: "INVALID_ARGUMENT:PayloadTooLarge")
        }
        return .allowed(channel: channel)
    }

    private static func replace(
        _ src: String, pattern: String, with repl: String, caseInsensitive: Bool, counter: inout Int
    ) -> String {
        let opts: NSRegularExpression.Options = caseInsensitive ? [.caseInsensitive] : []
        guard let re = try? NSRegularExpression(pattern: pattern, options: opts) else { return src }
        let ns = src as NSString
        let matches = re.matches(in: src, range: NSRange(location: 0, length: ns.length))
        guard !matches.isEmpty else { return src }
        counter += matches.count
        return re.stringByReplacingMatches(
            in: src, range: NSRange(location: 0, length: ns.length),
            withTemplate: NSRegularExpression.escapedTemplate(for: repl)
        )
    }

    private static func replaceGroup1(
        _ src: String, pattern: String, tail: String, caseInsensitive: Bool, counter: inout Int
    ) -> String {
        let opts: NSRegularExpression.Options = caseInsensitive ? [.caseInsensitive] : []
        guard let re = try? NSRegularExpression(pattern: pattern, options: opts) else { return src }
        let ns = src as NSString
        let matches = re.matches(in: src, range: NSRange(location: 0, length: ns.length))
        guard !matches.isEmpty else { return src }
        counter += matches.count
        let escapedTail = NSRegularExpression.escapedTemplate(for: tail)
        return re.stringByReplacingMatches(
            in: src, range: NSRange(location: 0, length: ns.length), withTemplate: "$1\(escapedTail)"
        )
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
