// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Custom V1 rule group (`我的分组`) & fallback/address/app group models for macOS Wave 2B parity.
public struct V1CustomRuleGroup: Identifiable, Sendable, Equatable {
    public var id: String
    public var name: String
    public var ruleIds: [String]
    public var fallbackAction: String
    public var fallbackExit: String
    public var fallbackStrategy: String

    public init(
        id: String = UUID().uuidString,
        name: String,
        ruleIds: [String] = [],
        fallbackAction: String = "proxy",
        fallbackExit: String = "all",
        fallbackStrategy: String = "fastest"
    ) {
        self.id = id
        self.name = name
        self.ruleIds = ruleIds
        self.fallbackAction = fallbackAction
        self.fallbackExit = fallbackExit
        self.fallbackStrategy = fallbackStrategy
    }
}

/// Reusable Address Group or App Group (`地址组` / `应用组`) for Rule Editor import & convert.
public struct V1TargetGroup: Identifiable, Sendable, Equatable {
    public var id: String
    public var name: String
    public var isApp: Bool
    public var items: [String]

    public init(id: String = UUID().uuidString, name: String, isApp: Bool, items: [String]) {
        self.id = id
        self.name = name
        self.isApp = isApp
        self.items = items
    }
}

/// Compact Wave 2B state container hosted on `V1ClientState`.
public final class V1Wave2BState: @unchecked Sendable {
    public var customRuleGroups: [V1CustomRuleGroup] = []
    public var activeRuleGroupId: String = "default"
    public var isRuleGroupSheetPresented: Bool = false
    public var editingRuleGroupId: String? = nil
    public var ruleGroupNameDraft: String = ""

    public var isFallbackSheetPresented: Bool = false
    public var fallbackExit: String = "all"
    public var fallbackStrategy: String = "fastest"

    public var addressGroups: [V1TargetGroup] = [
        V1TargetGroup(id: "ag_ai", name: "AI 工具域名", isApp: false, items: ["claude.ai", "api.openai.com", "gemini.google.com"]),
        V1TargetGroup(id: "ag_dev", name: "开发常用", isApp: false, items: ["github.com", "npmjs.org", "crates.io"])
    ]
    public var appGroups: [V1TargetGroup] = [
        V1TargetGroup(id: "app_dev", name: "开发工具", isApp: true, items: ["Cursor", "Code", "Terminal"])
    ]

    // Desktop General `启动与驻留` preferences
    public var silentStartToMenuBar: Bool = false
    public var closeMainWindowAction: String = "tray" // "tray" | "quit"
    public var showInDock: Bool = true
    public var showMenuBarLiveSpeed: Bool = false

    public init() {}

    public func activeGroupDisplayName(defaultLabel: String) -> String {
        if activeRuleGroupId == "default" { return defaultLabel }
        return customRuleGroups.first(where: { $0.id == activeRuleGroupId })?.name ?? defaultLabel
    }

    public static func detectAddInputKind(_ raw: String) -> String? {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }
        let lines = trimmed.split(whereSeparator: \.isNewline)
            .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
            .filter { !$0.isEmpty }
        guard let first = lines.first else { return nil }
        let low = first.lowercased()
        if lines.count == 1 && (low.hasPrefix("http://") || low.hasPrefix("https://")) {
            return "已识别订阅链接"
        }
        let schemes: [(String, String)] = [
            ("vless://", "VLESS"), ("vmess://", "VMess"), ("trojan://", "Trojan"),
            ("ss://", "Shadowsocks"), ("hysteria2://", "Hysteria2"), ("hy2://", "Hysteria2"),
            ("tuic://", "TUIC"), ("anytls://", "AnyTLS"), ("wg://", "WireGuard"), ("socks5://", "SOCKS5")
        ]
        if lines.count > 1 {
            let matched = lines.filter { l in
                let ll = l.lowercased()
                return schemes.contains(where: { ll.hasPrefix($0.0) })
            }.count
            if matched > 0 { return "已识别多条节点链接" }
        }
        for (prefix, name) in schemes where low.hasPrefix(prefix) {
            return "已识别 \(name) 节点"
        }
        if low.hasPrefix("flx://") { return "已识别 flx 分享链接" }
        if first.hasPrefix("{") || low.contains("proxies:") { return "已识别配置文件" }
        return nil
    }
}
