// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Semantic grouping for rule outbound targets in `RuleOutboundMenu` (M:N multi-outbound binding).
public enum RuleOutboundCategory: Equatable, Sendable {
    case defaultProxy
    case smartRegion
    case direct
    case reject
    case specificNode
}

/// Pure, testable outbound picker entry backing `RuleOutboundMenu` and `AddRuleSheetView`.
public struct RuleOutboundOption: Equatable, Sendable, Identifiable {
    public let wireTarget: String
    public let displayLabel: String
    public let rttText: String?
    public let category: RuleOutboundCategory
    public let isSelected: Bool

    public var id: String { wireTarget }

    public var menuTitle: String {
        if let rttText, !rttText.isEmpty {
            return "\(displayLabel) · \(rttText)"
        }
        return displayLabel
    }

    public init(
        wireTarget: String,
        displayLabel: String,
        rttText: String? = nil,
        category: RuleOutboundCategory,
        isSelected: Bool = false
    ) {
        self.wireTarget = wireTarget
        self.displayLabel = displayLabel
        self.rttText = rttText
        self.category = category
        self.isSelected = isSelected
    }
}

/// Lightweight GeoSite/GeoIP hot-reload status view decoded from `rules.geosite_status`.
/// Degrades silently to `nil` on older daemons that do not expose `rules.geosite_status`.
public struct GeoPackStatusSnapshot: FlxTestEquatable {
    public let loaded: Bool
    public let source: String
    public let packVersion: String
    public let geoipCidrCount: Int
    public let geositeDomainCount: Int
    public let tagsCount: Int
    public let updatedAtUnixSecs: UInt64
    public let integrityVerified: Bool
    public let recoveredFromBackup: Bool

    public var shouldDisplayStatusHint: Bool {
        loaded && (geoipCidrCount > 0 || geositeDomainCount > 0)
    }

    public var isHotReloaded: Bool {
        source.lowercased() == "disk" || updatedAtUnixSecs > 0
    }

    public init(
        loaded: Bool,
        source: String,
        packVersion: String,
        geoipCidrCount: Int,
        geositeDomainCount: Int,
        tagsCount: Int = 0,
        updatedAtUnixSecs: UInt64 = 0,
        integrityVerified: Bool = true,
        recoveredFromBackup: Bool = false
    ) {
        self.loaded = loaded
        self.source = source
        self.packVersion = packVersion
        self.geoipCidrCount = max(0, geoipCidrCount)
        self.geositeDomainCount = max(0, geositeDomainCount)
        self.tagsCount = max(0, tagsCount)
        self.updatedAtUnixSecs = updatedAtUnixSecs
        self.integrityVerified = integrityVerified
        self.recoveredFromBackup = recoveredFromBackup
    }

    @inline(never)
    public static func decode(from facts: JSONValue) -> GeoPackStatusSnapshot? {
        guard case .object(let root) = facts, !root.isEmpty else { return nil }
        let target: JSONValue = root["geosite"] ?? facts
        guard case .object(let obj) = target, !obj.isEmpty else { return nil }
        guard let loaded = obj["loaded"]?.boolValue else { return nil }
        let source = obj["source"]?.stringValue ?? "builtin"
        let version = obj["pack_version"]?.stringValue ?? "builtin-v1"
        let cidrs = extractInt(obj["geoip_cidr_count"]) ?? 0
        let domains = extractInt(obj["geosite_domain_count"]) ?? 0
        let tagsCount: Int = {
            if case .array(let arr) = obj["tags"] { return arr.count }
            return extractInt(obj["tags_count"]) ?? 0
        }()
        let updatedAt = obj["updated_at_unix_secs"]?.uint64Value ?? 0
        let verified = obj["integrity_verified"]?.boolValue ?? true
        let recovered = obj["recovered_from_backup"]?.boolValue
            ?? (source.lowercased() == "disk_bak_recovered")
        return GeoPackStatusSnapshot(
            loaded: loaded,
            source: source,
            packVersion: version,
            geoipCidrCount: cidrs,
            geositeDomainCount: domains,
            tagsCount: tagsCount,
            updatedAtUnixSecs: updatedAt,
            integrityVerified: verified,
            recoveredFromBackup: recovered
        )
    }

    @MainActor
    public func formattedStatusHint(localeStore: GlobalLocaleStore) -> String? {
        guard shouldDisplayStatusHint else { return nil }
        let key: String
        if recoveredFromBackup || source.lowercased() == "disk_bak_recovered" {
            key = "rules.geo_status_recovered"
        } else if isHotReloaded {
            key = "rules.geo_status_hot_reloaded"
        } else {
            key = "rules.geo_status_builtin"
        }
        return localeStore.ui(
            key,
            params: [
                "domains": "\(geositeDomainCount)",
                "cidrs": "\(geoipCidrCount)"
            ]
        )
    }

