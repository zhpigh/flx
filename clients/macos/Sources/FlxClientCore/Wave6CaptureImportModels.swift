// SPDX-License-Identifier: Apache-2.0

import Foundation

// MARK: - Wave 5/6 Import & Weak-Crypto Warning Models

/// Explicit warning emitted when a legacy/weak-crypto protocol (`L2TP/IPsec`, `PPTP`, `SoftEther`) is imported.
public struct LegacyWeakCryptoWarning: FlxJsonDecodable, FlxTestEquatable, Identifiable {
    public let code: String
    public let nodeName: String
    public let protocolName: String
    public let severity: String
    public let recommendedUpgrades: [String]
    public let detail: String

    public var id: String { "\(code):\(nodeName):\(protocolName)" }

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        code = d.reqStr("code"); nodeName = d.reqStr("node_name")
        protocolName = d.reqStr("protocol"); severity = d.reqStr("severity")
        recommendedUpgrades = d.reqArr("recommended_upgrades"); detail = d.reqStr("detail")
        guard d.ok else { return nil }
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
public struct NodesImportResult: FlxJsonDecodable, FlxTestEquatable {
    public let stateVersion: UInt64
    public let format: String
    public let imported: Int
    public let names: [String]
    public let rulesImported: Int
    public let proxyGroupsImported: Int
    public let legacyWarnings: [LegacyWeakCryptoWarning]
    public let skippedCount: Int
    public let warnings: [String]

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        stateVersion = d.reqU64("state_version"); format = d.reqStr("format")
        imported = d.reqInt("imported"); names = d.reqArr("names")
        rulesImported = d.reqInt("rules_imported"); proxyGroupsImported = d.reqInt("proxy_groups_imported")
        legacyWarnings = d.reqList("legacy_warnings", LegacyWeakCryptoWarning.self)
        skippedCount = d.int("skipped_count")
        warnings = d.arr("warnings")
        guard d.ok else { return nil }
    }

    public init(
        stateVersion: UInt64,
        format: String,
        imported: Int,
        names: [String],
        rulesImported: Int = 0,
        proxyGroupsImported: Int = 0,
        legacyWarnings: [LegacyWeakCryptoWarning] = [],
        skippedCount: Int = 0,
        warnings: [String] = []
    ) {
        self.stateVersion = stateVersion
        self.format = format
        self.imported = imported
        self.names = names
        self.rulesImported = rulesImported
        self.proxyGroupsImported = proxyGroupsImported
        self.legacyWarnings = legacyWarnings
        self.skippedCount = skippedCount
        self.warnings = warnings
    }
}

// MARK: - Wave 6 Read-Only OS SysProxy & TUN Capability Models

/// Truthful effective traffic capture mode matching `flx_capture::CaptureMode`.
public enum CaptureMode: String, FlxDecodeOnlyModel, Equatable, Sendable {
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
public struct TunCapabilityReport: FlxDecodeOnlyModel, FlxJsonDecodable, FlxTestEquatable {
    public let platform: String
    public let backend: String
    public let privileged: Bool
    public let deviceAvailable: Bool
    public let effectiveMode: CaptureMode
    public let reason: String

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        platform = d.reqStr("platform"); backend = d.reqStr("backend"); privileged = d.reqBool("privileged")
        deviceAvailable = d.reqBool("device_available")
        effectiveMode = d.reqEnum("effective_mode", CaptureMode.self, .sysProxyFallback)
        reason = d.reqStr("reason")
        guard d.ok else { return nil }
    }

    #if !FLX_LEAN_RELEASE
    enum CodingKeys: String, CodingKey {
        case platform, backend, privileged, deviceAvailable = "device_available"
        case effectiveMode = "effective_mode", reason
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: FlxKey.self)
        platform = try c.req("platform"); backend = try c.req("backend"); privileged = try c.req("privileged")
        deviceAvailable = try c.req("device_available"); effectiveMode = try c.req("effective_mode")
        reason = try c.req("reason")
    }
    #endif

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
public struct ProxyEndpoint: FlxJsonDecodable, FlxTestEquatable {
    public let host: String
    public let port: UInt16
    public let bypass: [String]

    public var addressText: String { "\(host):\(port)" }

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        host = d.reqStr("host"); port = d.reqU16("port"); bypass = d.reqArr("bypass")
        guard d.ok else { return nil }
    }

    public init(host: String, port: UInt16, bypass: [String] = []) {
        self.host = host
        self.port = port
        self.bypass = bypass
    }
}

/// Atomic snapshot of host OS HTTP / HTTPS / SOCKS proxy settings.
public struct ProxySnapshot: FlxJsonDecodable, FlxTestEquatable {
    public let http: ProxyEndpoint?
    public let https: ProxyEndpoint?
    public let socks: ProxyEndpoint?
    public let capturedAtMs: UInt64

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        http = d.optObj("http", ProxyEndpoint.self); https = d.optObj("https", ProxyEndpoint.self)
        socks = d.optObj("socks", ProxyEndpoint.self); capturedAtMs = d.reqU64("captured_at_ms")
        guard d.ok else { return nil }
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
public struct OsSysProxyProbe: FlxJsonDecodable, FlxTestEquatable {
    public let platform: String
    public let serviceName: String
    public let detectedServices: [String]
    public let snapshot: ProxySnapshot

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json), let snap = d.reqObj("snapshot", ProxySnapshot.self) else { return nil }
        platform = d.reqStr("platform"); serviceName = d.reqStr("service_name")
        detectedServices = d.reqArr("detected_services"); snapshot = snap
        guard d.ok else { return nil }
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
public struct SysProxyStatusReport: FlxJsonDecodable, FlxTestEquatable {
    public let stateVersion: UInt64
    public let managedActive: Bool
    public let probeOk: Bool
    public let probe: OsSysProxyProbe?
    public let probeError: String?
    public let snapshotPath: String?
    public let snapshotPresent: Bool

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        stateVersion = d.reqU64("state_version"); managedActive = d.reqBool("managed_active")
        probeOk = d.reqBool("probe_ok"); probe = d.optObj("probe", OsSysProxyProbe.self)
        probeError = d.optStr("probe_error"); snapshotPath = d.optStr("snapshot_path")
        snapshotPresent = d.reqBool("snapshot_present")
        guard d.ok else { return nil }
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
