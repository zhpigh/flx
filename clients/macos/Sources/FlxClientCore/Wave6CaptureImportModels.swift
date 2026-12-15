// SPDX-License-Identifier: Apache-2.0

import Foundation

// MARK: - Wave 5/6 Import & Weak-Crypto Warning Models

/// Explicit warning emitted when a legacy/weak-crypto protocol (`L2TP/IPsec`, `PPTP`, `SoftEther`) is imported.
public struct LegacyWeakCryptoWarning: Decodable, Equatable, Sendable, Identifiable {
    public let code: String
    public let nodeName: String
    public let protocolName: String
    public let severity: String
    public let recommendedUpgrades: [String]
    public let detail: String

    public var id: String { "\(code):\(nodeName):\(protocolName)" }

    enum CodingKeys: String, CodingKey {
        case code
        case nodeName = "node_name"
        case protocolName = "protocol"
        case severity
        case recommendedUpgrades = "recommended_upgrades"
        case detail
    }

    public init(
        code: String,
        nodeName: String,
        protocolName: String,
        severity: String,
        recommendedUpgrades: [String],
        detail: String
    ) {
        self.code = code
        self.nodeName = nodeName
        self.protocolName = protocolName
        self.severity = severity
        self.recommendedUpgrades = recommendedUpgrades
        self.detail = detail
    }
}

/// Decoded facts from `nodes.import`.
public struct NodesImportResult: Decodable, Equatable, Sendable {
    public let stateVersion: UInt64
    public let format: String
    public let imported: Int
    public let names: [String]
    public let rulesImported: Int
    public let proxyGroupsImported: Int
    public let legacyWarnings: [LegacyWeakCryptoWarning]

    enum CodingKeys: String, CodingKey {
        case stateVersion = "state_version"
        case format
        case imported
        case names
        case rulesImported = "rules_imported"
        case proxyGroupsImported = "proxy_groups_imported"
        case legacyWarnings = "legacy_warnings"
    }

    public init(
        stateVersion: UInt64,
        format: String,
        imported: Int,
        names: [String],
        rulesImported: Int = 0,
        proxyGroupsImported: Int = 0,
        legacyWarnings: [LegacyWeakCryptoWarning] = []
    ) {
        self.stateVersion = stateVersion
        self.format = format
        self.imported = imported
        self.names = names
        self.rulesImported = rulesImported
        self.proxyGroupsImported = proxyGroupsImported
        self.legacyWarnings = legacyWarnings
    }
}

// MARK: - Wave 6 Read-Only OS SysProxy & TUN Capability Models

/// Truthful effective traffic capture mode matching `flx_capture::CaptureMode`.
public enum CaptureMode: String, Codable, Equatable, Sendable {
    case tunActive = "tun_active"
    case mixedFallback = "mixed_fallback"
    case sysProxyFallback = "sys_proxy_fallback"

    public var shortLabel: String {
        switch self {
        case .tunActive: return "Tun"
        case .mixedFallback: return "MixedFallback"
        case .sysProxyFallback: return "SysProxy"
        }
    }
}

/// Cross-platform OS TUN capability probe returned inside `status` (`facts.tun_capability`).
public struct TunCapabilityReport: Codable, Equatable, Sendable {
    public let platform: String
    public let backend: String
    public let privileged: Bool
    public let deviceAvailable: Bool
    public let effectiveMode: CaptureMode
    public let reason: String

    enum CodingKeys: String, CodingKey {
        case platform
        case backend
        case privileged
        case deviceAvailable = "device_available"
        case effectiveMode = "effective_mode"
        case reason
    }

    public init(
        platform: String,
        backend: String,
        privileged: Bool,
        deviceAvailable: Bool,
        effectiveMode: CaptureMode,
        reason: String
    ) {
        self.platform = platform
        self.backend = backend
        self.privileged = privileged
        self.deviceAvailable = deviceAvailable
        self.effectiveMode = effectiveMode
        self.reason = reason
    }
}

/// Single OS proxy endpoint configuration (`flx_capture::ProxyEndpoint`).
public struct ProxyEndpoint: Decodable, Equatable, Sendable {
    public let host: String
    public let port: UInt16
    public let bypass: [String]

    public var addressText: String { "\(host):\(port)" }

    public init(host: String, port: UInt16, bypass: [String] = []) {
        self.host = host
        self.port = port
        self.bypass = bypass
    }
}

/// Atomic snapshot of host OS HTTP / HTTPS / SOCKS proxy settings.
public struct ProxySnapshot: Decodable, Equatable, Sendable {
    public let http: ProxyEndpoint?
    public let https: ProxyEndpoint?
    public let socks: ProxyEndpoint?
    public let capturedAtMs: UInt64

    enum CodingKeys: String, CodingKey {
        case http
        case https
        case socks
        case capturedAtMs = "captured_at_ms"
    }

    public var hasAnyActiveProxy: Bool {
        http != nil || https != nil || socks != nil
    }

    public init(
        http: ProxyEndpoint? = nil,
        https: ProxyEndpoint? = nil,
        socks: ProxyEndpoint? = nil,
        capturedAtMs: UInt64 = 0
    ) {
        self.http = http
        self.https = https
        self.socks = socks
        self.capturedAtMs = capturedAtMs
    }
}

/// Live read-only macOS `networksetup` probe returned in `sysproxy.status` (`facts.probe`).
public struct OsSysProxyProbe: Decodable, Equatable, Sendable {
    public let platform: String
    public let serviceName: String
    public let detectedServices: [String]
    public let snapshot: ProxySnapshot

    enum CodingKeys: String, CodingKey {
        case platform
        case serviceName = "service_name"
        case detectedServices = "detected_services"
        case snapshot
    }

    public init(
        platform: String,
        serviceName: String,
        detectedServices: [String] = [],
        snapshot: ProxySnapshot = ProxySnapshot()
    ) {
        self.platform = platform
        self.serviceName = serviceName
        self.detectedServices = detectedServices
        self.snapshot = snapshot
    }
}

/// Complete read-only response from `sysproxy.status`.
public struct SysProxyStatusReport: Decodable, Equatable, Sendable {
    public let stateVersion: UInt64
    public let managedActive: Bool
    public let probeOk: Bool
    public let probe: OsSysProxyProbe?
    public let probeError: String?
    public let snapshotPath: String?
    public let snapshotPresent: Bool

    enum CodingKeys: String, CodingKey {
        case stateVersion = "state_version"
        case managedActive = "managed_active"
        case probeOk = "probe_ok"
        case probe
        case probeError = "probe_error"
        case snapshotPath = "snapshot_path"
        case snapshotPresent = "snapshot_present"
    }

    public init(
        stateVersion: UInt64,
        managedActive: Bool,
        probeOk: Bool,
        probe: OsSysProxyProbe? = nil,
        probeError: String? = nil,
        snapshotPath: String? = nil,
        snapshotPresent: Bool = false
    ) {
        self.stateVersion = stateVersion
        self.managedActive = managedActive
        self.probeOk = probeOk
        self.probe = probe
        self.probeError = probeError
        self.snapshotPath = snapshotPath
        self.snapshotPresent = snapshotPresent
    }
}
