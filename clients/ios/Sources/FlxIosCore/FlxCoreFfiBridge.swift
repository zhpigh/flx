// SPDX-License-Identifier: Apache-2.0

import Foundation
import CFlxCore
@_exported import FlxIosModels

/// Platform socket protection callback imported via Clang module `CFlxCore` (true C ABI).
public typealias FlxTunnelProtectCallback = flx_tunnel_protect_callback

/// Fake-IP reserved host offsets (`+1/+2/+3/+4`) on `198.18.0.0/15`.
public struct FlxFakeIpPlan: Codable, Equatable, Sendable {
    public let cidr: String
    public let gatewayAddress: String    // +1: 198.18.0.1
    public let dnsAddress: String        // +2: 198.18.0.2
    public let controlAddress: String    // +3: 198.18.0.3
    public let probeAddress: String      // +4: 198.18.0.4
    public let subnetMask: String

    public static let standard = FlxFakeIpPlan(
        cidr: "198.18.0.0/15",
        gatewayAddress: "198.18.0.1",
        dnsAddress: "198.18.0.2",
        controlAddress: "198.18.0.3",
        probeAddress: "198.18.0.4",
        subnetMask: "255.254.0.0"
    )
}

/// Shared configuration exchanged between main iOS app and Packet Tunnel extension via App Group.
public struct FlxSharedTunnelConfig: Codable, Equatable, Sendable {
    public static let appGroupId = "group.dev.flx.shared"
    public static let configKey = "flx.tunnel.config.v1"

    public var routingMode: FlxRoutingMode
    public var activeExitIso: String
    public var activeExitCity: String
    public var activeLocale: String
    public var fakeIp: FlxFakeIpPlan
    public var mtu: Int
    public var enableHybridHttpProxy: Bool
    public var localProxyPort: Int
    public var excludedLanCidrs: [String]

    public static let `default` = FlxSharedTunnelConfig(
        routingMode: .rule,
        activeExitIso: "JP",
        activeExitCity: "Tokyo",
        activeLocale: "system",
        fakeIp: .standard,
        mtu: 1400,
        enableHybridHttpProxy: true,
        localProxyPort: 10808,
        excludedLanCidrs: [
            "10.0.0.0/8",
            "127.0.0.0/8",
            "169.254.0.0/16",
            "172.16.0.0/12",
            "192.168.0.0/16",
            "224.0.0.0/4",
            "255.255.255.255/32"
        ]
    )

    public static func load() -> FlxSharedTunnelConfig {
        guard let defaults = UserDefaults(suiteName: appGroupId),
              let data = defaults.data(forKey: configKey),
              let decoded = try? JSONDecoder().decode(FlxSharedTunnelConfig.self, from: data) else {
            return .default
        }
        return decoded
    }

    public func save() {
        guard let defaults = UserDefaults(suiteName: Self.appGroupId),
              let encoded = try? JSONEncoder().encode(self) else {
            return
        }
        defaults.set(encoded, forKey: Self.configKey)
    }
}

/// Dual-Layer Kernel Envelope (`code`/`facts` machine layer + `message`/`next_action` human layer).
public struct FlxDualLayerEnvelope: Codable, Equatable, Sendable {
    public let ok: Bool
    public let code: String
    public let activeLocale: String
    public let direction: String
    public let messageKey: String
    public let message: String
    public let nextAction: String?

    enum CodingKeys: String, CodingKey {
        case ok, code, direction, message
        case activeLocale = "active_locale"
        case messageKey = "message_key"
        case nextAction = "next_action"
    }
}

/// Compact anti-lost 200-locale entry matching `locales/manifest.json`.
public struct FlxLocaleEntry: Codable, Equatable, Sendable, Identifiable {
    public let code: String
    public let endonym: String
    public let englishName: String
    public let dir: String
    public let fallback: [String]

    public var id: String { code }

