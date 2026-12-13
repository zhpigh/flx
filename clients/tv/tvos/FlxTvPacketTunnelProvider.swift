// SPDX-License-Identifier: Apache-2.0

import Foundation
import CFlxCore
#if canImport(NetworkExtension)
import NetworkExtension
#endif

public enum FlxTvAppGroup {
    public static let suiteName = "group.dev.flx.tv"
    public static let configKey = "flx.tv.config.v1"
}

#if canImport(NetworkExtension)
/// Apple TV tvOS 17+ `NEPacketTunnelProvider`.
/// Uses Fake-IP `198.18.0.0/15` (+1 gateway, +2 DNS) and excludes LAN subnets so
/// AirPlay, HomeKit, and `_flx-push._tcp` Bonjour push remain directly reachable.
public final class FlxTvPacketTunnelProvider: NEPacketTunnelProvider {
    private var engineHandle: OpaquePointer?

    public override func startTunnel(
        options: [String: NSObject]?,
        completionHandler: @escaping (Error?) -> Void
    ) {
        let settings = NEPacketTunnelNetworkSettings(tunnelRemoteAddress: "198.18.0.1")
        settings.mtu = 1400

        let ipv4 = NEIPv4Settings(addresses: ["198.18.0.1"], subnetMasks: ["255.254.0.0"])
        ipv4.includedRoutes = [NEIPv4Route.default()]
        ipv4.excludedRoutes = [
            NEIPv4Route(destinationAddress: "10.0.0.0", subnetMask: "255.0.0.0"),
            NEIPv4Route(destinationAddress: "172.16.0.0", subnetMask: "255.240.0.0"),
            NEIPv4Route(destinationAddress: "192.168.0.0", subnetMask: "255.255.0.0"),
            NEIPv4Route(destinationAddress: "169.254.0.0", subnetMask: "255.255.0.0"),
            NEIPv4Route(destinationAddress: "224.0.0.0", subnetMask: "240.0.0.0")
        ]
        settings.ipv4Settings = ipv4

        let dns = NEDNSSettings(servers: ["198.18.0.2"])
        dns.matchDomains = [""]
        settings.dnsSettings = dns

        setTunnelNetworkSettings(settings) { [weak self] error in
            guard let self else {
                completionHandler(error)
                return
            }
            if let error {
                completionHandler(error)
                return
            }
            guard let tunFd = self.packetFlow.value(forKeyPath: "socket.fileDescriptor") as? Int32 else {
                completionHandler(NSError(domain: "dev.flx.tv.tunnel", code: -5))
                return
            }
            let defaults = UserDefaults(suiteName: FlxTvAppGroup.suiteName)
            let configJson = defaults?.string(forKey: FlxTvAppGroup.configKey) ?? "{}"
            let handle = configJson.withCString { flx_engine_create($0) }
            guard let handle else {
                completionHandler(NSError(domain: "dev.flx.tv.tunnel", code: -3))
                return
            }
            self.engineHandle = handle
            let tunHandle = flx_tun_handle_t(tunFd)
            let rc = configJson.withCString { flx_tunnel_start_with_fd(handle, tunHandle, $0) }
            if rc != 0 {
                flx_engine_destroy(handle)
                self.engineHandle = nil
                completionHandler(NSError(domain: "dev.flx.tv.tunnel", code: Int(rc)))
                return
            }
            completionHandler(nil)
        }
    }

    public override func stopTunnel(
        with reason: NEProviderStopReason,
        completionHandler: @escaping () -> Void
    ) {
        if let handle = engineHandle {
            _ = flx_tunnel_stop(handle)
            flx_engine_destroy(handle)
            engineHandle = nil
        }
        completionHandler()
    }
}
#endif
