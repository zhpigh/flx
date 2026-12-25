// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Release scope gate allowing V1 to ship cleanly while keeping V2 modules
/// (`builtinAi`, `liveConnections`, V2 devices) intact behind the scope boundary.
public enum FlxReleaseScope: String, CaseIterable, Equatable, Sendable {
    case v1
    case v2

    public static let current: FlxReleaseScope = .v1

    public var showsBuiltinAi: Bool { self == .v2 }
    public var showsLiveConnections: Bool { self == .v2 }
    public var showsV2Devices: Bool { self == .v2 }
}

/// Top segmented tabs on the V1 `Proxy` (`代理`) page.
public enum ProxySubTab: String, CaseIterable, Equatable, Sendable {
    case subs
    case rules
}

/// Top segmented toggle on the V1 `Home` (`首页`) page (`总览 | 拓扑`).
public enum HomeDisplayMode: String, CaseIterable, Equatable, Sendable {
    case overview
    case topology
}

/// Mutually exclusive desktop traffic takeover mode (`系统代理 | 虚拟网卡`).
public enum TrafficTakeoverMode: String, CaseIterable, Equatable, Sendable {
    case systemProxy = "sysproxy"
    case virtualNic = "tun"
}

/// Subscription fetch route (`auto | direct | proxy`).
public enum SubFetchVia: String, CaseIterable, Equatable, Sendable {
    case auto
    case direct
    case proxy
}

/// Subscription User-Agent compatibility profile (`flx | clash | shadowrocket`).
public enum SubUserAgent: String, CaseIterable, Equatable, Sendable {
    case flx
    case clash
    case shadowrocket
}

/// Open Access settings sub-tabs (`接入 | 能力 | 权限`).
public enum OpenAccessTab: String, CaseIterable, Equatable, Sendable {
    case connect
    case capabilities
    case permissions
}

/// Open Access global / per-resource permission levels.
public enum OpenAccessPermLevel: String, CaseIterable, Equatable, Sendable {
    case denyAll = "deny_all"
    case readOnly = "read_only"
    case askApproval = "ask_approval"
    case fullAuto = "full_access"
}

/// Remote rule-set item persisted via `ruleset.*` RPCs.
public struct RemoteRuleSetItem: Identifiable, FlxTestEquatable {
    public let id: String
    public var name: String
    public var url: String
    public var format: String
    public var ruleCount: Int
    public var updatedLabel: String

    public init(
        id: String = UUID().uuidString,
        name: String,
        url: String,
        format: String = "mrs",
        ruleCount: Int = 0,
        updatedLabel: String = "—"
    ) {
        self.id = id
        self.name = name
        self.url = url
        self.format = format
        self.ruleCount = ruleCount
        self.updatedLabel = updatedLabel
    }

    public init?(json: JSONValue) {
        guard let d = FlxJsonBox(json) else { return nil }
        let rawName = d.str("name")
        let rawUrl = d.str("url")
        guard !rawName.isEmpty || !rawUrl.isEmpty else { return nil }
        self.id = d.str("id").isEmpty ? rawName : d.str("id")
        self.name = rawName.isEmpty ? rawUrl : rawName
        self.url = rawUrl
        self.format = d.str("format").isEmpty ? "mrs" : d.str("format")
        self.ruleCount = d.optInt("entry_count") ?? d.optInt("rule_count") ?? d.optInt("count") ?? 0
        let rawUpdated = d.str("updated_at")
        if !rawUpdated.isEmpty {
            self.updatedLabel = rawUpdated
        } else if let ts = d.optInt("updated_at"), ts > 0 {
            self.updatedLabel = "\(ts)"
        } else {
            self.updatedLabel = "—"
        }
    }
}

/// Instant domain/IP rule match preview shown directly under the Rules search bar.
public struct InstantRuleMatchPreview: FlxTestEquatable {
    public let query: String
    public let matchedRuleName: String
    public let matchedRuleId: String?
    public let action: String
    public let outboundLabel: String?
    public let isFallback: Bool

    public init(
        query: String,
        matchedRuleName: String,
        matchedRuleId: String?,
        action: String,
        outboundLabel: String?,
        isFallback: Bool
    ) {
        self.query = query
        self.matchedRuleName = matchedRuleName
        self.matchedRuleId = matchedRuleId
        self.action = action
        self.outboundLabel = outboundLabel
        self.isFallback = isFallback
    }
}

/// Draft for V1 Add/Edit Node modal (includes collapsible advanced parameters & `dialer_proxy`).
public struct NodeEditDraft: FlxTestEquatable {
    public var isEdit: Bool = false
    public var originalName: String = ""
    public var name: String = ""
    public var protocolName: String = "VLESS"
    public var server: String = ""
    public var port: String = "443"
    public var credential: String = ""
    public var transport: String = "TCP + Reality"
    public var sni: String = ""
    public var dialerProxy: String = ""

