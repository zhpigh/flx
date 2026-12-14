// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import Foundation

/// Deterministic realistic fixtures for offline 2x Retina SwiftUI screenshot rendering.
@MainActor
enum EvidenceFixtures {
    static func makeBaseViewModel(
        theme: ThemePreference,
        locale: String
    ) -> (AppViewModel, ThemeController, GlobalLocaleStore) {
        let suite = "dev.flx.evidence.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defaults.removePersistentDomain(forName: suite)

        let tc = ThemeController(defaults: defaults, systemAppearance: theme == .light ? .light : .dark)
        tc.setPreference(theme)
        let ls = GlobalLocaleStore(defaults: defaults, preferredLanguages: [locale])
        ls.setPreference(locale)

        let fixedNow = Date(timeIntervalSince1970: 1_760_000_000)
        let vm = AppViewModel(
            transport: StaticNoopTransport(),
            themeController: tc,
            localeStore: ls,
            nowProvider: { fixedNow }
        )
        vm.inspectorVisible = true
        vm.connectionPhase = .connected
        vm.nodes = [
            OutboundNode(name: "jp-tokyo-01", protocolName: "vless", server: "tokyo.flx.example", port: 443),
            OutboundNode(name: "sg-edge-02", protocolName: "hysteria2", server: "sg.flx.example", port: 443),
            OutboundNode(name: "de-frankfurt-01", protocolName: "wireguard", server: "fra.flx.example", port: 51820),
            OutboundNode(name: "direct", protocolName: "direct", server: "", port: 0)
        ]
        vm.status = StatusSnapshot(
            stateVersion: 14,
            mode: .rule,
            selectedOutbound: "jp-tokyo-01",
            theme: theme,
            effectiveTheme: tc.resolvedTheme,
            locale: locale,
            activeLocale: ls.activeLocale,
            fakeIp: true,
            sniffing: true,
            killSwitch: true,
            nodeCount: 4,
            activeLeases: 0,
            activeIsolatedProxies: 0,
            pendingTx: nil,
            availableThemes: ThemePreference.allCases.map(\.rawValue),
            supportedLocalesCount: 200,
            mixedListen: "127.0.0.1:54120",
            tunCapability: TunCapabilityReport(
                platform: "macos",
                backend: "macos_utun",
                privileged: false,
                deviceAvailable: true,
                effectiveMode: .mixedFallback,
                reason: "non-root user uses loopback mixed proxy fallback"
            )
        )
        vm.sysProxyStatus = SysProxyStatusReport(
            stateVersion: 14,
            managedActive: false,
            probeOk: true,
            probe: OsSysProxyProbe(
                platform: "macos",
                serviceName: "Wi-Fi",
                detectedServices: ["Wi-Fi"],
                snapshot: ProxySnapshot(capturedAtMs: 1_760_000_000_000)
            )
        )
        return (vm, tc, ls)
    }

    static func configureLightMain(_ vm: AppViewModel) {
        vm.activeInspectorTab = .nodes
        vm.lastDiagnoseReport = makeDiagnose(latencyMs: 28)
    }

    static func configureDarkMeshHeal(_ vm: AppViewModel) {
        vm.activeInspectorTab = .mesh
        vm.status = StatusSnapshot(
            stateVersion: 18,
            mode: .rule,
            selectedOutbound: "sg-edge-02",
            theme: .dark,
            effectiveTheme: .dark,
            locale: "en",
            activeLocale: "en",
            fakeIp: true,
            sniffing: true,
            killSwitch: true,
            nodeCount: 4,
            activeLeases: 0,
            activeIsolatedProxies: 0,
            mixedListen: "127.0.0.1:54120"
        )
        vm.lastDiagnoseReport = makeDiagnose(latencyMs: 34)
        vm.lastHealReport = HealReport(
            target: "1.1.1.1:443",
            state: .healthyVerified,
            detectedCauses: ["udp_blocked"],
            winningCandidate: "sg-tls-fallback",
            winningTier: .tcpTls,
            winningProtocol: "vless_reality",
            verifiedRttMs: 34,
            verifiedThroughputKbps: 18400,
            verifiedBidirectionalBytes: 4096,
            killSwitchKeptArmed: true,
            attempts: [
                ProbeAttemptRecord(candidate: "direct-target", tier: .direct, protocolLabel: "direct", ok: false, rootCause: "dpi_first_packet_rst", detail: "RST"),
                ProbeAttemptRecord(candidate: "sg-quic", tier: .udpQuic, protocolLabel: "hysteria2", ok: false, rootCause: "udp_blocked", detail: "timeout"),
                ProbeAttemptRecord(candidate: "sg-tls-fallback", tier: .tcpTls, protocolLabel: "vless", ok: true, rootCause: "none", rttMs: 34, verifiedBytes: 4096, detail: "echo verified")
            ]
        )
        vm.meshStatus = makeMeshStatus()
        vm.meshPeers = makeMeshPeers()
        vm.meshSubTab = .liquid
        vm.liquidStatus = makeLiquidStatus()
        vm.liquidTargetInput = "github.com"
        vm.liquidQosClass = .controlTunnel
        vm.lastLiquidDecision = makeLiquidDecision()
        vm.activePairSession = makePairSession()
    }

