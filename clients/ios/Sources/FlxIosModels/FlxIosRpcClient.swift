// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wire-compatible JSON-RPC 2.0 request builder for iOS App <-> `PacketTunnelProvider`
/// (`handleAppMessage` -> `flx_engine_handle_rpc`), strictly matching `contracts/rpc-contract-vectors.json`.
public enum FlxIosRpcBuilder {
    public static func requestJson(
        id: Int = 1,
        method: String,
        params: [String: Any] = [:],
        locale: String? = nil
    ) -> String {
        var obj: [String: Any] = [
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params
        ]
        if let locale, !locale.isEmpty {
            obj["locale"] = locale
        }
        guard let data = try? JSONSerialization.data(withJSONObject: obj, options: [.sortedKeys]),
              let text = String(data: data, encoding: .utf8) else {
            return "{}"
        }
        return text
    }

    public static func setMode(_ mode: FlxRoutingMode, locale: String? = nil) -> String {
        let normalized = FlxRoutingMode.normalizeForeground(mode.rawValue)
        return requestJson(
            method: "mode.set",
            params: humanParams(["mode": normalized.rawValue]),
            locale: locale
        )
    }

    public static func selectAutoFastest(locale: String? = nil) -> String {
        requestJson(
            method: "node.select",
            params: humanParams(["outbound": FlxNodePipeline.autoFastestOutbound]),
            locale: locale
        )
    }

    public static func listRules(locale: String? = nil) -> String {
        requestJson(method: "rules.list", params: [:], locale: locale)
    }

    public static func upsertRule(_ rule: FlxUserRule, locale: String? = nil) -> String {
        requestJson(
            method: "rules.set",
            params: humanParams([
                "action": "upsert",
                "id": rule.id,
                "condition": rule.condition.toWireDict(),
                "outbound": rule.outbound
            ]),
            locale: locale
        )
    }

    public static func setNodePolicy(_ policy: FlxNodePolicy, locale: String? = nil) -> String {
        requestJson(
            method: "rules.set",
            params: humanParams([
                "action": "set_node_policy",
                "node_name": policy.nodeName,
                "node_policy": [
                    "mode_override": policy.modeOverride.rawValue,
                    "allow_only": policy.allowOnly.map { $0.toWireDict() },
                    "direct_bypass": policy.directBypass.map { $0.toWireDict() }
                ]
            ]),
            locale: locale
        )
    }

    public static func testRule(target: String, app: String? = nil, locale: String? = nil) -> String {
        var params: [String: Any] = ["target": target]
        if let app, !app.isEmpty { params["app"] = app }
        return requestJson(method: "rules.test", params: params, locale: locale)
    }

    public static func createPermanentPair(customRelayUrl: String? = nil, locale: String? = nil) -> String {
        var p: [String: Any] = [
            "ttl_secs": 0,
            "permanent": true,
            "require_first_approval": true
        ]
        if let relay = customRelayUrl?.trimmingCharacters(in: .whitespacesAndNewlines), !relay.isEmpty {
            p["relay_url"] = relay
        }
        return requestJson(method: "pair.create", params: humanParams(p), locale: locale)
    }

    public static func regeneratePair(locale: String? = nil) -> String {
        requestJson(
            method: "pair.regenerate",
            params: humanParams(["ttl_secs": 0, "permanent": true]),
            locale: locale
        )
    }

    public static func disconnectPeerKeepRecord(peerId: String, locale: String? = nil) -> String {
        requestJson(
            method: "mesh.disconnect",
            params: humanParams(["peer_id": peerId, "keep_record": true]),
            locale: locale
        )
    }

    public static func reconnectPeer(peerId: String, locale: String? = nil) -> String {
        requestJson(
            method: "mesh.reconnect",
            params: humanParams(["peer_id": peerId]),
            locale: locale
        )
    }

    public static func forgetPeer(peerId: String, locale: String? = nil) -> String {
        requestJson(
            method: "mesh.forget",
            params: humanParams(["peer_id": peerId]),
            locale: locale
        )
    }

    public static func decideSubscriptionShare(
        requestId: String,
        decision: FlxSubscriptionShareDecision,
        locale: String? = nil
    ) -> String {
        requestJson(
            method: "sub.share.decide",
            params: humanParams([
                "request_id": requestId,
                "decision": decision.rawValue,
                "summary_only_default": true
            ]),
            locale: locale
        )
    }