    public init(
        isEdit: Bool = false,
        originalName: String = "",
        name: String = "",
        protocolName: String = "VLESS",
        server: String = "",
        port: String = "443",
        credential: String = "",
        transport: String = "TCP + Reality",
        sni: String = "",
        dialerProxy: String = ""
    ) {
        self.isEdit = isEdit; self.originalName = originalName; self.name = name
        self.protocolName = protocolName; self.server = server; self.port = port
        self.credential = credential; self.transport = transport; self.sni = sni
        self.dialerProxy = dialerProxy
    }
}

/// Draft for V1 Add/Edit Subscription modal (includes `fetch_via` and `user_agent`).
public struct SubEditDraft: FlxTestEquatable {
    public var isEdit: Bool = false
    public var originalGroup: String = ""
    public var name: String = ""
    public var url: String = ""
    public var refreshInterval: String = "24h"
    public var fetchVia: SubFetchVia = .auto
    public var userAgent: SubUserAgent = .flx

    public init(
        isEdit: Bool = false,
        originalGroup: String = "",
        name: String = "",
        url: String = "",
        refreshInterval: String = "24h",
        fetchVia: SubFetchVia = .auto,
        userAgent: SubUserAgent = .flx
    ) {
        self.isEdit = isEdit; self.originalGroup = originalGroup; self.name = name
        self.url = url; self.refreshInterval = refreshInterval
        self.fetchVia = fetchVia; self.userAgent = userAgent
    }
}

/// Draft for V1 Mesh Device edit modal (works for both self device and paired peers).
public struct MeshDeviceEditDraft: FlxTestEquatable {
    public var deviceId: String = "self"
    public var isSelf: Bool = true
    public var name: String = ""
    public var circles: [String] = ["personal"]
    public var lanIps: [String: String] = [:]
    public var allowExitNode: Bool = false
    public var subnetEnabled: Bool = false
    public var subnetRoutes: String = "192.168.1.0/24"
    public var shieldsUp: Bool = false

    public init(
        deviceId: String = "self",
        isSelf: Bool = true,
        name: String = "",
        circles: [String] = ["personal"],
        lanIps: [String: String] = [:],
        allowExitNode: Bool = false,
        subnetEnabled: Bool = false,
        subnetRoutes: String = "192.168.1.0/24",
        shieldsUp: Bool = false
    ) {
        self.deviceId = deviceId; self.isSelf = isSelf; self.name = name
        self.circles = circles; self.lanIps = lanIps; self.allowExitNode = allowExitNode
        self.subnetEnabled = subnetEnabled; self.subnetRoutes = subnetRoutes; self.shieldsUp = shieldsUp
    }
}

/// Compact descriptor for one of the 62 V1 Open Access MCP/CLI capabilities.
public struct OpenAccessCapability: Identifiable, FlxTestEquatable {
    public let id: String
    public let groupId: String
    public let title: String
    public let cli: String
    public let level: String // "read" | "write" | "high"

    public init(id: String, groupId: String, title: String, cli: String, level: String) {
        self.id = id; self.groupId = groupId; self.title = title; self.cli = cli; self.level = level
    }
}

/// Compact 62-capability V1 Open Access catalog (decoded from a single packed table to minimize binary size).
public enum OpenAccessCatalog {
    public static let groupMeta: [(id: String, name: String)] = [
        ("proxy", "代理与节点"),
        ("subs", "订阅管理"),
        ("rules", "分流规则与规则库"),
        ("mesh", "私密组网"),
        ("diag", "诊断与日志"),
        ("sys", "系统、配置与备份")
    ]