    static func configureMidnightImportWarning(_ vm: AppViewModel) {
        vm.activeInspectorTab = .nodes
        vm.isImportSheetPresented = true
        vm.importPayloadInput = """
        [Proxy]
        sg-edge = trojan, sg.flx.example, 443, password=demo
        corp-legacy-pptp = pptp, vpn.corp.example, 1723
        [Rule]
        DOMAIN-SUFFIX,anthropic.com,sg-edge
        FINAL,DIRECT
        """
        vm.lastImportResult = NodesImportResult(
            stateVersion: 21,
            format: "surge_shadowrocket",
            imported: 2,
            names: ["sg-edge", "corp-legacy-pptp"],
            rulesImported: 2,
            proxyGroupsImported: 0,
            legacyWarnings: [
                LegacyWeakCryptoWarning(
                    code: "LEGACY_WEAK_CRYPTO",
                    nodeName: "corp-legacy-pptp",
                    protocolName: "pptp",
                    severity: "warning",
                    recommendedUpgrades: ["WireGuard", "VLESS", "Hysteria2"],
                    detail: "PPTP uses MS-CHAPv2/MPPE which is cryptographically broken; migrate to modern authenticated transport."
                )
            ]
        )
    }

    static func configureWarmPaperAiLease(_ vm: AppViewModel) {
        vm.activeInspectorTab = .preferences
        let nowMs: UInt64 = 1_760_000_000_000
        vm.status = StatusSnapshot(
            stateVersion: 27,
            mode: .rule,
            selectedOutbound: "de-frankfurt-01",
            theme: .warmPaper,
            effectiveTheme: .warmPaper,
            locale: "en",
            activeLocale: "en",
            fakeIp: true,
            sniffing: true,
            killSwitch: true,
            nodeCount: 4,
            activeLeases: 1,
            activeIsolatedProxies: 1,
            pendingTx: PendingTransaction(
                txId: "tx-0004",
                snapshotId: "snap-0003",
                actorId: "codex-agent",
                reason: "switch to global for registry fetch",
                deadlineMs: nowMs + 8_000,
                proposedMode: .global,
                proposedOutbound: "jp-tokyo-01"
            ),
            mixedListen: "127.0.0.1:54120"
        )
        vm.isolatedProxies = [
            IsolatedProxyInfo(
                proxyId: "px-01",
                listenAddr: "127.0.0.1:58412",
                outbound: "jp-tokyo-01",
                actorId: "claude-code",
                reason: "package registry fetch",
                expiresAtMs: nowMs + 112_000
            )
        ]
        vm.leases = [
            TempRuleLease(
                leaseId: "ls-01",
                rule: TempRuleLease.RuleInfo(id: "r-1", expr: .string("domain_suffix:npmjs.org"), outbound: "sg-edge-02"),
                actorId: "claude-code",
                reason: "scoped registry route",
                createdAtMs: nowMs - 12_000,
                expiresAtMs: nowMs + 48_000
            )
        ]
        vm.lastDiagnoseReport = makeDiagnose(latencyMs: 42)
    }

    static func configureHighContrastArabicRtl(_ vm: AppViewModel) {
        vm.activeInspectorTab = .mesh
        vm.lastDiagnoseReport = makeDiagnose(latencyMs: 29)
        vm.lastHealReport = HealReport(
            target: "1.1.1.1:443",
            state: .healthyVerified,
            winningCandidate: "jp-tokyo-01",
            winningTier: .tcpTls,
            winningProtocol: "vless",
            verifiedRttMs: 29,
            verifiedBidirectionalBytes: 4096,
            killSwitchKeptArmed: true
        )
        vm.meshStatus = makeMeshStatus()
        vm.meshPeers = makeMeshPeers()
        vm.meshSubTab = .liquid
        vm.liquidStatus = makeLiquidStatus()
        vm.liquidTargetInput = "github.com"
        vm.liquidQosClass = .controlTunnel
        vm.lastLiquidDecision = makeLiquidDecision()
        vm.activePairSession = makePairSession()
    }

    private static func makeLiquidStatus() -> LiquidStatusSnapshot {
        LiquidStatusSnapshot(
            localNodeId: "mac-studio-01",
            shareEgress: .auto,
            pairedNodesCount: 3,
            verifiedEgressCount: 2,
            activeEdgesCount: 4,
            activeRouteCacheCount: 6,
            activePinsCount: 1,
            hysteresisHolds: 3,
            routeSwitches: 1,
            endStateTruth: .verified
        )
    }

