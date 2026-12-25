// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Decoded facts from `sub.fetch` matching `crates/flx-daemon/src/handlers_wave10.rs`.
public struct SubFetchResult: FlxJsonDecodable, FlxTestEquatable {
    public let group: String
    public let importedCount: Int
    public let skippedCount: Int
    public let totalNodes: Int
    public let warnings: [String]
    public let stateVersion: UInt64

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        group = d.reqStr("group"); importedCount = d.reqInt("imported_count")
        skippedCount = d.reqInt("skipped_count"); totalNodes = d.reqInt("total_nodes")
        warnings = d.reqArr("warnings"); stateVersion = d.reqU64("state_version")
        guard d.ok else { return nil }
    }

    public init(
        group: String,
        importedCount: Int,
        skippedCount: Int = 0,
        totalNodes: Int = 0,
        warnings: [String] = [],
        stateVersion: UInt64 = 0
    ) {
        self.group = group
        self.importedCount = importedCount
        self.skippedCount = skippedCount
        self.totalNodes = totalNodes
        self.warnings = warnings
        self.stateVersion = stateVersion
    }
}

/// Single node latency probe result returned by `nodes.test_latency`.
public struct NodeLatencyResult: FlxJsonDecodable, FlxTestEquatable, Identifiable {
    public let name: String
    public let host: String
    public let port: UInt16
    public let reachable: Bool
    public let rttMs: UInt64?
    public let error: String?
    public let latencyStatus: String?

    public var id: String { name }

    /// True when the daemon explicitly skipped or blocked probing (SSRF/config/non-dialable),
    /// which must NOT be mislabeled as a network timeout ("超时") in the UI.
    public var isSkippedOrConfigError: Bool {
        if latencyStatus == "untested" { return true }
        guard let err = error else { return false }
        return err.hasPrefix("ssrf_") || err.hasPrefix("non-dialable")
            || err == "non_dialable_protocol" || err == "invalid_port"
            || err == "info_placeholder_node" || err == "untested"
    }

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        name = d.reqStr("name"); host = d.reqStr("host")
        port = d.reqU16("port"); reachable = d.reqBool("reachable")
        rttMs = d.optU64("rtt_ms"); error = d.optStr("error")
        latencyStatus = json["latency"]?["status"]?.stringValue
        guard d.ok else { return nil }
    }

    public init(
        name: String,
        host: String = "",
        port: UInt16 = 0,
        reachable: Bool,
        rttMs: UInt64? = nil,
        error: String? = nil,
        latencyStatus: String? = nil
    ) {
        self.name = name
        self.host = host
        self.port = port
        self.reachable = reachable
        self.rttMs = rttMs
        self.error = error
        self.latencyStatus = latencyStatus
    }
}

/// Complete response facts from `nodes.test_latency`.
public struct NodesLatencyResponse: FlxJsonDecodable, FlxTestEquatable {
    public let stateVersion: UInt64
    public let results: [NodeLatencyResult]
    public let testedCount: Int
    public let reachableCount: Int

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        stateVersion = d.reqU64("state_version"); results = d.reqList("results", NodeLatencyResult.self)
        testedCount = d.reqInt("tested_count"); reachableCount = d.reqInt("reachable_count")
        guard d.ok else { return nil }
    }

    public init(
        stateVersion: UInt64,
        results: [NodeLatencyResult],
        testedCount: Int,
        reachableCount: Int
    ) {
        self.stateVersion = stateVersion
        self.results = results
        self.testedCount = testedCount
        self.reachableCount = reachableCount
    }
}

#if !FLX_LEAN_RELEASE
/// Decoded facts from `nodes.remove`.
public struct NodeRemoveResult: FlxJsonDecodable, FlxTestEquatable {
    public let stateVersion: UInt64
    public let removed: Bool
    public let name: String
    public let selectedOutbound: String
    public let fellBackToDirect: Bool

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        stateVersion = d.reqU64("state_version"); removed = d.reqBool("removed")
        name = d.reqStr("name"); selectedOutbound = d.reqStr("selected_outbound")
        fellBackToDirect = d.reqBool("fell_back_to_direct")
        guard d.ok else { return nil }
    }
}
#endif

/// Decoded facts from `sysproxy.apply`.
public struct SysProxyApplyResult: FlxJsonDecodable, FlxTestEquatable {
    public let stateVersion: UInt64
    public let sysproxyEnabled: Bool
    public let mixedListen: String?
    public let activeServices: [String]
    public let snapshotExists: Bool
    public let dryRun: Bool

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        stateVersion = d.reqU64("state_version"); sysproxyEnabled = d.reqBool("sysproxy_enabled")
        mixedListen = d.optStr("mixed_listen"); activeServices = d.reqArr("active_services")
        snapshotExists = d.reqBool("snapshot_exists"); dryRun = d.reqBool("dry_run")
        guard d.ok else { return nil }
    }

    public init(
        stateVersion: UInt64,
        sysproxyEnabled: Bool,
        mixedListen: String? = nil,
        activeServices: [String] = [],
        snapshotExists: Bool = false,
        dryRun: Bool = false
    ) {
        self.stateVersion = stateVersion
        self.sysproxyEnabled = sysproxyEnabled
        self.mixedListen = mixedListen
        self.activeServices = activeServices
        self.snapshotExists = snapshotExists
        self.dryRun = dryRun
    }
}

