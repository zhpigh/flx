// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import Foundation

#if FLX_INCLUDE_EVIDENCE

/// Deterministic realistic fixtures for offline 2x Retina native macOS screenshot rendering (Wave 10D).
@MainActor
enum EvidenceFixtures {
    static func makeBaseViewModel(
        theme: ThemePreference,
        locale: String = "zh-Hans",
        systemAppearance: EffectiveAppearance? = nil
    ) -> (AppViewModel, ThemeController, GlobalLocaleStore) {
        let suite = "dev.flx.evidence.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defaults.removePersistentDomain(forName: suite)

        let resolvedSys = systemAppearance ?? (theme == .dark ? .dark : .light)
        let tc = ThemeController(defaults: defaults, systemAppearance: resolvedSys)
        tc.setPreference(theme)
        let ls = GlobalLocaleStore(defaults: defaults, preferredLanguages: [locale])
        ls.setPreference(locale)

        let fixedNow = Date(timeIntervalSince1970: 1_760_000_000)
        let vm = AppViewModel(
            transport: StaticNoopTransport(),
            themeController: tc,
            localeStore: ls,
            nowProvider: { fixedNow },
            nodeOverrideDefaults: defaults
        )
        vm.connectionPhase = .connected
        vm.isSysProxyEnabled = true
        vm.trafficStats = TrafficStats(
            stateVersion: 14,
            upBps: 24 * 1024,
            downBps: 1_887_437,
            totalUpBytes: 18 * 1024 * 1024,
            totalDownBytes: 420 * 1024 * 1024,
            activeConnections: 12
        )
        vm.trafficHistory = [
            420_000, 510_000, 480_000, 760_000, 1_120_000, 980_000,
            1_480_000, 1_360_000, 1_940_000, 1_720_000, 2_080_000, 1_890_000
        ]
        vm.recentConnections = sampleConnections(outbound: "香港 01 · 专线")
        vm.nodes = sampleNodes()
        vm.subscriptions = sampleSubscriptions()
        vm.servicePacks = ServicePackSummary.builtinFallbacks
        vm.regionGroups = sampleRegionGroups()
        vm.userRules = sampleUserRules()
        vm.latencyByNode = [
            "香港 01 · 专线": 28,
            "新加坡 02 · 极速": 52,
            "日本 东京 01": 74,
            "台湾 台北 01": 146,
            "美国 硅谷 01": 188,
            "德国 法兰克福": 342
        ]
        vm.latencyFailedNodes = ["英国 伦敦 02"]
        vm.status = StatusSnapshot(
            stateVersion: 14,
            mode: .rule,
            selectedOutbound: "auto:fastest",
            theme: theme,
            effectiveTheme: tc.resolvedTheme,
            locale: locale,
            activeLocale: ls.activeLocale,
            fakeIp: true,
            sniffing: true,
            killSwitch: true,
            nodeCount: vm.nodes.count,
            activeLeases: 0,
            activeIsolatedProxies: 0,
            mixedListen: "127.0.0.1:7890",
            sysproxyEnabled: true,
            lastRttMs: 28
        )
        vm.nodePolicies = sampleNodePolicies()
        return (vm, tc, ls)
    }

    static func configureHome(_ vm: AppViewModel) {
        vm.activePage = .home
        vm.meshPeers = samplePeers()
    }

    static func configureLightConnect(_ vm: AppViewModel) {
        vm.activePage = .connect
    }

