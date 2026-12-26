// SPDX-License-Identifier: Apache-2.0

import Foundation
#if canImport(CoreGraphics)
import CoreGraphics
#endif

/// Unified 3-tier width-adaptive responsive layout classifier matching Android, HarmonyOS & `flx-design.html`:
/// - `.compact` (`< 600pt`): iPhone & iPad Split View narrow (4-tab bottom bar + floating Feedback bubble).
/// - `.medium` (`600..<900pt`): iPad Portrait / Split View wide (collapsible left sidebar `168pt`/`72pt` + 2-pane Settings).
/// - `.expanded` (`>= 900pt`): Large iPad Landscape / Stage Manager Desktop (centered `820pt` stage, `24pt` padding, 2-col Mesh).
public enum FlxIosLayoutTier: String, Equatable, Sendable {
    case compact
    case medium
    case expanded

    public static func resolve(widthPt: CGFloat) -> FlxIosLayoutTier {
        if widthPt >= 900 { return .expanded }
        if widthPt >= 600 { return .medium }
        return .compact
    }

    public var usesSidebar: Bool { self != .compact }
    public var isExpanded: Bool { self == .expanded }
    public var stageMaxWidthPt: CGFloat? { self == .expanded ? 820 : nil }
    public var stagePaddingPt: CGFloat {
        switch self {
        case .expanded: return 24
        case .medium: return 18
        case .compact: return 16
        }
    }
    public var modalMaxWidthPt: CGFloat? { usesSidebar ? 468 : nil }
    public var meshColumns: Int { self == .expanded ? 2 : 1 }
}

/// V1 release scope feature flags. V2 modules stay cleanly gated behind these flags.
public struct FlxReleaseScope: Equatable, Sendable {
    public let showBuiltinAi: Bool
    public let showLiveConns: Bool
    public let showV2Devices: Bool
    /// iOS & iPadOS always route via NEPacketTunnelProvider VPN; desktop proxy/TUN switch is hidden.
    public let showTrafficTakeoverToggle: Bool
    /// iOS & iPadOS sandbox hides desktop CLI and stdio MCP; only HTTP + per-LAN whitelist + Shortcuts are exposed.
    public let openAccessHttpOnly: Bool

    public static let v1Ios = FlxReleaseScope(
        showBuiltinAi: false,
        showLiveConns: false,
        showV2Devices: false,
        showTrafficTakeoverToggle: false,
        openAccessHttpOnly: true
    )
}

/// V1 Navigation & Settings structure across iPadOS (3-nav sidebar + pushed Settings) and iPhone (5 bottom tabs).
public enum FlxV1NavItem: String, CaseIterable, Identifiable, Sendable {
    case home = "home"
    case proxy = "proxy"
    case mesh = "mesh"
    case feedback = "feedback"
    case settings = "settings"

    public var id: String { rawValue }
    public static let desktopPrimary: [FlxV1NavItem] = [.home, .proxy, .mesh]
    public static let desktopFooter: [FlxV1NavItem] = [.feedback, .settings]
    /// iPhone uses 4 bottom tabs (`home | proxy | mesh | settings`) + draggable 40pt Feedback floating bubble.
    public static let mobileTabs: [FlxV1NavItem] = [.home, .proxy, .mesh, .settings]
}

public enum FlxV1SettingsTab: String, CaseIterable, Identifiable, Sendable {
    case general = "general"
    case openAccess = "open_access"
    case permissions = "permissions"
    case logs = "logs"
    case advanced = "advanced"
    case about = "about"

    public var id: String { rawValue }
}

/// Uniform 3-line summary cell used by both iPadOS 4-column bar and iPhone 2x2 grid.
public struct FlxHomeSummaryCell: Equatable, Identifiable, Sendable {
    public let id: String
    public let line1Label: String
    public let line2Value: String
    public let line3Detail: String

    public init(id: String, line1Label: String, line2Value: String, line3Detail: String) {
        self.id = id
        self.line1Label = line1Label
        self.line2Value = line2Value
        self.line3Detail = line3Detail
    }
}

public enum FlxSubFetchVia: String, CaseIterable, Codable, Identifiable, Sendable {
    case auto = "auto"
    case direct = "direct"
    case proxy = "proxy"
    public var id: String { rawValue }
}

