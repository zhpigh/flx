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

    enum CodingKeys: String, CodingKey {
        case group
        case importedCount = "imported_count"
        case skippedCount = "skipped_count"
        case totalNodes = "total_nodes"
        case warnings
        case stateVersion = "state_version"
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

    enum CodingKeys: String, CodingKey {
        case name
        case host
        case port
        case reachable
        case rttMs = "rtt_ms"
        case error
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

    enum CodingKeys: String, CodingKey {
        case stateVersion = "state_version"
        case results
        case testedCount = "tested_count"
        case reachableCount = "reachable_count"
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

    enum CodingKeys: String, CodingKey {
        case stateVersion = "state_version"
        case removed
        case name
        case selectedOutbound = "selected_outbound"
        case fellBackToDirect = "fell_back_to_direct"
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

    enum CodingKeys: String, CodingKey {
        case stateVersion = "state_version"
        case sysproxyEnabled = "sysproxy_enabled"
        case mixedListen = "mixed_listen"
        case activeServices = "active_services"
        case snapshotExists = "snapshot_exists"
        case dryRun = "dry_run"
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

    enum CodingKeys: String, CodingKey {
        case stateVersion = "state_version"
        case upBps = "up_bps"
        case downBps = "down_bps"
        case totalUpBytes = "total_up_bytes"
        case totalDownBytes = "total_down_bytes"
        case activeConnections = "active_connections"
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

    enum CodingKeys: String, CodingKey {
        case id
        case target
        case protocolName = "protocol"
        case outbound
        case ruleMatch = "rule_match"
        case upBytes = "up_bytes"
        case downBytes = "down_bytes"
        case active
        case startedAtMs = "started_at_ms"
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

    enum CodingKeys: String, CodingKey {
        case stateVersion = "state_version"
        case activeConnections = "active_connections"
        case connections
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