    static func configureDarkConnect(_ vm: AppViewModel) {
        vm.activePage = .connect
        vm.status = StatusSnapshot(
            stateVersion: 15,
            mode: .global,
            selectedOutbound: "新加坡 02 · 极速",
            theme: .dark,
            effectiveTheme: .dark,
            locale: "zh-Hans",
            activeLocale: "zh-Hans",
            fakeIp: true,
            sniffing: true,
            killSwitch: true,
            nodeCount: vm.nodes.count,
            activeLeases: 0,
            activeIsolatedProxies: 0,
            mixedListen: "127.0.0.1:7890",
            sysproxyEnabled: true,
            lastRttMs: 52
        )
        vm.trafficStats = TrafficStats(
            stateVersion: 15,
            upBps: 18 * 1024,
            downBps: 2_621_440,
            totalUpBytes: 22 * 1024 * 1024,
            totalDownBytes: 640 * 1024 * 1024,
            activeConnections: 16
        )
        vm.trafficHistory = [
            540_000, 720_000, 680_000, 1_180_000, 1_640_000, 1_490_000,
            2_120_000, 1_960_000, 2_760_000, 2_420_000, 2_840_000, 2_620_000
        ]
        vm.recentConnections = sampleConnections(outbound: "新加坡 02 · 极速")
        vm.preferredConnectInspectorTab = "connections"
        vm.inspectedNodeName = "新加坡 02 · 极速"
        vm.nodeOverridePolicies = [
            "新加坡 02 · 极速": .forceGlobal,
            "美国 硅谷 01": .ruleOnly
        ]
        vm.nodePolicies = sampleNodePolicies()
        vm.isModeOverriddenByNode = true
    }

    static func configureRulesPage(_ vm: AppViewModel) {
        vm.activePage = .rules
        vm.lastRuleTestResult = RulesTestResult(
            stateVersion: 15,
            inputTarget: "https://api.openai.com:443/v1/responses",
            canonicalHost: "api.openai.com",
            port: 443,
            path: "/v1/responses",
            app: "Cursor",
            mode: "rule",
            matchedLayer: .userRule,
            matchedRuleId: "rule-openai-api",
            matchedRule: "rule-openai-api",
            matchedSource: "user_rule:api_endpoint",
            targetPolicy: "auto:US",
            resolvedOutbound: "美国 硅谷 01",
            failClosed: false,
            failClosedReason: nil,
            fallbackCandidates: ["美国 硅谷 01"]
        )
    }

    static func configureAddRuleModal(_ vm: AppViewModel) {
        configureRulesPage(vm)
        vm.isAddRuleSheetPresented = true
    }

    static func configureLogsPage(_ vm: AppViewModel) {
        vm.activePage = .logs
        let baseMs: UInt64 = 1_760_000_000_000
        let ls = vm.localeStore
        vm.runtimeLogEvents = [
            RuntimeLogEntry(
                id: "rt-1",
                timestampMs: baseMs - 4_000,
                category: .connection,
                source: .connection,
                summary: ls.ui("logs.ev_latency_tested", params: ["ok": "6", "total": "7"]),
                detail: "min 28 ms"
            ),
            RuntimeLogEntry(
                id: "rt-2",
                timestampMs: baseMs - 18_000,
                category: .rule,
                source: .rule,
                summary: ls.ui("logs.ev_rule_tested", params: ["host": "gemini.google.com", "target": "美国 硅谷 01"]),
                detail: "rule-gemini"
            ),
            RuntimeLogEntry(
                id: "rt-3",
                timestampMs: baseMs - 42_000,
                category: .connection,
                source: .system,
                summary: ls.ui("logs.ev_sub_refreshed", params: ["group": "亚洲专线", "count": "7"]),
                detail: "sub.asia.flx.example"
            ),
            RuntimeLogEntry(
                id: "rt-4",
                timestampMs: baseMs - 75_000,
                category: .warning,
                source: .system,
                summary: ls.ui("logs.ev_node_timeout", params: ["node": "英国 伦敦 02"]),
                detail: "2500 ms"
            ),
            RuntimeLogEntry(
                id: "rt-5",
                timestampMs: baseMs - 110_000,
                category: .connection,
                source: .system,
                summary: ls.ui("recover.done_with_count", params: ["count": "4"]),
                detail: ls.ui("logs.ev_recover_wake")
            )
        ]
        configureAiGovernanceAudit(vm)
    }

