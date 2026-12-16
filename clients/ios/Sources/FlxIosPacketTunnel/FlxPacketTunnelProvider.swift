// SPDX-License-Identifier: Apache-2.0

import Foundation
import FlxIosCore
#if canImport(NetworkExtension)
import NetworkExtension
#endif

#if canImport(NetworkExtension)
/// Production iOS `NEPacketTunnelProvider` for flx:
/// - Configures dual-overlay IPv4 TUN: Fake-IP `198.18.0.0/15` + CGNAT `100.64.0.0/10` virtual LAN.
/// - Wires embedded `.flx` MagicDNS (`100.100.100.100`) and Rule/Global split-route exclusion.
/// - Enforces a hard `< 15 MB` (`FlxTunnelMemoryBudget.hardLimitBytes`) Jetsam memory guard
///   at startup and via periodic background watermark monitoring.
public final class FlxPacketTunnelProvider: NEPacketTunnelProvider {
    private static let errorDomain = "dev.flx.ios.tunnel"
    private static let memoryCheckIntervalSecs: TimeInterval = 5.0

    private var engine: FlxCoreFfiEngine?
    private var memoryTimer: DispatchSourceTimer?
    private var magicDns = FlxMagicDnsTable()
    private var activeMeshPlan = FlxCgnatMeshPlan.standard