public enum FlxSubUserAgent: String, CaseIterable, Codable, Identifiable, Sendable {
    case flx = "flx"
    case clash = "clash"
    case shadowrocket = "shadowrocket"
    public var id: String { rawValue }
}

public struct FlxRemoteRuleSet: Equatable, Identifiable, Codable, Sendable {
    public let id: String
    public var name: String
    public var url: String
    public var format: String
    public var outbound: String
    public var updateIntervalHours: Int
    public var ruleCount: Int
    public var lastUpdated: String

    public init(
        id: String, name: String, url: String, format: String = "mrs",
        outbound: String = "proxy", updateIntervalHours: Int = 24,
        ruleCount: Int = 0, lastUpdated: String = "never"
    ) {
        self.id = id
        self.name = name
        self.url = url
        self.format = format
        self.outbound = outbound
        self.updateIntervalHours = updateIntervalHours
        self.ruleCount = ruleCount
        self.lastUpdated = lastUpdated
    }
}

public struct FlxRuleDbConfig: Equatable, Codable, Sendable {
    public var geoVersion: String = "v2026.12.24"
    public var geoAutoUpdate: String = "daily"
    public var geoSourceUrl: String = "https://rules.flx.dev/geosite-geoip.dat"
    public var remoteRuleSets: [FlxRemoteRuleSet] = []
    public init() {}
}

public struct FlxMeshSelfDeviceConfig: Equatable, Codable, Sendable {
    public var deviceName: String = "My iPhone"
    public var shieldsUp: Bool = false
    public var allowExitNode: Bool = false
    public var subnetSharingEnabled: Bool = false
    public var subnetRoutes: [String] = ["192.168.1.0/24"]
    public var customRelayUrl: String = ""
    public var circleIds: [String] = ["personal"]
    public var lanIps: [String: String] = ["personal": "100.64.1.2"]
    public init() {}
}

public struct FlxOpenAccessMobileConfig: Equatable, Codable, Sendable {
    public var httpEnabled: Bool = false
    public var httpPort: Int = 7891
    public var timeoutSec: Int = 30
    public var httpLanCircles: [String] = []
    public var stdioSupported: Bool { false }
    public var cliSupported: Bool { false }
    public var urlSchemes: [String] {
        [
            "flx://proxy/toggle",
            "flx://heal",
            "flx://exit?strategy=fastest"
        ]
    }
    public init() {}
}

public struct FlxZeroTabFeedbackDraft: Equatable, Sendable {
    public var text: String = ""
    public var attachments: [String] = []
    public var contact: String = ""
    public var includeDiagnostics: Bool = true
    public var previewDiagnostics: Bool = false
    public static let maxAttachments: Int = 4

    public var canSubmit: Bool {
        !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || !attachments.isEmpty
    }

    public mutating func addAttachment(_ name: String) {
        guard attachments.count < Self.maxAttachments else { return }
        attachments.append(name)
    }
    public init() {}
}

public struct FlxSystemPermissionItem: Equatable, Identifiable, Sendable {
    public let id: String
    public let title: String
    public let technicalKey: String
    public let detail: String
    public let granted: Bool

    public static let iosDefaults: [FlxSystemPermissionItem] = [
        FlxSystemPermissionItem(
            id: "ne_packet_tunnel",
            title: "VPN Network Extension",
            technicalKey: "NEPacketTunnelProvider",
            detail: "System VPN tunnel takeover with lock-screen keepalive and Fake-IP DNS.",
            granted: false
        ),
        FlxSystemPermissionItem(
            id: "local_network",
            title: "Local Network Discovery",
            technicalKey: "NSLocalNetworkUsageDescription",
            detail: "Direct LAN P2P mesh discovery and local HTTP MCP access.",
            granted: false
        ),
        FlxSystemPermissionItem(
            id: "background_refresh",
            title: "Background App Refresh",
            technicalKey: "UIBackgroundModes",
            detail: "Keep subscriptions and mesh peer keepalives synchronized.",
            granted: true
        ),
        FlxSystemPermissionItem(
            id: "camera_qr",
            title: "Camera (QR Scan)",
            technicalKey: "NSCameraUsageDescription",
            detail: "Scan pairing QR codes and subscription links without cloud relay.",
            granted: false
        ),
        FlxSystemPermissionItem(
            id: "notifications",
            title: "Notifications",
            technicalKey: "UNUserNotificationCenter",
            detail: "Alert on first-time device pairing approvals and failover.",
            granted: false
        )
    ]
}