    public static let starterCatalog: [FlxLocaleEntry] = [
        FlxLocaleEntry(code: "en", endonym: "English", englishName: "English", dir: "ltr", fallback: ["en"]),
        FlxLocaleEntry(code: "zh-Hans", endonym: "简体中文", englishName: "Chinese (Simplified)", dir: "ltr", fallback: ["zh-Hans", "en"]),
        FlxLocaleEntry(code: "zh-Hant", endonym: "繁體中文", englishName: "Chinese (Traditional)", dir: "ltr", fallback: ["zh-Hans", "en"]),
        FlxLocaleEntry(code: "ja", endonym: "日本語", englishName: "Japanese", dir: "ltr", fallback: ["en"]),
        FlxLocaleEntry(code: "ko", endonym: "한국어", englishName: "Korean", dir: "ltr", fallback: ["en"]),
        FlxLocaleEntry(code: "de", endonym: "Deutsch", englishName: "German", dir: "ltr", fallback: ["en"]),
        FlxLocaleEntry(code: "fr", endonym: "Français", englishName: "French", dir: "ltr", fallback: ["en"]),
        FlxLocaleEntry(code: "ar", endonym: "العربية", englishName: "Arabic", dir: "rtl", fallback: ["en"]),
        FlxLocaleEntry(code: "es", endonym: "Español", englishName: "Spanish", dir: "ltr", fallback: ["en"]),
        FlxLocaleEntry(code: "hi", endonym: "हिन्दी", englishName: "Hindi", dir: "ltr", fallback: ["en"]),
        FlxLocaleEntry(code: "uk", endonym: "Українська", englishName: "Ukrainian", dir: "ltr", fallback: ["en"])
    ]

    /// Deterministic BCP-47 fallback chain: requested -> base -> system -> en.
    public static func fallbackChain(requested: String, systemFallback: String = "en") -> [String] {
        var chain: [String] = []
        let normalized = requested.replacingOccurrences(of: "_", with: "-")
        if !normalized.isEmpty && normalized != "system" {
            chain.append(normalized)
            if let base = normalized.split(separator: "-").first.map(String.init),
               base != normalized {
                chain.append(base)
            }
        }
        if !systemFallback.isEmpty && !chain.contains(systemFallback) {
            chain.append(systemFallback)
        }
        if !chain.contains("en") {
            chain.append("en")
        }
        return chain
    }
}

/// Safe Swift wrapper around the `CFlxCore` (`flx_core.h`) C-ABI handle.
/// All calls use the Clang-imported C calling convention (zero `@_silgen_name` ABI mismatch).
public final class FlxCoreFfiEngine {
    private let handle: OpaquePointer?
    private let lock = NSLock()

    public init(configJson: String) {
        self.handle = configJson.withCString { flx_engine_create($0) }
    }

    deinit {
        if let h = handle {
            flx_engine_destroy(h)
        }
    }

    public static func abiVersion() -> UInt32 {
        flx_abi_version()
    }

    public static func l1SummaryJson() -> String? {
        guard let ptr = flx_ffi_l1_summary_json() else {
            return nil
        }
        defer { flx_string_free(ptr) }
        return String(cString: ptr)
    }

    /// Decodes the Wave 83-85 `flx_ffi_l1_summary_json()` payload into `FlxL1Summary`.
    public static func l1Summary() -> FlxL1Summary? {
        guard let raw = l1SummaryJson() else {
            return nil
        }
        return FlxL1Summary.parse(json: raw)
    }

    /// Enforces the strict iOS PacketTunnel `< 15 MB` Jetsam hard memory guard.
    public static func isWithinPacketTunnelMemoryBudget(footprintBytes: UInt64) -> Bool {
        footprintBytes < FlxTunnelMemoryBudget.hardLimitBytes
    }

    public static func freeCString(_ ptr: UnsafeMutablePointer<CChar>?) {
        flx_string_free(ptr)
    }

    public func setProtectCallback(_ cb: FlxTunnelProtectCallback?, userData: UnsafeMutableRawPointer? = nil) -> Int32 {
        lock.lock()
        defer { lock.unlock() }
        return flx_tunnel_set_protect_callback(handle, cb, userData)
    }

    public func startTunnel(tunFd: Int32, configJson: String) -> Int32 {
        lock.lock()
        defer { lock.unlock() }
        let tunHandle = flx_tun_handle_t(tunFd)
        return configJson.withCString { flx_tunnel_start_with_fd(handle, tunHandle, $0) }
    }

    public func stopTunnel() -> Int32 {
        lock.lock()
        defer { lock.unlock() }
        return flx_tunnel_stop(handle)
    }

    public func handleRpc(requestJson: String) -> (statusCode: Int32, payload: String?) {
        lock.lock()
        defer { lock.unlock() }
        let buf: flx_json_buffer_t = requestJson.withCString { flx_engine_handle_rpc(handle, $0) }
        defer { flx_json_buffer_free(buf) }
        guard let ptr = buf.data else {
            return (buf.status_code, nil)
        }
        return (buf.status_code, String(cString: ptr))
    }
}