    public override func startTunnel(
        options: [String: NSObject]?,
        completionHandler: @escaping (Error?) -> Void
    ) {
        let preflight = FlxTunnelMemoryBudget.evaluateCurrentProcess()
        guard preflight.withinBudget else {
            completionHandler(NSError(
                domain: Self.errorDomain,
                code: -8,
                userInfo: [
                    NSLocalizedDescriptionKey:
                        "Extension memory \(preflight.footprintBytes) exceeds 15 MB hard limit"
                ]
            ))
            return
        }

        let config = FlxSharedTunnelConfig.load()
        let meshIp = (options?["mesh_virtual_ip"] as? String) ?? activeMeshPlan.localVirtualIp
        activeMeshPlan = FlxCgnatMeshPlan(localVirtualIp: meshIp)
        let settings = buildNetworkSettings(from: config, meshPlan: activeMeshPlan)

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
                    domain: Self.errorDomain,
                    code: -5,
                    userInfo: [NSLocalizedDescriptionKey: "Unable to resolve utun file descriptor"]
                ))
                return
            }

            let encoded = Self.encodeTunnelBootstrap(config: config, meshPlan: self.activeMeshPlan)
            let core = FlxCoreFfiEngine(configJson: encoded)
            let startCode = core.startTunnel(tunFd: tunFd, configJson: encoded)
            if startCode != 0 {
                completionHandler(NSError(
                    domain: Self.errorDomain,
                    code: Int(startCode),
                    userInfo: [NSLocalizedDescriptionKey: "flx_tunnel_start_with_fd failed (\(startCode))"]
                ))
                return
            }
            self.engine = core
            self.startMemoryWatchdog()
            completionHandler(nil)
        }
    }

    public override func stopTunnel(
        with reason: NEProviderStopReason,
        completionHandler: @escaping () -> Void
    ) {
        stopMemoryWatchdog()
        _ = engine?.stopTunnel()
        engine = nil
        completionHandler()
    }

    public override func handleAppMessage(
        _ messageData: Data,
        completionHandler: ((Data?) -> Void)?
    ) {
        guard let requestJson = String(data: messageData, encoding: .utf8) else {
            completionHandler?(nil)
            return
        }

        if requestJson.contains("\"memory.status\"") {
            let snap = FlxTunnelMemoryBudget.evaluateCurrentProcess()
            let data = try? JSONEncoder().encode(snap)
            completionHandler?(data)
            return
        }

        if requestJson.contains("\"magicdns.resolve\""),
           let payload = try? JSONSerialization.jsonObject(with: messageData) as? [String: Any],
           let params = payload["params"] as? [String: Any],
           let host = params["host"] as? String {
            let ip = magicDns.resolveForward(host)
            let reply: [String: Any] = [
                "ok": ip != nil,
                "host": host,
                "virtual_ip": ip ?? ""
            ]
            completionHandler?(try? JSONSerialization.data(withJSONObject: reply))
            return
        }

        guard let core = engine else {
            completionHandler?(nil)
            return
        }
        let (_, response) = core.handleRpc(requestJson: requestJson)
        completionHandler?(response?.data(using: .utf8))
    }

    /// Builds `NEPacketTunnelNetworkSettings` combining:
    /// - Fake-IP `198.18.0.1/15` + CGNAT `100.64.x.y/10` addresses
    /// - Rule mode CN-direct + LAN excluded routes, or Global mode LAN-only excluded routes
    /// - Embedded `.flx` MagicDNS (`100.100.100.100`) + Fake-IP DNS (`198.18.0.2`)
    /// - Optional hybrid local HTTP proxy excluding `100.64.0.0/10` and `*.flx`
    public func buildNetworkSettings(
        from config: FlxSharedTunnelConfig,
        meshPlan: FlxCgnatMeshPlan = .standard
    ) -> NEPacketTunnelNetworkSettings {
        let plan = FlxTunnelRoutePlan.build(
            mode: config.routingMode,
            fakeIpGateway: config.fakeIp.gatewayAddress,
            fakeIpMask: config.fakeIp.subnetMask,
            fakeIpDns: config.fakeIp.dnsAddress,
            excludedLanCidrs: config.excludedLanCidrs,
            meshPlan: meshPlan
        )

        let settings = NEPacketTunnelNetworkSettings(tunnelRemoteAddress: config.fakeIp.gatewayAddress)
        settings.mtu = NSNumber(value: config.mtu)

        let ipv4 = NEIPv4Settings(
            addresses: plan.ipv4Addresses,
            subnetMasks: plan.ipv4SubnetMasks
        )
        ipv4.includedRoutes = [
            NEIPv4Route.default(),
            NEIPv4Route(destinationAddress: "198.18.0.0", subnetMask: "255.254.0.0"),
            NEIPv4Route(destinationAddress: FlxCgnatMeshPlan.cgnatNetwork, subnetMask: meshPlan.subnetMask)
        ]
        ipv4.excludedRoutes = plan.excludedCidrs.compactMap { cidr in
            guard let spec = FlxIPv4RouteSpec.parse(cidr: cidr) else { return nil }
            return NEIPv4Route(destinationAddress: spec.address, subnetMask: spec.subnetMask)
        }
        settings.ipv4Settings = ipv4

        let dns = NEDNSSettings(servers: plan.dnsServers)
        dns.matchDomains = plan.dnsMatchDomains
        dns.searchDomains = plan.dnsSearchDomains
        settings.dnsSettings = dns

        if config.enableHybridHttpProxy {
            let proxy = NEProxySettings()
            proxy.httpEnabled = true
            proxy.httpsEnabled = true
            proxy.httpServer = NEProxyServer(address: "127.0.0.1", port: config.localProxyPort)
            proxy.httpsServer = NEProxyServer(address: "127.0.0.1", port: config.localProxyPort)
            proxy.excludeSimpleHostnames = true
            proxy.exceptionList = plan.proxyExceptionList
            settings.proxySettings = proxy
        }
        return settings
    }

    private func startMemoryWatchdog() {
        stopMemoryWatchdog()
        let timer = DispatchSource.makeTimerSource(queue: DispatchQueue.global(qos: .utility))
        timer.schedule(
            deadline: .now() + Self.memoryCheckIntervalSecs,
            repeating: Self.memoryCheckIntervalSecs
        )
        timer.setEventHandler { [weak self] in
            self?.enforceMemoryBudget()
        }
        memoryTimer = timer
        timer.resume()
    }

    private func stopMemoryWatchdog() {
        memoryTimer?.cancel()
        memoryTimer = nil
    }

    private func enforceMemoryBudget() {
        let snap = FlxTunnelMemoryBudget.evaluateCurrentProcess()
        switch snap.pressure {
        case .normal:
            break
        case .warning:
            _ = engine?.handleRpc(
                requestJson: "{\"jsonrpc\":\"2.0\",\"id\":\"mem-trim\",\"method\":\"memory.trim\",\"params\":{\"dns_cap\":\(snap.recommendedDnsCacheEntries),\"batch_size\":\(snap.recommendedPacketBatchSize)}}"
            )
        case .critical:
            stopMemoryWatchdog()
            _ = engine?.stopTunnel()
            engine = nil
            cancelTunnelWithError(NSError(
                domain: Self.errorDomain,
                code: -8,
                userInfo: [
                    NSLocalizedDescriptionKey:
                        "Aborted tunnel to prevent iOS 15 MB Jetsam kill (\(snap.footprintBytes) bytes)"
                ]
            ))
        }
    }

    private static func encodeTunnelBootstrap(
        config: FlxSharedTunnelConfig,
        meshPlan: FlxCgnatMeshPlan
    ) -> String {
        let payload: [String: Any] = [
            "routing_mode": FlxRoutingMode.normalizeForeground(config.routingMode.rawValue).rawValue,
            "mtu": config.mtu,
            "fake_ip_cidr": config.fakeIp.cidr,
            "mesh_cgnat_cidr": FlxCgnatMeshPlan.cgnatCidr,
            "mesh_virtual_ip": meshPlan.localVirtualIp,
            "magic_dns_server": meshPlan.magicDnsServer,
            "magic_dns_domain": meshPlan.magicDnsDomain,
            "memory_hard_limit_bytes": FlxTunnelMemoryBudget.hardLimitBytes,
            "memory_soft_watermark_bytes": FlxTunnelMemoryBudget.softWatermarkBytes
        ]
        guard let data = try? JSONSerialization.data(withJSONObject: payload),
              let str = String(data: data, encoding: .utf8) else {
            return "{}"
        }
        return str
    }

    private func resolveTunnelFileDescriptor() -> Int32? {
        if let fd = packetFlow.value(forKeyPath: "socket.fileDescriptor") as? Int32, fd >= 0 {
            return fd
        }
        return nil
    }
}
#endif