    private static func makeLiquidDecision() -> LiquidRouteDecision {
        LiquidRouteDecision(
            target: "github.com",
            qosClass: .controlTunnel,
            selectedKind: .peerSingleHopEgress,
            hops: ["mac-studio-01", "sg-edge-peer"],
            estimatedRttMs: 28,
            estimatedJitterMs: 3,
            estimatedThroughputKbps: 85_000,
            endStateTruth: .verified,
            reasonCode: "best_verified_peer_egress"
        )
    }

    private static func makePairSession() -> PairCreateResult {
        PairCreateResult(
            stateVersion: 18,
            uri: "flx://pair?relay=https%3A%2F%2Frelay.flx.example&token=ZGVtb19vbmVfdGltZV9wYWlyX3Rva2VuXzMyYnl0ZXM&pub=0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef&exp=1760000300",
            relayUrl: "https://relay.flx.example",
            pubkeyHex: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
            pubkeyFingerprint: "fp:0123456789abcdef",
            tokenFingerprintSha256: "9b4f21c8e7a03d55612a9c4e7f8810bc2d3e4f5a6b7c8d9e0f1a2b3c4d5e6f70",
            routingTag: "a1b2c3d4e5f60718",
            expiresAt: 1_760_000_240,
            ttlSecs: 300,
            zeroAuditPlaintext: true,
            authDomainSeparated: true
        )
    }

    private static func makeDiagnose(latencyMs: UInt64) -> DiagnoseReport {
        DiagnoseReport(
            url: "https://api.anthropic.com",
            host: "api.anthropic.com",
            port: 443,
            fakeIp: "198.18.0.42",
            matchedRule: "domain_suffix:anthropic.com",
            selectedOutbound: "jp-tokyo-01",
            outboundProtocol: "vless",
            outcome: "ok",
            probeOk: true,
            latencyMs: latencyMs,
            steps: [],
            advice: LocalizedTriplet(key: "status.connected", params: [:], localized: "Connected"),
            diagnostic: nil
        )
    }

    private static func makeMeshStatus() -> MeshStatusSnapshot {
        MeshStatusSnapshot(
            networkName: "studio",
            magicDnsSuffix: "studio.flx.mesh",
            localNodeId: "flx://peer/7e3a9c1b4d82f0e6",
            localPubkeyFingerprint: "fp:7e3a9c1b4d82f0e6",
            localVirtualIp: "100.64.18.42",
            overallTruth: .directVerified,
            activeInterface: "en0",
            suppressedLinkFlickers: 2,
            peerCount: 2,
            exposedPorts: [
                PortExposureRule(port: 17322, allowedPeers: ["mac-studio-home"], requirePeerSignature: true, label: "mgo-sync")
            ],
            subnetRoutes: [
                SubnetRoute(cidr: "192.168.10.0/24", gatewayPeerId: "mac-studio-home", metric: 10, verified: true)
            ],
            exitNode: nil
        )
    }

    private static func makeMeshPeers() -> [MeshPeerRecord] {
        [
            MeshPeerRecord(
                identity: PublicPeerIdentity(
                    nodeId: "flx://peer/a1b2c3d4e5f60718",
                    pubkeyHex: "a1b2c3d4e5f60718",
                    pubkeyFingerprint: "fp:a1b2c3d4e5f60718",
                    hostname: "mac-studio-home",
                    virtualIp: "100.64.18.11"
                ),
                endpoints: ["203.0.113.10:51820"],
                linkTruth: .directVerified,
                lastRttMs: 12,
                advertisedSubnets: ["192.168.10.0/24"]
            ),
            MeshPeerRecord(
                identity: PublicPeerIdentity(
                    nodeId: "flx://peer/9f8e7d6c5b4a3210",
                    pubkeyHex: "9f8e7d6c5b4a3210",
                    pubkeyFingerprint: "fp:9f8e7d6c5b4a3210",
                    hostname: "linux-build-box",
                    virtualIp: "100.64.18.27"
                ),
                endpoints: ["198.51.100.22:443"],
                linkTruth: .relayedVerified,
                lastRttMs: 41,
                advertisedSubnets: []
            )
        ]
    }
}

struct StaticNoopTransport: FlxRpcTransport {
    func call(method: String, params: JSONValue, locale: String?) async -> ResponseEnvelope {
        ResponseEnvelope(
            ok: true,
            code: .ok,
            stepId: method,
            retryable: false,
            facts: .object([:]),
            activeLocale: locale ?? "en",
            direction: .ltr,
            messageKey: "status.connected",
            params: [:],
            message: "OK",
            nextAction: nil,
            diagnostic: nil
        )
    }
}