    /// Exactly 62 V1 capabilities matching `flx-design.html` Open Access contract.
    public static let capabilities: [OpenAccessCapability] = {
        let packed =
            "proxy|flx_status|查看代理与组网状态|flx status|read;" +
            "proxy|flx_mode_get|查看当前代理模式|flx mode get|read;" +
            "proxy|flx_mode_set|切换代理模式|flx mode set rule|write;" +
            "proxy|flx_proxy_toggle|开启或关闭代理|flx proxy toggle|write;" +
            "proxy|flx_nodes_list|列出全部代理节点|flx nodes list|read;" +
            "proxy|flx_nodes_select|切换出口节点|flx nodes select <name>|write;" +
            "proxy|flx_nodes_test|并发测试节点延迟|flx nodes test|read;" +
            "proxy|flx_nodes_add|新增代理节点|flx nodes add <uri>|write;" +
            "proxy|flx_nodes_update|编辑节点与链式跳板|flx nodes update <name>|write;" +
            "proxy|flx_nodes_remove|删除代理节点|flx nodes remove <name>|write;" +
            "proxy|flx_nodes_clean_timeout|清理超时失效节点|flx nodes clean-timeout|write;" +
            "proxy|flx_group_list|列出自定义节点组|flx group list|read;" +
            "proxy|flx_group_upsert|新建或更新节点组|flx group upsert <name>|write;" +
            "proxy|flx_group_remove|删除节点组|flx group remove <name>|write;" +
            "proxy|flx_exit_strategy_set|设置自动选路策略|flx exit strategy fastest|write;" +
            "proxy|flx_isolated_proxy_create|创建隔离本地代理|flx proxy isolate|write;" +
            "proxy|flx_isolated_proxy_revoke|撤销隔离本地代理|flx proxy isolate-revoke|write;" +
            "subs|flx_sub_list|列出订阅列表|flx sub list|read;" +
            "subs|flx_sub_add|导入新订阅链接|flx sub add <url>|write;" +
            "subs|flx_sub_refresh|刷新订阅节点|flx sub refresh [group]|write;" +
            "subs|flx_sub_update|修改订阅拉取路径与 UA|flx sub update <group>|write;" +
            "subs|flx_sub_remove|删除订阅|flx sub remove <group>|high;" +
            "subs|flx_sub_schedule_set|设置订阅自动刷新周期|flx sub schedule 24h|write;" +
            "rules|flx_rules_list|列出当前分流规则|flx rules list|read;" +
            "rules|flx_rules_test|预演域名或应用规则命中|flx rules test <target>|read;" +
            "rules|flx_rules_add|新增分流规则|flx rules add <expr>|write;" +
            "rules|flx_rules_update|修改分流规则|flx rules update <id>|write;" +
            "rules|flx_rules_remove|删除分流规则|flx rules remove <id>|write;" +
            "rules|flx_rules_reorder|调整规则优先级顺序|flx rules reorder|write;" +
            "rules|flx_rules_packs|列出推荐规则包|flx rules packs|read;" +
            "rules|flx_geosite_status|查看 GeoSite/GeoIP 版本|flx ruleset geo-status|read;" +
            "rules|flx_geosite_update|更新内置规则库|flx ruleset geo-update|write;" +
            "rules|flx_ruleset_list|列出远程规则集|flx ruleset list|read;" +
            "rules|flx_ruleset_upsert|新增或更新远程规则集|flx ruleset add <name> <url>|write;" +
            "rules|flx_ruleset_refresh|刷新远程规则集|flx ruleset refresh <id>|write;" +
            "rules|flx_ruleset_remove|删除远程规则集|flx ruleset remove <id>|write;" +
            "mesh|flx_mesh_status|查看组网在线状态|flx mesh status|read;" +
            "mesh|flx_mesh_peers|列出已配对设备|flx mesh peers|read;" +
            "mesh|flx_mesh_pair_create|生成设备配对码|flx mesh pair create|write;" +
            "mesh|flx_mesh_pair_join|输入配对码加入局域网|flx mesh pair join <code>|write;" +
            "mesh|flx_mesh_device_update|更新设备共享与隐身模式|flx mesh device update|write;" +
            "mesh|flx_mesh_subnet_set|配置物理内网网段共享|flx mesh subnet set <cidr>|high;" +
            "mesh|flx_mesh_exit_set|设置出口借道开关|flx mesh exit set|high;" +
            "mesh|flx_mesh_circle_list|列出虚拟局域网|flx mesh circle list|read;" +
            "mesh|flx_mesh_circle_create|新建虚拟局域网|flx mesh circle create|write;" +
            "mesh|flx_mesh_circle_toggle|启停虚拟局域网|flx mesh circle toggle|write;" +
            "mesh|flx_mesh_relay_set|设置备用中转服务器|flx mesh relay set <url>|write;" +
            "mesh|flx_mesh_expose|暴露本机端口到组网|flx mesh expose <port>|high;" +
            "diag|flx_diagnose|单目标连通性诊断|flx diagnose <url>|read;" +
            "diag|flx_heal_run|一键修网与链路恢复|flx heal run|write;" +
            "diag|flx_traffic_stats|查看实时吞吐统计|flx traffic stats|read;" +
            "diag|flx_audit_list|查看脱敏操作审计日志|flx audit list|read;" +
            "diag|flx_audit_undo|撤销可回滚操作|flx audit undo <tx>|write;" +
            "sys|flx_sysproxy_set|启停系统代理接管|flx sysproxy set on|high;" +
            "sys|flx_tun_set|启停虚拟网卡接管|flx tun set on|high;" +
            "sys|flx_config_get|读取生效配置|flx config get|read;" +
            "sys|flx_config_set|修改配置项|flx config set <k> <v>|write;" +
            "sys|flx_config_reset|重置偏好设置为默认|flx config reset|high;" +
            "sys|flx_backup_export|导出加密 .flxbackup 备份|flx backup export <file>|high;" +
            "sys|flx_backup_import|导入恢复 .flxbackup 备份|flx backup import <file>|high;" +
            "sys|flx_permissions_status|检测系统权限状态|flx permissions status|read;" +
            "sys|flx_open_access_status|查看开放接入配置|flx open-access status|read"
        return packed.split(separator: ";").compactMap { entry -> OpenAccessCapability? in
            let p = entry.split(separator: "|", omittingEmptySubsequences: false).map(String.init)
            guard p.count == 5 else { return nil }
            return OpenAccessCapability(id: p[1], groupId: p[0], title: p[2], cli: p[3], level: p[4])
        }
    }()
}

