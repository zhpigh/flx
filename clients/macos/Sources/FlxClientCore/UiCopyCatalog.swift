// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Human-friendly UI copy catalog (`en`, `zh-Hans`, `zh-Hant`, `ja`, `de`, `ar`).
/// Strictly zero emoji, zero engineering jargon on consumer surfaces, named `{var}` placeholders only.
public enum UiCopyCatalog {
    public static var allEnglishKeys: Set<String> {
        let base = Set(tables["en"]?.keys ?? Dictionary<String, String>().keys)
        return base
            .union(UiCopyCatalogWave11.allEnglishKeys)
            .union(UiCopyCatalogWave14.allEnglishKeys)
            .union(UiCopyCatalogWave15.allEnglishKeys)
    }

    public static func hasDirectTranslation(key: String, locale: String) -> Bool {
        if tables[locale]?[key] != nil {
            return true
        }
        return UiCopyCatalogIntl.hasKey(key, tag: locale)
            || UiCopyCatalogIntlWest.hasKey(key, tag: locale)
            || UiCopyCatalogWave11.hasKey(key, tag: locale)
            || UiCopyCatalogWave11Intl.hasKey(key, tag: locale)
            || UiCopyCatalogWave14.hasKey(key, tag: locale)
            || UiCopyCatalogWave14Intl.hasKey(key, tag: locale)
            || UiCopyCatalogWave15.hasKey(key, tag: locale)
            || UiCopyCatalogWave15Intl.hasKey(key, tag: locale)
    }

    public static func translate(
        key: String,
        chain: [String],
        params: [String: String] = [:]
    ) -> String {
        for tag in chain {
            if let table = tables[tag], let template = table[key] {
                return GlobalLocaleStore.interpolate(template, params: params)
            }
            if let intl = UiCopyCatalogIntl.translate(key: key, tag: tag, params: params) {
                return intl
            }
            if let west = UiCopyCatalogIntlWest.translate(key: key, tag: tag, params: params) {
                return west
            }
            if let w11 = UiCopyCatalogWave11.translate(key: key, tag: tag, params: params) {
                return w11
            }
            if let w11Intl = UiCopyCatalogWave11Intl.translate(key: key, tag: tag, params: params) {
                return w11Intl
            }
            if let w14 = UiCopyCatalogWave14.translate(key: key, tag: tag, params: params) {
                return w14
            }
            if let w14Intl = UiCopyCatalogWave14Intl.translate(key: key, tag: tag, params: params) {
                return w14Intl
            }
            if let w15 = UiCopyCatalogWave15.translate(key: key, tag: tag, params: params) {
                return w15
            }
            if let w15Intl = UiCopyCatalogWave15Intl.translate(key: key, tag: tag, params: params) {
                return w15Intl
            }
        }
        if let w11Fallback = UiCopyCatalogWave11.translate(key: key, tag: "en", params: params) {
            return w11Fallback
        }
        if let w14Fallback = UiCopyCatalogWave14.translate(key: key, tag: "en", params: params) {
            return w14Fallback
        }
        if let w15Fallback = UiCopyCatalogWave15.translate(key: key, tag: "en", params: params) {
            return w15Fallback
        }
        let fallback = tables["en"]?[key] ?? key
        return GlobalLocaleStore.interpolate(fallback, params: params)
    }