    private static func configureAiGovernanceAudit(_ vm: AppViewModel) {
        let auditJson = """
        [
          {"seq":12,"state_version":12,"timestamp_ms":1759999400000,"stage":"committed","code":"OK","elapsed_ms":4,"actor_id":"macos","reason":"切换默认出口节点至 香港 01 · 专线","message_key":"ok","params":{}},
          {"seq":13,"state_version":13,"timestamp_ms":1759999700000,"stage":"expired","code":"OK","elapsed_ms":3,"actor_id":"mcp-agent","reason":"临时加速拉取文档依赖（已自动到期释放）","message_key":"ok","params":{}},
          {"seq":14,"state_version":14,"timestamp_ms":1759999900000,"stage":"committed","code":"OK","elapsed_ms":6,"actor_id":"macos","reason":"开启本机系统代理（规则模式自动分流）","message_key":"ok","params":{}}
        ]
        """
        if let data = auditJson.data(using: .utf8),
           let decoded = try? JSONDecoder().decode([AuditEntry].self, from: data) {
            vm.auditEntries = decoded
        }
    }

    static func configureAiGovernance(_ vm: AppViewModel) {
        vm.activePage = .ai
        vm.leases = []
        vm.isolatedProxies = []
        configureAiGovernanceAudit(vm)
    }

    static func configureDevicesAndPairModal(_ vm: AppViewModel) {
        vm.activePage = .devices
        vm.liquidStatus = LiquidStatusSnapshot(
            localNodeId: "macbook-pro",
            shareEgress: .auto,
            pairedNodesCount: 2,
            verifiedEgressCount: 2,
            activeEdgesCount: 2,
            activeRouteCacheCount: 4,
            activePinsCount: 0,
            hysteresisHolds: 0,
            routeSwitches: 0,
            endStateTruth: .verified
        )
        vm.meshPeers = samplePeers()
        vm.isPairSheetPresented = true
        vm.activePairSession = PairCreateResult(
            stateVersion: 18,
            uri: "flx://pair?v=2&relay=https%3A%2F%2Frelay.flx.example&token=ZGVtb19wZXJtYW5lbnRfcGFpcl90b2tlbl8zMmJ5dGVz&pub=0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
            relayUrl: "https://relay.flx.example",
            pubkeyHex: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
            pubkeyFingerprint: "fp:0123456789abcdef",
            tokenFingerprintSha256: "9b4f21c8e7a03d55612a9c4e7f8810bc2d3e4f5a6b7c8d9e0f1a2b3c4d5e6f70",
            routingTag: "a1b2c3d4e5f60718",
            expiresAt: 0,
            ttlSecs: 0,
            zeroAuditPlaintext: true,
            authDomainSeparated: true,
            pairLink: "flx://pair?v=2&relay=https%3A%2F%2Frelay.flx.example&token=ZGVtb19wZXJtYW5lbnRfcGFpcl90b2tlbl8zMmJ5dGVz&pub=0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
            qrPayload: "flx://pair?v=2&relay=https%3A%2F%2Frelay.flx.example&token=ZGVtb19wZXJtYW5lbnRfcGFpcl90b2tlbl8zMmJ5dGVz&pub=0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
            shortCode: "FLX-A1B2-C3D4",
            pairEpoch: 1,
            neverExpires: true
        )
    }

    static func configureSettings(_ vm: AppViewModel) {
        vm.activePage = .settings
        vm.advancedExpanded = false
        vm.localeStore.setPreference("system")
    }

    static func configureAddNodeModal(_ vm: AppViewModel) {
        vm.activePage = .connect
        vm.isAddSheetPresented = true
    }

    static func configureSubManagerModal(_ vm: AppViewModel) {
        vm.activePage = .connect
        vm.isSubManagerSheetPresented = true
    }

    private static func sampleSubscriptions() -> [SubscriptionMetaView] {
        [
            SubscriptionMetaView(
                group: "亚洲专线",
                urlHost: "sub.asia.flx.example",
                nodeCount: 4,
                uploadBytes: 6 * 1024 * 1024 * 1024,
                downloadBytes: 36 * 1024 * 1024 * 1024,
                totalBytes: 200 * 1024 * 1024 * 1024,
                expireUnixSecs: 1_799_884_800
            ),
            SubscriptionMetaView(
                group: "欧美节点",
                urlHost: "sub.eu.flx.example",
                nodeCount: 3,
                uploadBytes: 2 * 1024 * 1024 * 1024,
                downloadBytes: 18 * 1024 * 1024 * 1024,
                totalBytes: 100 * 1024 * 1024 * 1024,
                expireUnixSecs: 1_804_032_000
            )
        ]
    }

