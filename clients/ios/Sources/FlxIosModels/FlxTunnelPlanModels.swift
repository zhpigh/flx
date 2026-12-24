// SPDX-License-Identifier: Apache-2.0

import Foundation
#if canImport(Darwin)
import Darwin
#endif

/// RFC 6598 `100.64.0.0/10` CGNAT virtual LAN & `.flx` MagicDNS tunnel plan.
public struct FlxCgnatMeshPlan: Codable, Equatable, Sendable {
    public static let cgnatCidr = "100.64.0.0/10"
    public static let cgnatNetwork = "100.64.0.0"
    public static let cgnatSubnetMask = "255.192.0.0"
    public static let defaultMagicDnsServer = "100.100.100.100"
    public static let defaultMagicDnsDomain = "flx"

    public let localVirtualIp: String
    public let subnetMask: String
    public let magicDnsServer: String
    public let magicDnsDomain: String

    public init(
        localVirtualIp: String = "100.64.1.10",
        subnetMask: String = FlxCgnatMeshPlan.cgnatSubnetMask,
        magicDnsServer: String = FlxCgnatMeshPlan.defaultMagicDnsServer,
        magicDnsDomain: String = FlxCgnatMeshPlan.defaultMagicDnsDomain
    ) {
        self.localVirtualIp = Self.isValidCgnatHostIp(localVirtualIp) ? localVirtualIp : "100.64.1.10"
        self.subnetMask = subnetMask
        self.magicDnsServer = magicDnsServer
        self.magicDnsDomain = magicDnsDomain
    }

    public static let standard = FlxCgnatMeshPlan()

    /// Matches `crates/flx-mesh/src/ipam.rs::is_valid_cgnat_host_ip`.
    public static func isValidCgnatHostIp(_ ip: String) -> Bool {
        let parts = ip.split(separator: ".", omittingEmptySubsequences: false)
        guard parts.count == 4,
              let o0 = UInt8(parts[0]),
              let o1 = UInt8(parts[1]),
              let o2 = UInt8(parts[2]),
              let o3 = UInt8(parts[3]) else {
            return false
        }
        guard o0 == 100, (o1 & 0xC0) == 64 else { return false }
        if o3 == 0 || o3 == 255 { return false }
        if o1 == 64 && o2 == 0 { return false }
        if o1 == 127 && o2 == 255 { return false }
        if o1 == 100 && o2 == 100 && o3 == 100 { return false }
        return true
    }

    public static func formatReversePtr(ipv4: String) -> String? {
        let parts = ipv4.split(separator: ".", omittingEmptySubsequences: false)
        guard parts.count == 4 else { return nil }
        return "\(parts[3]).\(parts[2]).\(parts[1]).\(parts[0]).in-addr.arpa"
    }
}

/// Three-state peer lifecycle for embedded MagicDNS record visibility.
public enum FlxTunnelPeerState: String, Codable, Equatable, Sendable {
    case connected
    case disconnected
    case forgotten
}

/// Embedded `.flx` MagicDNS resolver with strict RFC 1035 label sanitization and 3-state peer lifecycle.
public struct FlxMagicDnsTable: Equatable, Sendable {
    public struct Entry: Equatable, Sendable {
        public let peerId: String
        public let slug: String
        public let virtualIp: String
        public var state: FlxTunnelPeerState

        public var fqdn: String { "\(slug).\(FlxCgnatMeshPlan.defaultMagicDnsDomain)" }
    }

    private static let reservedSlugs: Set<String> = ["localhost", "flx", "magicdns", "in-addr", "arpa"]
    private var entries: [String: Entry] = [:]

    public init() {}

