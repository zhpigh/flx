// SPDX-License-Identifier: Apache-2.0

import Foundation

public struct FlxIosSubscriptionItem: Equatable, Identifiable, Sendable {
    public let id: String
    public var name: String
    public var url: String
    public var nodeNames: [String]
    public var fetchVia: FlxSubFetchVia
    public var userAgent: FlxSubUserAgent
    public var usedGb: Double
    public var totalGb: Double
    public var expiresDays: Int
    public var syncError: String?
    public var expanded: Bool

    public init(
        id: String, name: String, url: String, nodeNames: [String] = [],
        fetchVia: FlxSubFetchVia = .auto, userAgent: FlxSubUserAgent = .flx,
        usedGb: Double = 0, totalGb: Double = 100, expiresDays: Int = 30,
        syncError: String? = nil, expanded: Bool = true
    ) {
        self.id = id; self.name = name; self.url = url; self.nodeNames = nodeNames
        self.fetchVia = fetchVia; self.userAgent = userAgent; self.usedGb = usedGb
        self.totalGb = totalGb; self.expiresDays = expiresDays; self.syncError = syncError; self.expanded = expanded
    }
}

public struct FlxIosRuleEntry: Equatable, Identifiable, Sendable {
    public let id: String
    public var name: String
    public var addresses: [String]
    public var apps: [String]
    public var action: String // proxy | direct | reject
    public var exitTarget: String
    public var strategy: FlxNodeStrategy
    public var enabled: Bool

    public init(
        id: String, name: String, addresses: [String], apps: [String] = [],
        action: String = "proxy", exitTarget: String = "auto:fastest",
        strategy: FlxNodeStrategy = .fastest, enabled: Bool = true
    ) {
        self.id = id; self.name = name; self.addresses = addresses; self.apps = apps
        self.action = action; self.exitTarget = exitTarget; self.strategy = strategy; self.enabled = enabled
    }
}

public struct FlxIosRuleGroup: Equatable, Identifiable, Sendable {
    public let id: String
    public var name: String
    public var kind: String // builtin | custom | subscription
    public var rules: [FlxIosRuleEntry]

    public static let defaultGroups: [FlxIosRuleGroup] = [
        FlxIosRuleGroup(id: "default", name: "默认规则", kind: "builtin", rules: [
            FlxIosRuleEntry(id: "r-cn", name: "国内直连", addresses: ["geosite:cn", "geoip:cn"], action: "direct"),
            FlxIosRuleEntry(id: "r-ai", name: "AI 服务", addresses: ["openai.com", "anthropic.com"], action: "proxy")
        ])
    ]
}

public struct FlxIosFallbackRule: Equatable, Sendable {
    public var action: String = "proxy"
    public var exitTarget: String = "auto:fastest"
    public var strategy: FlxNodeStrategy = .fastest
    public init() {}
}

public struct FlxIosAddressGroup: Equatable, Identifiable, Sendable {
    public let id: String
    public var name: String
    public var items: [String]
}

public struct FlxIosAppGroup: Equatable, Identifiable, Sendable {
    public let id: String
    public var name: String
    public var items: [String]
}

public struct FlxIosAuditEntry: Equatable, Identifiable, Sendable {
    public let id: String
    public let timestamp: String
    public let actor: String // human | ai | system
    public let action: String
    public let detail: String
    public let status: String // ok | error
}

public struct FlxIosMobileBgPrefs: Equatable, Sendable {
    public var backgroundKeepalive: Bool = true
    public var seamlessRoamSelfHeal: Bool = true
    public init() {}
}

public struct FlxIosAdvancedPrefs: Equatable, Sendable {
    public var dnsMode: String = "fakeip"
    public var proxyPort: Int = 7890
    public var lanShare: Bool = false
    public var customRelay: String = ""
    public init() {}
}

public enum FlxUniversalInputKind: String, Equatable, Sendable {
    case empty
    case subscription
    case node
    case meshPair = "mesh_pair"
    case unknown
}

extension FlxIosV1Store {
    public var activeRuleGroup: FlxIosRuleGroup {
        ruleGroups.first(where: { $0.id == activeRuleGroupId }) ?? ruleGroups[0]
    }

    public func recordAudit(action: String, detail: String, actor: String = "human", status: String = "ok") {
        let entry = FlxIosAuditEntry(
            id: "aud-\(auditLog.count + 1)",
            timestamp: ISO8601DateFormatter().string(from: Date()),
            actor: actor,
            action: action,
            detail: detail,
            status: status
        )
        auditLog.insert(entry, at: 0)
    }