public struct FlxBackupSummary: Equatable, Sendable {
    public static let fileExtension = "flxbackup"
    public var lastExportFilename: String = ""
    public var lastImportStatus: String = ""
    public init() {}
}

/// Owner-approved V1 Mobile/Tablet chrome colors and sidebar theme-switcher contract.
public enum FlxV1ThemeChromeContract {
    public static let mobileChromeBgLight = "#FFFFFF"
    public static let mobileChromeBgDark = "#131313"
    public static let systemBarBgLight = "#FFFFFF"
    public static let systemBarBgDark = "#131313"
    public static let systemBarContentLight = "#111111"
    public static let systemBarContentDark = "#F5F5F5"
    public static let canvasBgLight = "#ECECEC"
    public static let canvasBgDark = "#0A0A0A"
    public static let themeLabelsZh = ["系统", "浅色", "深色"]
    public static let themeTooltipsZh = ["主题：系统", "主题：浅色", "主题：深色"]
    public static let themeLabelsEn = ["System", "Light", "Dark"]
    public static let themeTooltipsEn = ["Theme: System", "Theme: Light", "Theme: Dark"]
    public static let sidebarDividerAboveThemeSwitcher = false

    public static func localizedThemeTooltip(themeId: String, locale: String) -> String {
        let norm = locale.replacingOccurrences(of: "_", with: "-").lowercased()
        if norm.hasPrefix("zh-hant") || norm.hasPrefix("zh-tw") || norm.hasPrefix("zh-hk") {
            let lbl = themeId == "light" ? "淺色" : (themeId == "dark" ? "深色" : "系統")
            return "主題：\(lbl)"
        }
        if norm.hasPrefix("zh") {
            let lbl = themeId == "light" ? "浅色" : (themeId == "dark" ? "深色" : "系统")
            return "主题：\(lbl)"
        }
        if norm.hasPrefix("ja") {
            let lbl = themeId == "light" ? "ライト" : (themeId == "dark" ? "ダーク" : "システム")
            return "テーマ：\(lbl)"
        }
        let lbl = themeId == "light" ? "Light" : (themeId == "dark" ? "Dark" : "System")
        return "Theme: \(lbl)"
    }
}

/// Consolidated V1 observable store for iOS & iPadOS.
public final class FlxIosV1Store: ObservableObject {
    public let scope: FlxReleaseScope = .v1Ios
    @Published public var ruleDb = FlxRuleDbConfig()
    @Published public var meshSelf = FlxMeshSelfDeviceConfig()
    @Published public var openAccess = FlxOpenAccessMobileConfig()
    @Published public var feedbackDraft = FlxZeroTabFeedbackDraft()
    @Published public var subFetchVia: FlxSubFetchVia = .auto
    @Published public var subUserAgent: FlxSubUserAgent = .flx
    @Published public var backup = FlxBackupSummary()
    @Published public var permissions: [FlxSystemPermissionItem] = FlxSystemPermissionItem.iosDefaults
    @Published public var nodeStrategy: FlxNodeStrategy = .fastest
    @Published public var exitScopeKind: String = "all"
    @Published public var exitScopeValue: String = ""
    @Published public var homeViewMode: String = "overview"
    @Published public var degradedVpnBannerVisible: Bool = false
    @Published public var subscriptions: [FlxIosSubscriptionItem] = []
    @Published public var ruleGroups: [FlxIosRuleGroup] = FlxIosRuleGroup.defaultGroups
    @Published public var activeRuleGroupId: String = "default"
    @Published public var fallbackRule = FlxIosFallbackRule()
    @Published public var addressGroups: [FlxIosAddressGroup] = [FlxIosAddressGroup(id: "ag-work", name: "工作域名", items: ["github.com", "gitlab.com"])]
    @Published public var appGroups: [FlxIosAppGroup] = [FlxIosAppGroup(id: "app-dev", name: "开发工具", items: ["Safari", "Terminal"])]
    @Published public var auditLog: [FlxIosAuditEntry] = []
    @Published public var mobileBgPrefs = FlxIosMobileBgPrefs()
    @Published public var advancedPrefs = FlxIosAdvancedPrefs()
    @Published public var editingDeviceId: String? = nil