    public static func normalizeSlug(_ raw: String) -> String? {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, !trimmed.contains("..") else { return nil }
        var out = ""
        var prevDash = false
        for scalar in trimmed.unicodeScalars {
            guard scalar.isASCII, scalar.value >= 0x20, scalar.value <= 0x7E else { return nil }
            let ch = Character(scalar)
            if ch.isLetter || ch.isNumber {
                out.append(ch.lowercased())
                prevDash = false
            } else if ch == " " || ch == "-" || ch == "_" {
                if !prevDash && !out.isEmpty {
                    out.append("-")
                    prevDash = true
                }
            } else {
                return nil
            }
        }
        while out.hasSuffix("-") { out.removeLast() }
        guard !out.isEmpty, out.count <= 63, !reservedSlugs.contains(out) else { return nil }
        return out
    }

    @discardableResult
    public mutating func upsert(
        peerId: String,
        deviceName: String,
        virtualIp: String,
        state: FlxTunnelPeerState = .connected
    ) -> Entry? {
        guard let slug = Self.normalizeSlug(deviceName),
              FlxCgnatMeshPlan.isValidCgnatHostIp(virtualIp) else {
            return nil
        }
        let entry = Entry(peerId: peerId, slug: slug, virtualIp: virtualIp, state: state)
        entries[peerId] = entry
        return entry
    }

    public mutating func setState(peerId: String, state: FlxTunnelPeerState) {
        if state == .forgotten {
            entries.removeValue(forKey: peerId)
        } else {
            entries[peerId]?.state = state
        }
    }

    public func resolveForward(_ host: String) -> String? {
        var clean = host.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        if clean.hasSuffix(".") { clean.removeLast() }
        let suffix = ".\(FlxCgnatMeshPlan.defaultMagicDnsDomain)"
        guard clean.hasSuffix(suffix) else { return nil }
        let slug = String(clean.dropLast(suffix.count))
        return entries.values.first(where: { $0.slug == slug && $0.state == .connected })?.virtualIp
    }

    public func resolveReversePtr(_ ptr: String) -> String? {
        var clean = ptr.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        if clean.hasSuffix(".") { clean.removeLast() }
        let suffix = ".in-addr.arpa"
        guard clean.hasSuffix(suffix) else { return nil }
        let octs = clean.dropLast(suffix.count).split(separator: ".")
        guard octs.count == 4 else { return nil }
        let ip = "\(octs[3]).\(octs[2]).\(octs[1]).\(octs[0])"
        return entries.values.first(where: { $0.virtualIp == ip && $0.state == .connected })?.fqdn
    }
}

/// Pure-Swift rule/global split planner consumed by `FlxPacketTunnelProvider` and verified by XCTest.
public struct FlxTunnelRoutePlan: Equatable, Sendable {
    public let ipv4Addresses: [String]
    public let ipv4SubnetMasks: [String]
    public let includedCidrs: [String]
    public let excludedCidrs: [String]
    public let dnsServers: [String]
    public let dnsMatchDomains: [String]
    public let dnsSearchDomains: [String]
    public let proxyExceptionList: [String]
    public let routingMode: FlxRoutingMode

    public static let cnDirectBypassCidrs: [String] = [
        "1.0.1.0/24", "1.2.0.0/16", "14.16.0.0/12", "27.0.0.0/11", "36.0.0.0/10",
        "39.128.0.0/10", "59.32.0.0/11", "60.0.0.0/10", "101.0.0.0/10",
        "110.0.0.0/9", "112.0.0.0/9", "114.0.0.0/9", "116.0.0.0/9",
        "118.0.0.0/9", "120.0.0.0/9", "180.64.0.0/10", "223.64.0.0/10"
    ]