    private static let tables: [String: [String: String]] = [
        "en": [
            "app.title": "flx",
            "nav.connect": "Connect",
            "nav.nodes": "Nodes",
            "nav.mesh": "Mesh",
            "nav.ai": "AI",
            "nav.devices": "My Devices",
            "nav.settings": "Settings",
            "connect.filter_all": "All",
            "connect.filter_fastest": "Fastest",
            "connect.live_speed": "Live Speed",
            "connect.status_ready": "Ready",
            "connect.view_details": "View Details",
            "connect.hide_details": "Hide",
            "connect.tab_connections": "Connections",
            "connect.tab_rules": "Rules",
            "connect.tab_heal": "Repair",
            "connect.connections_empty": "No active connections",
            "connect.rules_smart": "Domestic traffic connects directly; international traffic routes through the active node.",
            "connect.rules_global": "All traffic routes through the currently selected node.",
            "connect.rules_direct": "All traffic connects directly without proxy forwarding.",
            "connect.rules_pin": "Loopback and local control channels always stay direct to prevent self-lockout.",
            "mesh.route_title": "Free-Flow Optimal Path",
            "mesh.route_probe_btn": "Test Path",
            "mesh.route_probing": "Testing...",
            "mesh.route_placeholder": "Target host, e.g. example.com:443",
            "mesh.kind_direct": "Direct Connection",
            "mesh.kind_peer": "Via Paired Device",
            "mesh.kind_cascade": "Multi-Hop Relay",
            "mesh.kind_upstream": "Via Proxy Node",
            "mesh.kind_unreachable": "Unreachable",
            "ai.title": "AI Co-Governance",
            "ai.mcp_status": "AI Channel",
            "ai.mcp_ready": "Ready",
            "ai.active_leases": "Active Leases",
            "ai.isolated_proxies": "Isolated Exits",
            "ai.idle_summary": "No AI is using your network; ready for safe collaboration.",
            "ai.audit_title": "Recent Activity",
            "ai.safety_title": "Collaboration & Safety",
            "ai.safety_subtitle": "Control how AI agents cooperate with your local network.",
            "ai.guard_pin": "Anti-Self-Lockout Pin",
            "ai.guard_pin_desc": "Loopback and local control channels stay permanently direct.",
            "ai.guard_ttl": "Ephemeral TTL Overlay",
            "ai.guard_ttl_desc": "AI proxy leases expire automatically without altering your profile.",
            "ai.guard_preempt": "Human First, Instant Takeover",
            "ai.guard_preempt_desc": "Your manual actions immediately override any AI lease.",
            "ai.emergency_takeover": "Emergency Takeover All Proxies",
            "inspector.toggle_help": "Toggle right detail inspector",
            "inspector.node_details": "Node Details",
            "inspector.protocol": "Protocol",
            "inspector.group": "Group",
            "inspector.server": "Server",
            "inspector.latency": "Latency",
            "inspector.active_conns": "Connections",
            "status.connected": "Connected",
            "status.disconnected": "Not Connected",
            "status.reconnecting": "Connecting...",
            "status.offline": "Service Offline",
            "mode.rule": "Rule",
            "mode.global": "Global",
            "mode.direct": "Direct",
            "mode.summary.rule": "Rule · Auto split",
            "mode.summary.global": "Global · All via proxy",
            "mode.summary.direct": "Direct · No proxy",
            "help.mode.rule": "Automatically routes domestic traffic direct and restricted destinations via proxy.",
            "help.mode.global": "Routes all network traffic through the currently selected node.",
            "help.mode.direct": "Pauses proxy forwarding so all traffic connects directly.",
            "help.master_switch": "Turn full-app acceleration on or off; restores your network automatically when off.",
            "help.speed_test": "Concurrently measures connection latency for all nodes.",
            "help.group_test": "Test latency for all nodes in this group.",
            "help.share_egress": "Allows paired devices to borrow this Mac's connection when they cannot reach the internet.",
            "connect.routing_mode": "Routing Mode",
            "action.speed_test": "Test Speed",
            "action.testing": "Testing...",
            "action.add": "Add",
            "nodes.default_group": "Manual Import",
            "nodes.search_placeholder": "Search nodes...",
            "nodes.timeout": "Timeout",
            "nodes.empty_title": "Ready to Connect",
            "nodes.empty_hint": "Paste a subscription link or node to get connected effortlessly",
            "nodes.empty_cta": "Add Subscription or Node",
            "nodes.ctx_test": "Test Latency",
            "nodes.ctx_delete": "Delete Node",
            "nodes.menubar_empty": "Add a node in the main window to quick-switch here.",
            "ai.banner": "AI is using a temporary proxy",
            "ai.takeover": "Take Over",
            "tx.banner": "Confirm network change?",
            "tx.confirm": "Confirm",
            "tx.cancel": "Cancel",
            "add.title": "Add Subscription or Node",
            "add.subtitle": "Paste a subscription URL, node link, or config.",
            "add.paste_clipboard": "Paste from Clipboard",
            "add.submit": "Add",
            "add.adding": "Adding...",
            "add.cancel": "Cancel",
            "add.success": "Added {count} node(s)",
            "add.legacy_hint": "Legacy protocol detected; consider upgrading to VLESS, Hysteria2, or WireGuard.",
            "devices.title": "My Devices",
            "devices.paired_section": "Paired Devices",
            "devices.pair_btn": "Pair New Device",
            "devices.share_toggle": "Allow other devices to browse through this Mac",
            "devices.share_hint": "When another paired device loses internet, it can seamlessly use this connection.",
            "devices.online": "Online",
            "devices.connecting": "Connecting",
            "devices.offline": "Offline",
            "devices.empty_title": "No Paired Devices",
            "devices.empty_hint": "Pair your phone, computer, or router. As long as one device is online, all of them stay connected.",
            "pair.modal_title": "Pair New Device",
            "pair.scan_hint": "Scan this QR code on another device running flx",
            "pair.copy": "Copy Pairing Code",
            "pair.copied": "Copied",
            "pair.done": "Done",
            "pair.expires_in": "Valid for {secs}s",
            "settings.title": "Settings",
            "settings.general": "General",
            "settings.network": "Network",
            "prefs.theme": "Appearance",
            "prefs.theme.system": "System",
            "prefs.theme.light": "Light",
            "prefs.theme.dark": "Dark",
            "prefs.language": "Language",
            "prefs.language.follow_system": "Follow System ({lang})",
            "prefs.language.search": "Search 200 languages...",
            "prefs.language.no_match": "No matching language",
            "settings.advanced": "Advanced",
            "settings.heal_btn": "Repair Network",
            "settings.healing": "Checking...",
            "settings.heal_ok": "Network verified ({ms} ms)",
            "settings.heal_fail": "Check failed, please retry",
            "settings.local_proxy": "Local Proxy",
            "settings.sysproxy_state": "System Proxy",
            "settings.sysproxy_on": "Enabled",
            "settings.sysproxy_off": "Off",
            "settings.ai_section": "AI Activity & History",
            "settings.ai_none": "No active AI sessions",
            "settings.audit_empty": "No recent activity",
            "menubar.open_window": "Open Window",
            "menubar.quit": "Quit"
        ],
        "zh-Hans": [
            "app.title": "flx",
            "nav.connect": "连接",
            "nav.nodes": "节点",
            "nav.mesh": "畅联",
            "nav.ai": "AI",
            "nav.devices": "我的设备",
            "nav.settings": "设置",
            "connect.filter_all": "全部",
            "connect.filter_fastest": "速度优先",
            "connect.live_speed": "实时速率",
            "connect.status_ready": "已就绪",
            "connect.view_details": "查看详情",
            "connect.hide_details": "收起",
            "connect.tab_connections": "实时连接",
            "connect.tab_rules": "分流规则",
            "connect.tab_heal": "网络修复",
            "connect.connections_empty": "当前暂无活跃连接",
            "connect.rules_smart": "国内网站自动直连，海外访问经当前选中节点加速",
            "connect.rules_global": "全部网络请求均经当前选中节点转发",
            "connect.rules_direct": "全部流量直接连接，不经代理节点转发",
            "connect.rules_pin": "本机环回与控制通道始终保持直连保护，防止断网锁死",
            "mesh.route_title": "自由畅联 · 最优路径",
            "mesh.route_probe_btn": "测探路径",
            "mesh.route_probing": "测探中...",
            "mesh.route_placeholder": "输入目标地址，如 example.com:443",
            "mesh.kind_direct": "本机直连",
            "mesh.kind_peer": "经配对设备借道",
            "mesh.kind_cascade": "多跳级联畅联",
            "mesh.kind_upstream": "经加速节点",
            "mesh.kind_unreachable": "当前不可达",
            "ai.title": "AI 协作",
            "ai.mcp_status": "AI 协作通道",
            "ai.mcp_ready": "就绪",
            "ai.active_leases": "临时租约",
            "ai.isolated_proxies": "隔离出口",
            "ai.idle_summary": "当前无 AI 占用网络，随时可安全协作",
            "ai.audit_title": "最近操作记录",
            "ai.safety_title": "协作与安全",
            "ai.safety_subtitle": "控制 AI 与本机网络的协作方式及安全红线。",
            "ai.guard_pin": "防断网自锁保护",
            "ai.guard_pin_desc": "本地环回与控制通道永久直连，绝不被 AI 规则阻断。",
            "ai.guard_ttl": "临时租约自动过期",
            "ai.guard_ttl_desc": "AI 代理策略仅存于临时覆盖层，绝不改写你的永久配置。",
            "ai.guard_preempt": "人类优先，随时接管",
            "ai.guard_preempt_desc": "你随时可以一键接管，立即中止所有 AI 临时代理。",
            "ai.emergency_takeover": "紧急接管全部代理",
            "inspector.toggle_help": "展开或收起右侧明细抽屉",
            "inspector.node_details": "节点明细",
            "inspector.protocol": "协议",
            "inspector.group": "分组",
            "inspector.server": "服务器",
            "inspector.latency": "延迟",
            "inspector.active_conns": "活跃连接",
            "status.connected": "已连接",
            "status.disconnected": "未连接",
            "status.reconnecting": "连接中...",
            "status.offline": "服务未启动",
            "mode.rule": "规则",
            "mode.global": "全局",
            "mode.direct": "直连",
            "mode.summary.rule": "规则模式自动分流",
            "mode.summary.global": "全局模式全部走代理",
            "mode.summary.direct": "直连模式不经代理",
            "help.mode.rule": "按分流规则自动判断：常见直连流量直接访问，海外或受限目标自动走代理",
            "help.mode.global": "所有网络流量全部经过当前选中的节点",
            "help.mode.direct": "暂停代理，全部流量直接通过本机网络访问",
            "help.master_switch": "一键开启或关闭全应用加速，关闭后自动还原网络",
            "help.speed_test": "并发测试所有节点的连接延迟",
            "help.group_test": "测试该分组所有节点的延迟",
            "help.share_egress": "开启后，已配对的手机/电脑无法直连外网时将自动借用本机网络",
            "connect.routing_mode": "路由模式",
            "action.speed_test": "测速",
            "action.testing": "测速中...",
            "action.add": "添加",
            "nodes.default_group": "手动导入",
            "nodes.search_placeholder": "搜索节点...",
            "nodes.timeout": "超时",
            "nodes.empty_title": "准备就绪",
            "nodes.empty_hint": "粘贴订阅链接或节点，即可开启自由畅联",
            "nodes.empty_cta": "添加订阅或节点",
            "nodes.ctx_test": "测试延迟",
            "nodes.ctx_delete": "删除节点",
            "nodes.menubar_empty": "在主窗口添加节点后，可在此一键切换",
            "ai.banner": "AI 正在使用临时代理",
            "ai.takeover": "一键接管",
            "tx.banner": "确认此次网络切换？",
            "tx.confirm": "确认",
            "tx.cancel": "取消",
            "add.title": "添加订阅或节点",
            "add.subtitle": "粘贴订阅链接、节点链接或配置内容",
            "add.paste_clipboard": "从剪贴板粘贴",
            "add.submit": "添加",
            "add.adding": "正在添加...",
            "add.cancel": "取消",
            "add.success": "已添加 {count} 个节点",
            "add.legacy_hint": "包含旧版协议节点，建议优先使用 VLESS、Hysteria2 或 WireGuard。",
            "devices.title": "我的设备",
            "devices.paired_section": "已配对设备",
            "devices.pair_btn": "配对新设备",
            "devices.share_toggle": "允许其他设备通过本机上网",
            "devices.share_hint": "其他已配对设备无法直接联网时，将自动借用本机网络。",
            "devices.online": "在线",
            "devices.connecting": "连接中",
            "devices.offline": "离线",
            "devices.empty_title": "暂无已配对设备",
            "devices.empty_hint": "配对你的手机、电脑或路由器后，只要有一台能连外网，所有设备自动畅通",
            "pair.modal_title": "配对新设备",
            "pair.scan_hint": "在另一台装有 flx 的设备上扫码配对",
            "pair.copy": "复制配对码",
            "pair.copied": "已复制",
            "pair.done": "完成",
            "pair.expires_in": "有效期剩余 {secs} 秒",
            "settings.title": "设置",
            "settings.general": "通用",
            "settings.network": "网络",
            "prefs.theme": "外观",
            "prefs.theme.system": "系统",
            "prefs.theme.light": "浅色",
            "prefs.theme.dark": "深色",
            "prefs.language": "语言",
            "prefs.language.follow_system": "跟随系统（{lang}）",
            "prefs.language.search": "搜索全球 200 种语言...",
            "prefs.language.no_match": "未找到匹配语言",
            "settings.advanced": "高级",
            "settings.heal_btn": "一键修复网络",
            "settings.healing": "正在检测...",
            "settings.heal_ok": "网络已验证畅通（{ms} ms）",
            "settings.heal_fail": "网络检测未通过，请重试",
            "settings.local_proxy": "本地代理端口",
            "settings.sysproxy_state": "系统代理",
            "settings.sysproxy_on": "已开启",
            "settings.sysproxy_off": "未开启",
            "settings.ai_section": "AI 协作与操作记录",
            "settings.ai_none": "当前无 AI 临时会话",
            "settings.audit_empty": "暂无最近操作记录",
            "menubar.open_window": "打开主窗口",
            "menubar.quit": "退出"
        ]
    ]
}