    public static func runLocalNetworkRetest(locale: String? = nil) -> String {
        requestJson(
            method: "heal.run",
            params: humanParams([
                "target": "127.0.0.1:443",
                "timeout_ms": 1200,
                "min_throughput_kbps": 1,
                "client_plane": "user"
            ]),
            locale: locale
        )
    }

    private static func humanParams(_ extra: [String: Any]) -> [String: Any] {
        var base: [String: Any] = [
            "actor_kind": "human",
            "actor_id": "ios-app",
            "trust": "trusted_user"
        ]
        for (k, v) in extra { base[k] = v }
        return base
    }
}

/// Observable state store shared across iOS Home, Nodes, Rules, and Mesh screens.
public final class FlxIosViewModel: ObservableObject {
    @Published public var connected: Bool = false
    @Published public var mode: FlxRoutingMode = .rule
    @Published public var selectedOutbound: String = FlxNodePipeline.autoFastestOutbound
    @Published public var nodes: [FlxOutboundNode]
    @Published public var nodePolicies: [String: FlxNodePolicy]
    @Published public var rules: [FlxUserRule]
    @Published public var sortMode: FlxNodeSortMode = .default
    @Published public var filterScope: FlxNodeFilterScope = .all
    @Published public var filterValue: String = ""
    @Published public var searchQuery: String = ""
    @Published public var lastRuleTest: FlxRuleTestOutcome?
    @Published public var pairSession: FlxPermanentPairSession
    @Published public var peers: [FlxMeshPeer]
    @Published public var subscriptionSummaries: [FlxSubscriptionSummary]
    @Published public var pendingShareRequests: [FlxSubShareRequest]
    @Published public var localNetworkGuide: FlxIosLocalNetworkGuide = .standard
    @Published public var activeAiLeases: Int = 0
    @Published public var lastRetestPassed: Bool?

    public init() {
        self.nodes = [
            FlxOutboundNode(name: "JP-Tokyo-01", server: "203.0.113.10", port: 443, proto: "VLESS", regionIso: "JP", lastRttMs: 36),
            FlxOutboundNode(name: "SG-Marina-01", server: "203.0.113.11", port: 443, proto: "Hysteria2", regionIso: "SG", lastRttMs: 28),
            FlxOutboundNode(name: "US-West-01", server: "203.0.113.12", port: 443, proto: "VLESS", regionIso: "US", lastRttMs: 118)
        ]
        self.nodePolicies = [:]
        self.rules = [
            FlxUserRule(
                id: "rule-gemini",
                condition: FlxRuleCondition(type: .servicePack, value: "gemini"),
                outbound: "auto:US"
            )
        ]
        self.pairSession = FlxPermanentPairSession(
            uri: "flx://pair?tag=A4F9C2E1&permanent=1",
            routingTag: "A4F9C2E1",
            pubkeyFingerprint: "sha256:8f31c9e0"
        )
        self.peers = [
            FlxMeshPeer(
                id: "peer-macbook",
                displayName: "MacBook Pro",
                virtualIp: "100.64.0.2",
                medium: "lan_direct",
                rttMs: 2,
                lifecycleState: .connected,
                ownership: .mine
            )
        ]
        self.subscriptionSummaries = [
            FlxSubscriptionSummary(group: "Primary", nodeCount: 3, regionTags: ["JP", "SG", "US"])
        ]
        self.pendingShareRequests = []
    }

    public var isAutoSelectActive: Bool {
        selectedOutbound.lowercased() == FlxNodePipeline.autoFastestOutbound
    }

    public var fastestEligibleNode: FlxOutboundNode? {
        FlxNodePipeline.resolveAutoFastest(nodes: nodes, policies: nodePolicies)
    }

    public var visibleNodes: [FlxOutboundNode] {
        FlxNodePipeline.filterAndSort(
            nodes: nodes,
            filterScope: filterScope,
            filterValue: filterValue.isEmpty ? nil : filterValue,
            searchQuery: searchQuery,
            sortMode: sortMode
        )
    }

    public func switchMode(_ next: FlxRoutingMode) {
        mode = FlxRoutingMode.normalizeForeground(next.rawValue)
    }

    public func selectAutoFastest() {
        selectedOutbound = FlxNodePipeline.autoFastestOutbound
    }

    public func removeNode(name: String) {
        nodes.removeAll { $0.name == name }
        if selectedOutbound == name {
            selectedOutbound = FlxNodePipeline.autoFastestOutbound
        }
    }