/// Real-time aggregate throughput & connection stats returned by `traffic.stats`.
public struct TrafficStats: FlxJsonDecodable, Equatable, Sendable {
    public let stateVersion: UInt64?
    public let upBps: UInt64
    public let downBps: UInt64
    public let totalUpBytes: UInt64
    public let totalDownBytes: UInt64
    public let activeConnections: UInt64

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        stateVersion = d.optU64("state_version"); upBps = d.reqU64("up_bps")
        downBps = d.reqU64("down_bps"); totalUpBytes = d.reqU64("total_up_bytes")
        totalDownBytes = d.reqU64("total_down_bytes"); activeConnections = d.reqU64("active_connections")
        guard d.ok else { return nil }
    }

    public static let zero = TrafficStats(
        stateVersion: nil,
        upBps: 0,
        downBps: 0,
        totalUpBytes: 0,
        totalDownBytes: 0,
        activeConnections: 0
    )

    public init(
        stateVersion: UInt64? = nil,
        upBps: UInt64,
        downBps: UInt64,
        totalUpBytes: UInt64 = 0,
        totalDownBytes: UInt64 = 0,
        activeConnections: UInt64 = 0
    ) {
        self.stateVersion = stateVersion
        self.upBps = upBps
        self.downBps = downBps
        self.totalUpBytes = totalUpBytes
        self.totalDownBytes = totalDownBytes
        self.activeConnections = activeConnections
    }
}

/// Active or recent connection entry returned by `connections.list`.
public struct TrafficConnectionRecord: FlxJsonDecodable, FlxTestEquatable, Identifiable {
    public let id: String
    public let target: String
    public let protocolName: String
    public let outbound: String
    public let ruleMatch: String
    public let upBytes: UInt64
    public let downBytes: UInt64
    public let active: Bool
    public let startedAtMs: UInt64

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        id = d.reqStr("id"); target = d.reqStr("target")
        protocolName = d.reqStr("protocol"); outbound = d.reqStr("outbound")
        ruleMatch = d.reqStr("rule_match"); upBytes = d.reqU64("up_bytes")
        downBytes = d.reqU64("down_bytes"); active = d.reqBool("active")
        startedAtMs = d.reqU64("started_at_ms")
        guard d.ok else { return nil }
    }

    public init(
        id: String,
        target: String,
        protocolName: String,
        outbound: String,
        ruleMatch: String,
        upBytes: UInt64,
        downBytes: UInt64,
        active: Bool,
        startedAtMs: UInt64
    ) {
        self.id = id
        self.target = target
        self.protocolName = protocolName
        self.outbound = outbound
        self.ruleMatch = ruleMatch
        self.upBytes = upBytes
        self.downBytes = downBytes
        self.active = active
        self.startedAtMs = startedAtMs
    }
}

/// Decoded facts from `connections.list`.
public struct ConnectionsListResult: FlxJsonDecodable, FlxTestEquatable {
    public let stateVersion: UInt64
    public let activeConnections: Int
    public let connections: [TrafficConnectionRecord]

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        stateVersion = d.reqU64("state_version"); activeConnections = d.reqInt("active_connections")
        connections = d.reqList("connections", TrafficConnectionRecord.self)
        guard d.ok else { return nil }
    }
}

/// Human-readable throughput speed formatter (`0 B/s`, `12 KB/s`, `1.4 MB/s`).
public enum TrafficFormatter {
    public static func formatSpeed(_ bytesPerSecond: UInt64) -> String {
        if bytesPerSecond < 1024 {
            return "\(bytesPerSecond) B/s"
        }
        let kb = Double(bytesPerSecond) / 1024.0
        if kb < 1024.0 {
            return kb < 10.0 ? String(format: "%.1f KB/s", kb) : "\(Int(kb.rounded())) KB/s"
        }
        let mb = kb / 1024.0
        if mb < 1024.0 {
            return String(format: "%.1f MB/s", mb)
        }
        let gb = mb / 1024.0
        return String(format: "%.2f GB/s", gb)
    }

    public static func formatBytes(_ bytes: UInt64) -> String {
        if bytes < 1024 {
            return "\(bytes) B"
        }
        let kb = Double(bytes) / 1024.0
        if kb < 1024.0 {
            return kb < 10.0 ? String(format: "%.1f KB", kb) : "\(Int(kb.rounded())) KB"
        }
        let mb = kb / 1024.0
        if mb < 1024.0 {
            return mb < 10.0 ? String(format: "%.1f MB", mb) : "\(Int(mb.rounded())) MB"
        }
        let gb = mb / 1024.0
        return String(format: "%.2f GB", gb)
    }

    public static func isSubscriptionUrl(_ raw: String) -> Bool {
        let trimmed = _flxTrim(raw)
        guard !trimmed.isEmpty,
              !trimmed.contains("\n"),
              !trimmed.contains("\r"),
              !trimmed.contains(" ") else {
            return false
        }
        let lower = _flxLow(trimmed)
        guard lower.hasPrefix("https://") || lower.hasPrefix("http://"),
              let url = URL(string: trimmed),
              let host = url.host, !host.isEmpty else {
            return false
        }
        return true
    }
}

public extension OutboundNode {
    /// Concise uppercase protocol badge for compact node list rows.
    var protocolShortBadge: String {
        switch _flxLow(protocolName) {
        case "vless": return "VLESS"
        case "vmess": return "VMESS"
        case "anytls": return "ANYTLS"
        case "hysteria2", "hy2": return "HY2"
        case "shadowsocks", "ss": return "SS"
        case "trojan": return "TROJAN"
        case "wireguard", "wg": return "WG"
        case "tuic": return "TUIC"
        case "socks5", "socks": return "SOCKS"
        case "http", "https": return "HTTP"
        case "direct": return "DIRECT"
        case "reject": return "REJECT"
        default: return protocolName.uppercased()
        }
    }
}
