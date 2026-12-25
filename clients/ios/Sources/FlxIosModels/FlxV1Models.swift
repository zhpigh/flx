// SPDX-License-Identifier: Apache-2.0

import Foundation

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
    public static let mobileTabs: [FlxV1NavItem] = [.home, .proxy, .mesh, .feedback, .settings]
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

    public init() {}

    public func buildHomeSummaryCells(viewModel: FlxIosViewModel) -> [FlxHomeSummaryCell] {
        let activeNode = viewModel.isAutoSelectActive
            ? viewModel.fastestEligibleNode
            : viewModel.nodes.first(where: { $0.name == viewModel.selectedOutbound })
        let rtt = FlxLatencyFormatter.formatMs(activeNode?.lastRttMs)
        return [
            FlxHomeSummaryCell(
                id: "mode",
                line1Label: "Proxy Mode",
                line2Value: viewModel.mode == .global ? "Global" : "Rule",
                line3Detail: viewModel.mode == .global ? "All traffic via proxy" : "\(viewModel.rules.count) active rules"
            ),
            FlxHomeSummaryCell(
                id: "scope",
                line1Label: "Exit Scope",
                line2Value: viewModel.isAutoSelectActive ? "All Nodes" : (activeNode?.regionIso ?? "Manual"),
                line3Detail: "\(viewModel.nodes.count) available nodes"
            ),
            FlxHomeSummaryCell(
                id: "strategy",
                line1Label: "Strategy",
                line2Value: viewModel.isAutoSelectActive ? "Fastest" : "Pinned",
                line3Detail: viewModel.isAutoSelectActive ? "Auto pick lowest RTT" : "Fixed single node"
            ),
            FlxHomeSummaryCell(
                id: "exit",
                line1Label: "Active Exit",
                line2Value: viewModel.connected ? (activeNode?.name ?? "Auto") : "Off",
                line3Detail: viewModel.connected ? "\(rtt) · \(activeNode?.proto ?? "VLESS")" : "Enable proxy to route"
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