    private static func samplePeers() -> [MeshPeerRecord] {
        [
            MeshPeerRecord(identity: PublicPeerIdentity(nodeId: "peer-1", pubkeyHex: "a1b2c3d4", pubkeyFingerprint: "fp:a1b2c3d4", hostname: "Mac Studio 客厅", virtualIp: "100.64.18.11"), endpoints: [], linkTruth: .directVerified, lastRttMs: 12),
            MeshPeerRecord(identity: PublicPeerIdentity(nodeId: "peer-2", pubkeyHex: "9f8e7d6c", pubkeyFingerprint: "fp:9f8e7d6c", hostname: "iPhone 16 Pro", virtualIp: "100.64.18.27"), endpoints: [], linkTruth: .relayedVerified, lastRttMs: 28)
        ]
    }

    private static func sampleConnections(outbound: String) -> [TrafficConnectionRecord] {
        [
            TrafficConnectionRecord(id: "conn-1", target: "api.github.com:443", protocolName: "tcp", outbound: outbound, ruleMatch: "RULE", upBytes: 184 * 1024, downBytes: 4_820 * 1024, active: true, startedAtMs: 1_759_999_900_000),
            TrafficConnectionRecord(id: "conn-2", target: "generativelanguage.googleapis.com:443", protocolName: "tcp", outbound: outbound, ruleMatch: "RULE", upBytes: 62 * 1024, downBytes: 1_940 * 1024, active: true, startedAtMs: 1_759_999_940_000),
            TrafficConnectionRecord(id: "conn-3", target: "cdn.jsdelivr.net:443", protocolName: "tcp", outbound: "direct", ruleMatch: "DIRECT", upBytes: 12 * 1024, downBytes: 860 * 1024, active: true, startedAtMs: 1_759_999_960_000),
            TrafficConnectionRecord(id: "conn-4", target: "crates.io:443", protocolName: "tcp", outbound: outbound, ruleMatch: "RULE", upBytes: 34 * 1024, downBytes: 1_210 * 1024, active: true, startedAtMs: 1_759_999_972_000),
            TrafficConnectionRecord(id: "conn-5", target: "dns.alidns.com:443", protocolName: "tcp", outbound: "direct", ruleMatch: "DIRECT", upBytes: 8 * 1024, downBytes: 124 * 1024, active: true, startedAtMs: 1_759_999_985_000)
        ]
    }

    private static func sampleNodes() -> [OutboundNode] {
        [
            OutboundNode(name: "香港 01 · 专线", protocolName: "vless", server: "hk-01.edge.internal", port: 443, group: "亚洲专线", lastRttMs: 28),
            OutboundNode(name: "新加坡 02 · 极速", protocolName: "hysteria2", server: "sg-02.edge.internal", port: 443, group: "亚洲专线", lastRttMs: 52),
            OutboundNode(name: "日本 东京 01", protocolName: "anytls", server: "jp-01.edge.internal", port: 443, group: "亚洲专线", lastRttMs: 74),
            OutboundNode(name: "台湾 台北 01", protocolName: "trojan", server: "tw-01.edge.internal", port: 8388, group: "亚洲专线", lastRttMs: 146),
            OutboundNode(name: "Traffic Reset: 29 Days Left", protocolName: "vless", server: "127.0.0.53", port: 443, group: "亚洲专线", isInfoNode: true),
            OutboundNode(name: "美国 硅谷 01", protocolName: "vless", server: "us-01.edge.internal", port: 443, group: "欧美节点", lastRttMs: 188),
            OutboundNode(name: "德国 法兰克福", protocolName: "wireguard", server: "de-01.edge.internal", port: 51820, group: "欧美节点", lastRttMs: 342),
            OutboundNode(name: "英国 伦敦 02", protocolName: "hysteria2", server: "uk-02.edge.internal", port: 443, group: "欧美节点"),
            OutboundNode(name: "日本 自建 01", protocolName: "vless", server: "jp-diy.edge.internal", port: 443, lastRttMs: 66),
            OutboundNode(name: "direct", protocolName: "direct", server: "", port: 0)
        ]
    }

