// SPDX-License-Identifier: Apache-2.0

import Foundation
import FlxIosCore
#if canImport(Darwin)
import Darwin
#endif
#if canImport(NetworkExtension)
import NetworkExtension
#endif

/// Converts a CIDR string (`a.b.c.d/prefix`) into `(address, subnetMask)`.
public struct FlxIPv4RouteSpec: Equatable, Sendable {
    public let address: String
    public let subnetMask: String

    public static func parse(cidr: String) -> FlxIPv4RouteSpec? {
        let parts = cidr.split(separator: "/")
        guard parts.count == 2,
              let prefix = Int(parts[1]),
              (0...32).contains(prefix) else {
            return nil
        }
        let maskBits: UInt32 = prefix == 0 ? 0 : ~UInt32(0) << (32 - prefix)
        let mask = [
            (maskBits >> 24) & 0xFF,
            (maskBits >> 16) & 0xFF,
            (maskBits >> 8) & 0xFF,
            maskBits & 0xFF
        ].map(String.init).joined(separator: ".")
        return FlxIPv4RouteSpec(address: String(parts[0]), subnetMask: mask)
    }
}

/// Reports current resident memory footprint so the NetworkExtension stays strictly < 25 MB.
public enum FlxExtensionMemoryGuard {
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

    public static func isWithinBudget() -> Bool {
        currentFootprintBytes() < FlxMobileMetrics.extensionMemoryBudgetBytes
    }
}

#if canImport(NetworkExtension)
/// Production iOS `NEPacketTunnelProvider` integrating dual-channel TUN + HTTP proxy,
/// Fake-IP `+1/+2/+3/+4` reserved host offsets, LAN excluded routes, App Group state,
/// and `flx_core.h` TUN fd handoff.
public final class PacketTunnelProvider: NEPacketTunnelProvider {
    private var engine: FlxCoreFfiEngine?

    public override func startTunnel(
        options: [String: NSObject]?,
        completionHandler: @escaping (Error?) -> Void
    ) {
        let config = FlxSharedTunnelConfig.load()
        let settings = buildNetworkSettings(from: config)

        setTunnelNetworkSettings(settings) { [weak self] error in
            guard let self else {
                completionHandler(error)
                return
            }
            if let error {
                completionHandler(error)
                return
            }

            guard let tunFd = self.resolveTunnelFileDescriptor() else {
                completionHandler(NSError(
                    domain: "dev.flx.ios.tunnel",
                    code: -5,
                    userInfo: [NSLocalizedDescriptionKey: "Unable to resolve utun file descriptor"]
                ))
                return
            }

            let encoded = (try? JSONEncoder().encode(config))
                .flatMap { String(data: $0, encoding: .utf8) } ?? "{}"
            let core = FlxCoreFfiEngine(configJson: encoded)
            let startCode = core.startTunnel(tunFd: tunFd, configJson: encoded)
            if startCode != 0 {
                completionHandler(NSError(
                    domain: "dev.flx.ios.tunnel",
                    code: Int(startCode),
                    userInfo: [NSLocalizedDescriptionKey: "flx_tunnel_start_with_fd failed"]
                ))
                return
            }
            self.engine = core
            completionHandler(nil)
        }
    }

    public override func stopTunnel(
        with reason: NEProviderStopReason,
        completionHandler: @escaping () -> Void
    ) {
        _ = engine?.stopTunnel()
        engine = nil
        completionHandler()
    }

    public override func handleAppMessage(
        _ messageData: Data,
        completionHandler: ((Data?) -> Void)?
    ) {
        guard let requestJson = String(data: messageData, encoding: .utf8),
              let core = engine else {
            completionHandler?(nil)
            return
        }
        let (_, response) = core.handleRpc(requestJson: requestJson)
        completionHandler?(response?.data(using: .utf8))
    }

    /// Builds `NEPacketTunnelNetworkSettings` with Fake-IP `+1/+2/+3/+4` addressing,
    /// `tun-excluded-routes` for LAN subnets, and optional dual-channel `NEProxySettings`.
    public func buildNetworkSettings(from config: FlxSharedTunnelConfig) -> NEPacketTunnelNetworkSettings {
        let settings = NEPacketTunnelNetworkSettings(tunnelRemoteAddress: config.fakeIp.gatewayAddress)
        settings.mtu = NSNumber(value: config.mtu)

        let ipv4 = NEIPv4Settings(
            addresses: [config.fakeIp.gatewayAddress],
            subnetMasks: [config.fakeIp.subnetMask]
        )
        ipv4.includedRoutes = [NEIPv4Route.default()]
        ipv4.excludedRoutes = config.excludedLanCidrs.compactMap { cidr in
            guard let spec = FlxIPv4RouteSpec.parse(cidr: cidr) else { return nil }
            return NEIPv4Route(destinationAddress: spec.address, subnetMask: spec.subnetMask)
        }
        settings.ipv4Settings = ipv4

        let dns = NEDNSSettings(servers: [config.fakeIp.dnsAddress])
        dns.matchDomains = [""]
        settings.dnsSettings = dns

        if config.enableHybridHttpProxy {
            let proxy = NEProxySettings()
            proxy.httpEnabled = true
            proxy.httpsEnabled = true
            proxy.httpServer = NEProxyServer(address: "127.0.0.1", port: config.localProxyPort)
            proxy.httpsServer = NEProxyServer(address: "127.0.0.1", port: config.localProxyPort)
            proxy.excludeSimpleHostnames = true
            proxy.exceptionList = [
                "localhost", "127.0.0.1", "10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16", "*.local"
            ]
            settings.proxySettings = proxy
        }
        return settings
    }

    private func resolveTunnelFileDescriptor() -> Int32? {
        if let fd = packetFlow.value(forKeyPath: "socket.fileDescriptor") as? Int32, fd >= 0 {
            return fd
        }
        return nil
    }
}
#endif