    public init() {}

    public func buildHomeSummaryCells(
        viewModel: FlxIosViewModel,
        translate: (String, String) -> String = { _, en in en }
    ) -> [FlxHomeSummaryCell] {
        let activeNode = viewModel.isAutoSelectActive
            ? viewModel.fastestEligibleNode
            : viewModel.nodes.first(where: { $0.name == viewModel.selectedOutbound })
        let rtt = FlxLatencyFormatter.formatMs(activeNode?.lastRttMs)
        let modePair: (String, String) = {
            switch viewModel.mode {
            case .global: return (translate("全局", "Global"), translate("全部流量走代理", "All traffic via proxy"))
            case .direct: return (translate("直连", "Direct"), translate("全部流量直接连接", "All traffic direct"))
            case .rule: return (translate("规则", "Rule"), "\(activeRuleGroup.rules.count) " + translate("条规则", "active rules"))
            }
        }()
        let stratPair: (String, String) = {
            guard viewModel.isAutoSelectActive else {
                return (translate("手动固定", "Pinned"), translate("固定单一节点", "Fixed single node"))
            }
            switch nodeStrategy {
            case .fastest: return (translate("速度优先", "Fastest"), translate("自动选择延迟最低节点", "Auto pick lowest RTT"))
            case .failover: return (translate("故障转移", "Failover"), translate("主节点异常时自动顺延切换", "Auto fail over on error"))
            case .random: return (translate("随机均衡", "Load Balance"), translate("在可用节点间随机分摊流量", "Distribute randomly"))
            }
        }()
        return [
            FlxHomeSummaryCell(id: "mode", line1Label: translate("代理模式", "Proxy Mode"), line2Value: modePair.0, line3Detail: modePair.1),
            FlxHomeSummaryCell(
                id: "scope",
                line1Label: translate("出口范围", "Exit Scope"),
                line2Value: exitScopeValue.isEmpty ? (viewModel.isAutoSelectActive ? translate("全部节点", "All Nodes") : (activeNode?.regionIso ?? translate("手动", "Manual"))) : exitScopeValue,
                line3Detail: "\(viewModel.nodes.count) " + translate("个可用节点", "available nodes")
            ),
            FlxHomeSummaryCell(id: "strategy", line1Label: translate("节点策略", "Strategy"), line2Value: stratPair.0, line3Detail: stratPair.1),
            FlxHomeSummaryCell(
                id: "exit",
                line1Label: translate("当前出口", "Active Exit"),
                line2Value: viewModel.connected ? (activeNode?.name ?? translate("自动", "Auto")) : translate("未开启", "Off"),
                line3Detail: viewModel.connected ? "\(rtt) · \(activeNode?.proto ?? "VLESS")" : translate("当前不经过 flx 代理，全部流量直接连接", "Direct connection without flx proxy")
            )
        ]
    }

    public func addRemoteRuleSet(name: String, url: String, outbound: String = "proxy") {
        let cleanUrl = url.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !cleanUrl.isEmpty else { return }
        let cleanName = name.trimmingCharacters(in: .whitespacesAndNewlines)
        let item = FlxRemoteRuleSet(
            id: "rs-\(ruleDb.remoteRuleSets.count + 1)",
            name: cleanName.isEmpty ? "Custom Rule-Set" : cleanName,
            url: cleanUrl,
            outbound: outbound,
            lastUpdated: "just now"
        )
        ruleDb.remoteRuleSets.append(item)
    }

    public func removeRemoteRuleSet(id: String) {
        ruleDb.remoteRuleSets.removeAll { $0.id == id }
    }

    public func toggleOpenAccessLanCircle(_ circleId: String) {
        if let idx = openAccess.httpLanCircles.firstIndex(of: circleId) {
            openAccess.httpLanCircles.remove(at: idx)
        } else {
            openAccess.httpLanCircles.append(circleId)
        }
    }
}