    public func regeneratePermanentPairCode(newTag: String = "B7D2E9F4") {
        pairSession = FlxPermanentPairSession(
            uri: "flx://pair?tag=\(newTag)&permanent=1",
            routingTag: newTag,
            pubkeyFingerprint: pairSession.pubkeyFingerprint,
            ttlSecs: 0,
            permanent: true,
            relayAutoSelected: true,
            showAdvancedRelay: pairSession.showAdvancedRelay
        )
    }

    public func disconnectPeerKeepingRecord(peerId: String) {
        guard let idx = peers.firstIndex(where: { $0.id == peerId }) else { return }
        peers[idx].lifecycleState = .disconnected
        peers[idx].rttMs = nil
    }

    public func reconnectPeer(peerId: String) {
        guard let idx = peers.firstIndex(where: { $0.id == peerId }) else { return }
        peers[idx].lifecycleState = .connected
        peers[idx].rttMs = 12
    }

    public func forgetPeer(peerId: String) {
        peers.removeAll { $0.id == peerId }
    }

    public func approveFirstTimePeer(peerId: String, approve: Bool) {
        if approve {
            reconnectPeer(peerId: peerId)
        } else {
            forgetPeer(peerId: peerId)
        }
    }

    public func resolveShareRequest(requestId: String, decision: FlxSubscriptionShareDecision) -> String {
        pendingShareRequests.removeAll { $0.id == requestId }
        return FlxIosRpcBuilder.decideSubscriptionShare(requestId: requestId, decision: decision)
    }

    public func evaluateRuleLocally(target: String, app: String? = nil) -> FlxRuleTestOutcome {
        let host = target.lowercased()
            .replacingOccurrences(of: "https://", with: "")
            .replacingOccurrences(of: "http://", with: "")
            .split(separator: "/").first.map(String.init) ?? target.lowercased()
        if host == "localhost" || host == "127.0.0.1" {
            let out = FlxRuleTestOutcome(inputTarget: target, canonicalHost: host, matchedLayer: .antiSelfLockout, matchedRuleId: nil, resolvedOutbound: "direct")
            lastRuleTest = out
            return out
        }
        if let activeName = isAutoSelectActive ? fastestEligibleNode?.name : selectedOutbound,
           let pol = nodePolicies[activeName] {
            if pol.directBypass.contains(where: { host.hasSuffix($0.value.lowercased()) }) {
                let out = FlxRuleTestOutcome(inputTarget: target, canonicalHost: host, matchedLayer: .nodePolicy, matchedRuleId: "direct_bypass", resolvedOutbound: "direct")
                lastRuleTest = out
                return out
            }
            if !pol.allowOnly.isEmpty {
                let allowed = pol.allowOnly.contains { host.hasSuffix(($0.host ?? $0.value).lowercased()) }
                let out = FlxRuleTestOutcome(inputTarget: target, canonicalHost: host, matchedLayer: .nodePolicy, matchedRuleId: "allow_only", resolvedOutbound: allowed ? activeName : "direct")
                lastRuleTest = out
                return out
            }
        }
        for rule in rules where rule.enabled {
            let matched: Bool
            switch rule.condition.type {
            case .servicePack:
                matched = rule.condition.value == "gemini" && host.contains("gemini.google.com")
            case .domainSuffix:
                matched = host == rule.condition.value.lowercased() || host.hasSuffix("." + rule.condition.value.lowercased())
            case .apiEndpoint:
                matched = host == (rule.condition.host ?? rule.condition.value).lowercased()
            case .processAndTarget:
                matched = (app?.lowercased() == rule.condition.process?.lowercased())
                    && host.hasSuffix((rule.condition.targetHost ?? "").lowercased())
            case .appProcess:
                matched = app?.lowercased() == rule.condition.value.lowercased()
            case .ipCidr:
                matched = host == rule.condition.value.split(separator: "/").first.map(String.init)
            }
            if matched {
                let out = FlxRuleTestOutcome(inputTarget: target, canonicalHost: host, matchedLayer: .userRule, matchedRuleId: rule.id, resolvedOutbound: rule.outbound)
                lastRuleTest = out
                return out
            }
        }
        let out = FlxRuleTestOutcome(inputTarget: target, canonicalHost: host, matchedLayer: .globalDefault, matchedRuleId: nil, resolvedOutbound: selectedOutbound)
        lastRuleTest = out
        return out
    }
}