    private static func extractInt(_ value: JSONValue?) -> Int? {
        guard let value else { return nil }
        if case .int(let i) = value { return Int(i) }
        if case .double(let d) = value, d.isFinite { return Int(d.rounded()) }
        return nil
    }
}

public extension FlxRpcTransport {
    /// Optional GeoIP/GeoSite hot-reload status probe (`rules.geosite_status`).
    func geoPackStatus(locale: String? = nil) async -> ResponseEnvelope {
        await call(method: "rules.geosite_status", params: .object([:]), locale: locale)
    }
}

public extension RuleTargetFormatter {
    /// Returns `true` when `raw` resolves to a valid `.flx` MagicDNS domain
    /// (e.g. `nas.flx`, `macbook.personal.flx`, `https://srv.work.flx:8443/api`).
    static func isMagicDnsDomain(_ raw: String) -> Bool {
        let host = extractDisplayHost(from: raw)
        guard !host.isEmpty else { return false }
        let labels = host.split(separator: ".", omittingEmptySubsequences: false)
        guard labels.count >= 2, labels.last == "flx" else { return false }
        return !labels.contains(where: \.isEmpty)
    }

    /// Returns `true` when `rule` matches a `.flx` MagicDNS target.
    static func isMagicDnsRule(_ rule: UserRuleView) -> Bool {
        switch rule.conditionType.lowercased() {
        case "domain_suffix":
            return isMagicDnsDomain(rule.conditionValue)
        case "api_endpoint":
            return isMagicDnsDomain(rule.host ?? rule.conditionValue)
        case "process_and_target":
            return isMagicDnsDomain(rule.targetHost ?? "")
        case "service_pack", "app_process", "ip_cidr":
            return false
        default:
            return isMagicDnsDomain(rule.conditionValue)
        }
    }

    /// Extracts the circle subdomain label from `<device>.<circle>.flx` (e.g. `"work"`),
    /// returning `nil` for 2-label `<device>.flx` names or non-MagicDNS hosts.
    static func magicDnsCircleHint(for raw: String) -> String? {
        guard isMagicDnsDomain(raw) else { return nil }
        let host = extractDisplayHost(from: raw)
        let labels = host.split(separator: ".", omittingEmptySubsequences: true)
        guard labels.count >= 3 else { return nil }
        let circle = String(labels[labels.count - 2])
        return circle.isEmpty ? nil : circle
    }

    /// Canonical display title for a `.flx` MagicDNS rule, or `nil` for non-MagicDNS rules.
    static func formatMagicDnsDisplayTitle(for rule: UserRuleView) -> String? {
        guard isMagicDnsRule(rule) else { return nil }
        switch rule.conditionType.lowercased() {
        case "process_and_target":
            let proc = (rule.process ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
            let host = extractDisplayHost(from: rule.targetHost ?? "")
            if !proc.isEmpty && !host.isEmpty { return "\(proc) → \(host)" }
            return host.isEmpty ? rule.conditionValue : host
        case "api_endpoint":
            if let parsed = parseApiEndpoint(from: rule.conditionValue) {
                return parsed.summary
            }
            return extractDisplayHost(from: rule.host ?? rule.conditionValue)
        default:
            return extractDisplayHost(from: rule.conditionValue)
        }
    }

    /// Localized subtitle for a `.flx` MagicDNS rule row (includes circle hint when present).
    @MainActor
    static func magicDnsSubtitle(for rule: UserRuleView, localeStore: GlobalLocaleStore) -> String {
        let rawHost: String = {
            switch rule.conditionType.lowercased() {
            case "api_endpoint": return rule.host ?? rule.conditionValue
            case "process_and_target": return rule.targetHost ?? ""
            default: return rule.conditionValue
            }
        }()
        if let circle = magicDnsCircleHint(for: rawHost) {
            return localeStore.ui("rules.subtitle_magic_dns_circle", params: ["circle": circle])
        }
        return localeStore.ui("rules.subtitle_magic_dns")
    }
}

@MainActor
public extension AppViewModel {
    /// Silently refreshes GeoSite/GeoIP hot-reload status (`rules.geosite_status`) without
    /// mutating `lastEnvelope` or surfacing error banners on older daemons.
    func refreshGeoPackStatus() async {
        let env = await transport.geoPackStatus(locale: localeStore.requestedLocale)
        geoPackStatus = env.ok ? GeoPackStatusSnapshot.decode(from: env.facts) : nil
    }

    /// Human-friendly outbound label for a rule target (`direct` / `reject` / `auto:*` / concrete node).
    func humanizedRuleOutboundLabel(for target: String) -> String {
        let trimmed = target.trimmingCharacters(in: .whitespacesAndNewlines)
        let lower = trimmed.lowercased()
        if lower == "direct" || lower == "reject" || lower.hasPrefix("auto:") {
            return RuleTargetFormatter.humanOutboundLabel(for: trimmed, localeStore: localeStore)
        }
        guard !trimmed.isEmpty else {
            return RuleTargetFormatter.humanOutboundLabel(for: "auto:fastest", localeStore: localeStore)
        }
        return humanizedNodeLabel(forOutboundName: trimmed)
    }

