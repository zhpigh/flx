// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Decoded facts from `sub.fetch` matching `crates/flx-daemon/src/handlers_wave10.rs`.
public struct SubFetchResult: Decodable, Equatable, Sendable {
    public let group: String
    public let importedCount: Int
    public let skippedCount: Int
    public let totalNodes: Int
    public let warnings: [String]
    public let stateVersion: UInt64

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        group = try c.req("group"); importedCount = try c.req("imported_count")
        skippedCount = try c.req("skipped_count"); totalNodes = try c.req("total_nodes")
        warnings = try c.req("warnings"); stateVersion = try c.req("state_version")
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

/// Single node TCP latency probe result returned by `nodes.test_latency`.
public struct NodeLatencyResult: Decodable, Equatable, Sendable, Identifiable {
    public let name: String
    public let host: String
    public let port: UInt16
    public let reachable: Bool
    public let rttMs: UInt64?
    public let error: String?

    public var id: String { name }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        name = try c.req("name"); host = try c.req("host")
        port = try c.req("port"); reachable = try c.req("reachable")
        rttMs = try c.opt("rtt_ms"); error = try c.opt("error")
    }

    public init(
        name: String,
        host: String = "",
        port: UInt16 = 0,
        reachable: Bool,
        rttMs: UInt64? = nil,
        error: String? = nil
    ) {
        self.name = name
        self.host = host
        self.port = port
        self.reachable = reachable
        self.rttMs = rttMs
        self.error = error
    }
}

/// Complete response facts from `nodes.test_latency`.
public struct NodesLatencyResponse: Decodable, Equatable, Sendable {
    public let stateVersion: UInt64
    public let results: [NodeLatencyResult]
    public let testedCount: Int
    public let reachableCount: Int

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        stateVersion = try c.req("state_version"); results = try c.req("results")
        testedCount = try c.req("tested_count"); reachableCount = try c.req("reachable_count")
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

/// Decoded facts from `nodes.remove`.
public struct NodeRemoveResult: Decodable, Equatable, Sendable {
    public let stateVersion: UInt64
    public let removed: Bool
    public let name: String
    public let selectedOutbound: String
    public let fellBackToDirect: Bool

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        stateVersion = try c.req("state_version"); removed = try c.req("removed")
        name = try c.req("name"); selectedOutbound = try c.req("selected_outbound")
        fellBackToDirect = try c.req("fell_back_to_direct")
    }
}

/// Decoded facts from `sysproxy.apply`.
public struct SysProxyApplyResult: Decodable, Equatable, Sendable {
    public let stateVersion: UInt64
    public let sysproxyEnabled: Bool
    public let mixedListen: String?
    public let activeServices: [String]
    public let snapshotExists: Bool
    public let dryRun: Bool

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        stateVersion = try c.req("state_version"); sysproxyEnabled = try c.req("sysproxy_enabled")
        mixedListen = try c.opt("mixed_listen"); activeServices = try c.req("active_services")
        snapshotExists = try c.req("snapshot_exists"); dryRun = try c.req("dry_run")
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
public struct TrafficStats: Decodable, Equatable, Sendable {
    public let stateVersion: UInt64?
    public let upBps: UInt64
    public let downBps: UInt64
    public let totalUpBytes: UInt64
    public let totalDownBytes: UInt64
    public let activeConnections: UInt64

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        stateVersion = try c.opt("state_version"); upBps = try c.req("up_bps")
        downBps = try c.req("down_bps"); totalUpBytes = try c.req("total_up_bytes")
        totalDownBytes = try c.req("total_down_bytes"); activeConnections = try c.req("active_connections")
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
public struct TrafficConnectionRecord: Decodable, Equatable, Sendable, Identifiable {
    public let id: String
    public let target: String
    public let protocolName: String
    public let outbound: String
    public let ruleMatch: String
    public let upBytes: UInt64
    public let downBytes: UInt64
    public let active: Bool
    public let startedAtMs: UInt64

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        id = try c.req("id"); target = try c.req("target")
        protocolName = try c.req("protocol"); outbound = try c.req("outbound")
        ruleMatch = try c.req("rule_match"); upBytes = try c.req("up_bytes")
        downBytes = try c.req("down_bytes"); active = try c.req("active")
        startedAtMs = try c.req("started_at_ms")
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
public struct ConnectionsListResult: Decodable, Equatable, Sendable {
    public let stateVersion: UInt64
    public let activeConnections: Int
    public let connections: [TrafficConnectionRecord]

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        stateVersion = try c.req("state_version"); activeConnections = try c.req("active_connections")
        connections = try c.req("connections")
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
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty,
              !trimmed.contains("\n"),
              !trimmed.contains("\r"),
              !trimmed.contains(" ") else {
            return false
        }
        let lower = trimmed.lowercased()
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
        switch protocolName.lowercased() {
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