    public static func build(
        mode: FlxRoutingMode,
        fakeIpGateway: String = "198.18.0.1",
        fakeIpMask: String = "255.254.0.0",
        fakeIpDns: String = "198.18.0.2",
        excludedLanCidrs: [String],
        meshPlan: FlxCgnatMeshPlan = .standard
    ) -> FlxTunnelRoutePlan {
        let effectiveMode = FlxRoutingMode.normalizeForeground(mode.rawValue)
        var excluded = excludedLanCidrs
        if effectiveMode == .rule {
            for cidr in cnDirectBypassCidrs where !excluded.contains(cidr) {
                excluded.append(cidr)
            }
        }
        let included = [
            "0.0.0.0/0",
            "198.18.0.0/15",
            FlxCgnatMeshPlan.cgnatCidr
        ]
        return FlxTunnelRoutePlan(
            ipv4Addresses: [fakeIpGateway, meshPlan.localVirtualIp],
            ipv4SubnetMasks: [fakeIpMask, meshPlan.subnetMask],
            includedCidrs: included,
            excludedCidrs: excluded,
            dnsServers: [fakeIpDns, meshPlan.magicDnsServer],
            dnsMatchDomains: ["", meshPlan.magicDnsDomain],
            dnsSearchDomains: [meshPlan.magicDnsDomain],
            proxyExceptionList: [
                "localhost", "127.0.0.1", "10.0.0.0/8", "172.16.0.0/12",
                "192.168.0.0/16", FlxCgnatMeshPlan.cgnatCidr,
                "*.\(meshPlan.magicDnsDomain)", "*.local"
            ],
            routingMode: effectiveMode
        )
    }
}

/// Strict `< 15 MB` iOS NetworkExtension Jetsam memory watermark guard.
public enum FlxMemoryPressureLevel: String, Codable, Equatable, Sendable {
    case normal
    case warning
    case critical
}

public struct FlxMemoryGuardSnapshot: Codable, Equatable, Sendable {
    public let footprintBytes: UInt64
    public let softWatermarkBytes: UInt64
    public let hardLimitBytes: UInt64
    public let pressure: FlxMemoryPressureLevel
    public let withinBudget: Bool
    public let recommendedPacketBatchSize: Int
    public let recommendedDnsCacheEntries: Int
}

public enum FlxTunnelMemoryBudget {
    /// Strict iOS NEPacketTunnelProvider Jetsam redline: 15 MiB (15,728,640 bytes).
    public static let hardLimitBytes: UInt64 = 15 * 1024 * 1024
    /// Soft watermark where cache trimming & batch throttling activate: 12 MiB.
    public static let softWatermarkBytes: UInt64 = 12 * 1024 * 1024

    public static func currentFootprintBytes() -> UInt64 {
        #if canImport(Darwin)
        var info = task_vm_info_data_t()
        var count = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size) / 4
        let result = withUnsafeMutablePointer(to: &info) { ptr in
            ptr.withMemoryRebound(to: integer_t.self, capacity: Int(count)) { intPtr in
                task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), intPtr, &count)
            }
        }
        return result == KERN_SUCCESS ? UInt64(info.phys_footprint) : 0
        #else
        return 0
        #endif
    }

    public static func evaluate(footprintBytes: UInt64) -> FlxMemoryGuardSnapshot {
        let level: FlxMemoryPressureLevel
        let batchSize: Int
        let dnsCap: Int
        if footprintBytes >= hardLimitBytes {
            level = .critical
            batchSize = 8
            dnsCap = 64
        } else if footprintBytes >= softWatermarkBytes {
            level = .warning
            batchSize = 24
            dnsCap = 256
        } else {
            level = .normal
            batchSize = 64
            dnsCap = 1024
        }
        return FlxMemoryGuardSnapshot(
            footprintBytes: footprintBytes,
            softWatermarkBytes: softWatermarkBytes,
            hardLimitBytes: hardLimitBytes,
            pressure: level,
            withinBudget: footprintBytes < hardLimitBytes,
            recommendedPacketBatchSize: batchSize,
            recommendedDnsCacheEntries: dnsCap
        )
    }

    public static func evaluateCurrentProcess() -> FlxMemoryGuardSnapshot {
        evaluate(footprintBytes: currentFootprintBytes())
    }
}