    /// Optional positive RTT text (`"28 ms"`) for a rule target (`auto:*` region group or concrete node).
    /// Strictly returns `nil` for untested, timed-out, or `0 ms` entries (zero fake `0 ms`).
    func positiveRttText(forRuleTarget target: String) -> String? {
        let trimmed = target.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.lowercased().hasPrefix("auto:") {
            return NodeLatencyGuard.formatOptionalPositiveRtt(regionGroup(for: trimmed)?.fastestRttMs)
        }
        guard let node = nodes.first(where: { $0.name.caseInsensitiveCompare(trimmed) == .orderedSame }) else {
            return nil
        }
        if case .measured(let ms) = latencyDisplay(for: node) {
            return NodeLatencyGuard.formatOptionalPositiveRtt(ms)
        }
        return nil
    }

    /// Structured M:N outbound menu entries: Default Smart Proxy (`auto:fastest`), Direct, Reject,
    /// Smart Regions (`auto:*`), and health-sorted concrete outbound nodes (preserving missing bound targets).
    func ruleOutboundMenuOptions(
        currentTarget: String,
        includeRttHint: Bool = true
    ) -> [RuleOutboundOption] {
        let current = currentTarget.trimmingCharacters(in: .whitespacesAndNewlines)
        func isCurrent(_ wire: String) -> Bool {
            current.caseInsensitiveCompare(wire) == .orderedSame
        }

        var options: [RuleOutboundOption] = []
        options.append(RuleOutboundOption(
            wireTarget: "auto:fastest",
            displayLabel: RuleTargetFormatter.humanOutboundLabel(for: "auto:fastest", localeStore: localeStore),
            rttText: includeRttHint ? positiveRttText(forRuleTarget: "auto:fastest") : nil,
            category: .defaultProxy,
            isSelected: isCurrent("auto:fastest") || isCurrent("auto:any")
        ))
        options.append(RuleOutboundOption(
            wireTarget: "direct",
            displayLabel: RuleTargetFormatter.humanOutboundLabel(for: "direct", localeStore: localeStore),
            rttText: nil,
            category: .direct,
            isSelected: isCurrent("direct")
        ))
        options.append(RuleOutboundOption(
            wireTarget: "reject",
            displayLabel: RuleTargetFormatter.humanOutboundLabel(for: "reject", localeStore: localeStore),
            rttText: nil,
            category: .reject,
            isSelected: isCurrent("reject")
        ))

        let regionTargets = availableAutoPolicyTargets.filter {
            let lower = $0.lowercased()
            return lower.hasPrefix("auto:") && lower != "auto:fastest" && lower != "auto:any"
        }
        for target in regionTargets {
            options.append(RuleOutboundOption(
                wireTarget: target,
                displayLabel: RuleTargetFormatter.humanOutboundLabel(for: target, localeStore: localeStore),
                rttText: includeRttHint ? positiveRttText(forRuleTarget: target) : nil,
                category: .smartRegion,
                isSelected: isCurrent(target)
            ))
        }

        let sortedNodes = sortNodesHealthFirst(routableUserNodes)
        var seenNodeNames = Set<String>()
        for node in sortedNodes {
            seenNodeNames.insert(node.name.lowercased())
            options.append(RuleOutboundOption(
                wireTarget: node.name,
                displayLabel: humanizedNodeLabel(node),
                rttText: includeRttHint ? positiveRttText(forRuleTarget: node.name) : nil,
                category: .specificNode,
                isSelected: isCurrent(node.name)
            ))
        }

        let lowerCurrent = current.lowercased()
        let isBuiltinOrAuto = lowerCurrent.isEmpty
            || lowerCurrent == "direct"
            || lowerCurrent == "reject"
            || lowerCurrent.hasPrefix("auto:")
        if !isBuiltinOrAuto && !seenNodeNames.contains(lowerCurrent) {
            options.append(RuleOutboundOption(
                wireTarget: current,
                displayLabel: humanizedRuleOutboundLabel(for: current),
                rttText: nil,
                category: .specificNode,
                isSelected: true
            ))
        }
        return options
    }

    /// Distinct outbound targets bound across currently enabled user rules (M:N binding indicator).
    var distinctEnabledRuleOutboundTargets: [String] {
        var seen = Set<String>()
        var result: [String] = []
        for rule in userRules where rule.enabled {
            let trimmed = rule.outbound.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !trimmed.isEmpty else { continue }
            if seen.insert(trimmed.lowercased()).inserted {
                result.append(trimmed)
            }
        }
        return result
    }
}
