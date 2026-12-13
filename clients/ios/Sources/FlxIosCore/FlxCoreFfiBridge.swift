// SPDX-License-Identifier: Apache-2.0

import Foundation

/// C-ABI `flx_json_buffer_t` layout mirroring `packaging/ffi/flx_core.h`.
public struct FlxCJsonBuffer {
    public var data: UnsafeMutablePointer<CChar>?
    public var len: Int
    public var statusCode: Int32
}

/// Platform socket protection callback matching `flx_tunnel_protect_callback`.
public typealias FlxTunnelProtectCallback = @convention(c) (Int32, UnsafeMutableRawPointer?) -> Int32

// Direct C-ABI symbols exported by `libflx_core` (`packaging/ffi/flx_core.h`).
@_silgen_name("flx_abi_version")
public func flx_abi_version() -> UInt32

@_silgen_name("flx_engine_create")
public func flx_engine_create(_ configJson: UnsafePointer<CChar>?) -> OpaquePointer?

@_silgen_name("flx_engine_destroy")
public func flx_engine_destroy(_ engine: OpaquePointer?)

@_silgen_name("flx_tunnel_set_protect_callback")
public func flx_tunnel_set_protect_callback(
    _ engine: OpaquePointer?,
    _ cb: FlxTunnelProtectCallback?,
    _ userData: UnsafeMutableRawPointer?
) -> Int32

@_silgen_name("flx_tunnel_start_with_fd")
public func flx_tunnel_start_with_fd(
    _ engine: OpaquePointer?,
    _ tunFd: Int32,
    _ configJson: UnsafePointer<CChar>?
) -> Int32

@_silgen_name("flx_tunnel_stop")
public func flx_tunnel_stop(_ engine: OpaquePointer?) -> Int32

@_silgen_name("flx_engine_handle_rpc")
public func flx_engine_handle_rpc(
    _ engine: OpaquePointer?,
    _ rpcRequestJson: UnsafePointer<CChar>?
) -> FlxCJsonBuffer

@_silgen_name("flx_string_free")
public func flx_string_free(_ ptr: UnsafeMutablePointer<CChar>?)

@_silgen_name("flx_json_buffer_free")
public func flx_json_buffer_free(_ buf: FlxCJsonBuffer)

/// Routing modes matching `flx_core::RoutingMode`.
public enum FlxRoutingMode: String, Codable, CaseIterable, Equatable, Sendable, Identifiable {
    case rule
    case global
    case direct

    public var id: String { rawValue }
}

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

/// Safe Swift wrapper around the `flx_core.h` C-ABI handle.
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

    public func setProtectCallback(_ cb: FlxTunnelProtectCallback?, userData: UnsafeMutableRawPointer? = nil) -> Int32 {
        lock.lock()
        defer { lock.unlock() }
        return flx_tunnel_set_protect_callback(handle, cb, userData)
    }

    public func startTunnel(tunFd: Int32, configJson: String) -> Int32 {
        lock.lock()
        defer { lock.unlock() }
        return configJson.withCString { flx_tunnel_start_with_fd(handle, tunFd, $0) }
    }

    public func stopTunnel() -> Int32 {
        lock.lock()
        defer { lock.unlock() }
        return flx_tunnel_stop(handle)
    }

    public func handleRpc(requestJson: String) -> (statusCode: Int32, payload: String?) {
        lock.lock()
        defer { lock.unlock() }
        let buf = requestJson.withCString { flx_engine_handle_rpc(handle, $0) }
        defer { flx_json_buffer_free(buf) }
        guard let ptr = buf.data else {
            return (buf.statusCode, nil)
        }
        return (buf.statusCode, String(cString: ptr))
    }
}