/// Mutable V1 client alignment state container hosted on `AppViewModel`.
public final class V1ClientState: @unchecked Sendable {
    internal var onChange: (() -> Void)?
    public func notifyChange() { onChange?() }

    public var releaseScope: FlxReleaseScope = .current
    public var isSettingsPushed: Bool = false
    public var proxySubTab: ProxySubTab = .subs
    public var homeDisplayMode: HomeDisplayMode = .overview
    public var trafficTakeover: TrafficTakeoverMode = .virtualNic
    public var tunPermissionBannerDismissed: Bool = false
    public var exitScopeKey: String = "all"
    public var exitStrategy: String = "fastest"

    public var isRuleDbSheetPresented: Bool = false
    public var geoVersion: String = "v2026.12.24"
    public var geoAutoUpdate: String = "daily"
    public var geoSourceUrl: String = "https://rules.flx.dev/geosite-geoip.dat"
    public var remoteRuleSets: [RemoteRuleSetItem] = []
    public var isDefaultRuleGroupActive: Bool = true
    public var ruleSearchQuery: String = ""

    public var isNodeModalPresented: Bool = false
    public var nodeEditDraft: NodeEditDraft = NodeEditDraft()
    public var isSubModalPresented: Bool = false
    public var subEditDraft: SubEditDraft = SubEditDraft()
    public var subSyncErrorByGroup: [String: String] = [:]

    public var isDeviceEditSheetPresented: Bool = false
    public var deviceEditDraft: MeshDeviceEditDraft = MeshDeviceEditDraft()
    public var selfDeviceName: String = Host.current().localizedName ?? "Mac"
    public var selfVirtualIp: String = "100.64.1.1"
    public var selfShieldsUp: Bool = false
    public var selfAllowExitNode: Bool = false
    public var selfSubnetEnabled: Bool = false
    public var selfSubnetRoutes: String = "192.168.1.0/24"
    public var deviceMetaById: [String: MeshDeviceEditDraft] = [:]

    public var openAccessTab: OpenAccessTab = .connect
    public var stdioEnabled: Bool = true
    public var httpEnabled: Bool = false
    public var httpPort: String = "7891"
    public var httpLanCircles: Set<String> = []
    public var mcpTimeoutSec: String = "30"
    public var cliInstalled: Bool = true
    public var selectedMcpClient: String = "claude"
    public var globalPerm: OpenAccessPermLevel = .askApproval
    public var capabilityEnabled: [String: Bool]
    public var resourcePermOverrides: [String: String] = [:]

    public var allowLanProxyShare: Bool = false
    public let nodeCache = V1NodeLookupCache()
    public var autoCheckUpdates: Bool = true
    public var rulesTestMode: Bool = false
    public var fallbackRuleAction: String = "proxy"
    public var collapsedSubGroups: Set<String> = []
    public var expandedRuleIds: Set<String> = []
    public var lanDisabledIds: Set<String> = []
    public var dnsMode: String = "auto"
    public var customRelayServer: String = ""
    public var isBackupBusy: Bool = false
    public var backupStatusNotice: String? = nil

    public var feedbackScreenshots: [String] = []
    public var aboutUpdateStatus: String? = nil
    public var sidebarToggleNonce: Int = 0
    public let nearbyState = NearbyPairState()
    public let wave2b = V1Wave2BState()

    public init() {
        var caps: [String: Bool] = [:]
        for cap in OpenAccessCatalog.capabilities {
            caps[cap.id] = (cap.level != "high")
        }
        self.capabilityEnabled = caps
    }
}