    private static func sampleUserRules() -> [UserRuleView] {
        [
            UserRuleView(id: "rule-openai-api", enabled: true, conditionType: "api_endpoint", conditionValue: "api.openai.com:443/v1", host: "api.openai.com", port: 443, pathPrefix: "/v1", outbound: "auto:US"),
            UserRuleView(id: "rule-cursor-gh", enabled: true, conditionType: "process_and_target", conditionValue: "Cursor -> github.com", process: "Cursor", targetHost: "github.com", outbound: "auto:JP"),
            UserRuleView(id: "rule-gemini", enabled: true, conditionType: "service_pack", conditionValue: "gemini", outbound: "auto:US"),
            UserRuleView(id: "rule-cursor", enabled: true, conditionType: "app_process", conditionValue: "Cursor", includeChildren: true, outbound: "auto:US", note: "Cursor"),
            UserRuleView(id: "rule-china", enabled: true, conditionType: "service_pack", conditionValue: "china_direct", outbound: "direct")
        ]
    }

    private static func sampleNodePolicies() -> [String: NodePolicyView] {
        [
            "新加坡 02 · 极速": NodePolicyView(
                nodeName: "新加坡 02 · 极速",
                modeOverride: .forceGlobal,
                allowOnly: [
                    UserRuleConditionView(conditionType: "api_endpoint", value: "api.openai.com/v1", host: "api.openai.com", pathPrefix: "/v1"),
                    UserRuleConditionView(conditionType: "app_process", value: "Cursor", includeChildren: true)
                ],
                directBypass: [
                    UserRuleConditionView(conditionType: "domain_suffix", value: "internal.company.cn")
                ]
            ),
            "美国 硅谷 01": NodePolicyView(nodeName: "美国 硅谷 01", modeOverride: .ruleOnly)
        ]
    }

    private static func sampleRegionGroups() -> [RegionGroupSummary] {
        [
            RegionGroupSummary(target: "auto:fastest", region: "fastest", nodeCount: 7, reachableCount: 6, fastestNode: "香港 01 · 专线", fastestRttMs: 28, candidates: ["香港 01 · 专线"]),
            RegionGroupSummary(target: "auto:HK", region: "HK", nodeCount: 1, reachableCount: 1, fastestNode: "香港 01 · 专线", fastestRttMs: 28, candidates: ["香港 01 · 专线"]),
            RegionGroupSummary(target: "auto:SG", region: "SG", nodeCount: 1, reachableCount: 1, fastestNode: "新加坡 02 · 极速", fastestRttMs: 52, candidates: ["新加坡 02 · 极速"]),
            RegionGroupSummary(target: "auto:JP", region: "JP", nodeCount: 1, reachableCount: 1, fastestNode: "日本 东京 01", fastestRttMs: 74, candidates: ["日本 东京 01"]),
            RegionGroupSummary(target: "auto:US", region: "US", nodeCount: 1, reachableCount: 1, fastestNode: "美国 硅谷 01", fastestRttMs: 188, candidates: ["美国 硅谷 01"])
        ]
    }
}
#endif

struct StaticNoopTransport: FlxRpcTransport {
    func call(method: String, params: JSONValue, locale: String?) async -> ResponseEnvelope {
        ResponseEnvelope(
            ok: true,
            code: .ok,
            stepId: method,
            retryable: false,
            facts: .object([:]),
            activeLocale: locale ?? "zh-Hans",
            direction: .ltr,
            messageKey: "status.connected",
            params: [:],
            message: "OK",
            nextAction: nil,
            diagnostic: nil
        )
    }
}