    public func detectUniversalKind(_ raw: String) -> (kind: FlxUniversalInputKind, protoLabel: String) {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return (.empty, "") }
        let lower = trimmed.lowercased()
        if lower.hasPrefix("flx://pair") || FlxIosPairInputClassifier.detect(trimmed) == .pairCode {
            return (.meshPair, "Pair")
        }
        if lower.hasPrefix("http://") || lower.hasPrefix("https://") {
            return (.subscription, "Subscription")
        }
        let protos: [(String, String)] = [
            ("vless://", "VLESS"), ("vmess://", "VMess"), ("trojan://", "Trojan"),
            ("hysteria2://", "Hysteria2"), ("hy2://", "Hysteria2"),
            ("ss://", "Shadowsocks"), ("tuic://", "TUIC"), ("wireguard://", "WireGuard")
        ]
        for (pfx, lbl) in protos where lower.hasPrefix(pfx) {
            return (.node, lbl)
        }
        return (.unknown, "")
    }

    @discardableResult
    public func addUniversal(_ raw: String, name: String = "", viewModel: FlxIosViewModel) -> Bool {
        let detected = detectUniversalKind(raw)
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard detected.kind == .subscription || detected.kind == .node else { return false }
        if detected.kind == .subscription {
            let subId = "sub-\(subscriptions.count + 1)"
            let subName = name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? "Subscription \(subscriptions.count + 1)" : name
            let n1 = FlxOutboundNode(name: "\(subName) · HK-01", server: "hk.node.example", port: 443, proto: "VLESS", regionIso: "HK", group: subId, lastRttMs: 32)
            let n2 = FlxOutboundNode(name: "\(subName) · JP-01", server: "jp.node.example", port: 443, proto: "Hysteria2", regionIso: "JP", group: subId, lastRttMs: 48)
            viewModel.nodes.append(contentsOf: [n1, n2])
            subscriptions.append(FlxIosSubscriptionItem(id: subId, name: subName, url: trimmed, nodeNames: [n1.name, n2.name]))
            viewModel.selectedOutbound = n1.name
            recordAudit(action: "sub.fetch", detail: "\(subName) (2 nodes)")
        } else {
            let nName = name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? "\(detected.protoLabel)-\(viewModel.nodes.count + 1)" : name
            let node = FlxOutboundNode(name: nName, server: "node.example", port: 443, proto: detected.protoLabel, regionIso: "US", group: "manual", lastRttMs: 56)
            viewModel.nodes.append(node)
            viewModel.selectedOutbound = node.name
            recordAudit(action: "node.add", detail: nName)
        }
        viewModel.connected = true
        return true
    }

    /// Closed loop: Connection Help -> Subnet CTA (`去开启本机共享`) enables subnet sharing and opens self Device Edit.
    public func openSubnetEditFromHelp() {
        meshSelf.subnetSharingEnabled = true
        editingDeviceId = "self"
        recordAudit(action: "mesh.subnet.enable_prompt", detail: meshSelf.subnetRoutes.joined(separator: ","))
    }

    @discardableResult
    public func deletePeer(_ peerId: String, confirmed: Bool, viewModel: FlxIosViewModel) -> Bool {
        guard confirmed else { return false }
        let before = viewModel.peers.count
        viewModel.forgetPeer(peerId: peerId)
        if viewModel.peers.count < before {
            recordAudit(action: "mesh.peer.delete", detail: peerId)
            return true
        }
        return false
    }

    @discardableResult
    public func createRuleGroup(name: String, duplicateFromId: String? = nil) -> FlxIosRuleGroup {
        let gid = "rg-\(ruleGroups.count + 1)"
        let src = duplicateFromId.flatMap { id in ruleGroups.first(where: { $0.id == id }) }
        let grp = FlxIosRuleGroup(id: gid, name: name.isEmpty ? "Group \(ruleGroups.count + 1)" : name, kind: "custom", rules: src?.rules ?? [])
        ruleGroups.append(grp)
        activeRuleGroupId = gid
        recordAudit(action: "rules.group.create", detail: grp.name)
        return grp
    }

    public func setRuleAction(ruleId: String, action: String) {
        guard let gIdx = ruleGroups.firstIndex(where: { $0.id == activeRuleGroupId }),
              let rIdx = ruleGroups[gIdx].rules.firstIndex(where: { $0.id == ruleId }) else { return }
        ruleGroups[gIdx].rules[rIdx].action = action
        recordAudit(action: "rules.action", detail: "\(ruleId)=\(action)")
    }
}
