// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Offline-ready mirror of the 20 authoritative `flx` specs (`4 L1 + 16 L3`) and pure bilingual
/// fuzzy palette search so `⌘K` stays `< 16ms` and 100% offline-capable.
public enum IcebergBuiltinSchema {
    private static func row(_ k: String, _ dom: String, _ t: IcebergTier, _ vt: IcebergValueType, _ ev: [String], _ lo: Double?, _ hi: Double?, _ def: JSONValue, _ r: IcebergRiskLevel, _ cw: UInt32, _ kw: [String]) -> IcebergCapabilitySpec {
        IcebergCapabilitySpec(key: k, domain: dom, tier: t, valueType: vt, enumValues: ev, min: lo, max: hi, defaultValue: def, riskLevel: r, confirmWindowSec: cw, labelKey: "flx.cfg.\(k).label", descKey: "flx.cfg.\(k).desc", keywords: kw)
    }

    public static let flxSpecs: [IcebergCapabilitySpec] = [
        row("general.language", "general", .L1, .enum, ["system", "zh-CN", "zh-TW", "en", "ja", "ko", "fr", "de", "es", "pt", "ru", "ar", "hi"], nil, nil, .string("system"), .R0, 0, ["language", "locale", "语言", "中文", "英文", "yy"]),
        row("general.theme", "general", .L1, .enum, ["system", "light", "dark"], nil, nil, .string("system"), .R0, 0, ["theme", "appearance", "dark", "light", "主题", "外观", "深色", "浅色", "zt"]),
        row("routing.mode", "routing", .L1, .enum, ["rule", "global", "direct"], nil, nil, .string("rule"), .R1, 0, ["mode", "routing", "rule", "global", "direct", "模式", "分流", "全局", "直连", "ms"]),
        row("routing.exit_outbound", "routing", .L1, .string, [], nil, nil, .string("auto"), .R2, 15, ["exit_outbound", "outbound", "node", "proxy", "出口", "节点", "代理出口", "ck"]),
        row("inbound.mixed_port", "inbound", .L3, .int, [], 1024, 65535, .int(7890), .R2, 0, ["mixed_port", "port", "listen", "inbound", "端口", "监听端口", "混合端口", "dk"]),
        row("capture.tun_enabled", "capture", .L3, .bool, [], nil, nil, .bool(false), .R2, 0, ["tun_enabled", "tun", "capture", "虚拟网卡", "透明代理", "wk"]),
        row("safety.kill_switch", "safety", .L3, .bool, [], nil, nil, .bool(true), .R3, 0, ["kill_switch", "killswitch", "safety", "断网保护", "防泄漏", "熔断", "dw"]),
        row("dns.fake_ip", "dns", .L3, .bool, [], nil, nil, .bool(true), .R1, 0, ["fake_ip", "fakeip", "dns", "虚拟IP", "防污染", "fip"]),
        row("routing.sniffing", "routing", .L3, .bool, [], nil, nil, .bool(true), .R1, 0, ["sniffing", "sni", "tls", "http", "域名嗅探", "嗅探", "xt"]),
        row("routing.strict_hold", "routing", .L3, .bool, [], nil, nil, .bool(true), .R2, 0, ["strict_hold", "outage", "hold", "严格锁定", "防逃逸", "断连保护", "sd"]),
        row("dns.fallback_enabled", "dns", .L3, .bool, [], nil, nil, .bool(true), .R1, 0, ["dns_fallback_enabled", "dns", "fallback", "备用DNS", "DNS回退", "ht"]),
        row("routing.auto_update_geo", "routing", .L3, .bool, [], nil, nil, .bool(true), .R0, 0, ["auto_update_geo", "geoip", "geosite", "geo", "规则自动更新", "地理库", "gx"]),
        row("routing.geo_update_interval_hours", "routing", .L3, .int, [], 1, 168, .int(24), .R0, 0, ["geo_update_interval_hours", "geo", "interval", "更新间隔", "规则周期"]),
        row("dns.cache_ttl_secs", "dns", .L3, .int, [], 30, 3600, .int(300), .R0, 0, ["dns_cache_ttl_secs", "dns", "cache", "DNS缓存", "缓存时间"]),
        row("dns.ipv6_enabled", "dns", .L3, .bool, [], nil, nil, .bool(false), .R1, 0, ["dns_ipv6_enabled", "ipv6", "aaaa", "dns", "双栈"]),
        row("heal.auto_failover", "heal", .L3, .bool, [], nil, nil, .bool(true), .R1, 0, ["auto_failover", "failover", "heal", "自愈", "故障转移", "自动切换"]),
        row("heal.probe_timeout_ms", "heal", .L3, .int, [], 200, 10000, .int(1500), .R0, 0, ["probe_timeout_ms", "probe", "timeout", "heal", "探测超时", "测速超时"]),
        row("inbound.idle_timeout_secs", "inbound", .L3, .int, [], 15, 3600, .int(120), .R0, 0, ["idle_timeout_secs", "idle", "timeout", "inbound", "空闲超时", "连接回收"]),
        row("privacy.wifi_guard_enabled", "privacy", .L3, .bool, [], nil, nil, .bool(true), .R1, 0, ["wifi_guard_enabled", "wifi", "guard", "privacy", "Wi-Fi护盾", "公共网络"]),
        row("safety.deadman_window_sec", "safety", .L3, .int, [], 5, 60, .int(15), .R2, 0, ["deadman_window_sec", "deadman", "rollback", "safety", "防失联", "回滚倒计时"])
    ]

    public static var defaultEffective: [String: JSONValue] {
        var out: [String: JSONValue] = [:]
        for s in flxSpecs { out[s.key] = s.defaultValue }
        return out
    }

    public static let proxyRoutingSpecKeys: Set<String> = [
        "inbound.mixed_port",
        "capture.tun_enabled",
        "routing.sniffing",
        "routing.strict_hold",
        "dns.fake_ip"
    ]

    public static let quickActions: [IcebergPaletteEntry] = [
        IcebergPaletteEntry(
            id: "action.cycle_theme",
            kind: .quickAction(id: "action.cycle_theme", icon: "circle.lefthalf.filled", titleKey: "iceberg.action.cycle_theme", subtitleKey: "iceberg.nav.general"),
            keywords: ["theme", "dark", "light", "appearance", "深色", "浅色", "外观", "主题"]
        ),
        IcebergPaletteEntry(
            id: "action.sync_prefs_other_apps",
            kind: .quickAction(id: "action.sync_prefs_other_apps", icon: "arrow.triangle.2.circlepath.circle", titleKey: "iceberg.action.sync_others", subtitleKey: "iceberg.nav.general"),
            keywords: ["sync", "other", "apps", "appearance", "language", "同步", "其他软件", "外观", "语言"]
        ),
        IcebergPaletteEntry(
            id: "action.open_audit",
            kind: .quickAction(id: "action.open_audit", icon: "clock.arrow.circlepath", titleKey: "iceberg.adv.audit_log", subtitleKey: "settings.nav.activity_log"),
            keywords: ["audit", "log", "history", "time machine", "操作日志", "历史", "时间机器", "撤销"]
        ),
        IcebergPaletteEntry(
            id: "action.open_settings",
            kind: .quickAction(id: "action.open_settings", icon: "gearshape", titleKey: "nav.settings", subtitleKey: "iceberg.nav.general"),
            keywords: ["settings", "preferences", "设置", "偏好"]
        ),
        IcebergPaletteEntry(
            id: "action.reset_all",
            kind: .quickAction(id: "action.reset_all", icon: "arrow.counterclockwise", titleKey: "iceberg.l2.reset_all", subtitleKey: "iceberg.nav.advanced"),
            keywords: ["reset", "default", "restore", "恢复默认", "重置"]
        ),
        IcebergPaletteEntry(
            id: "action.open_live_connections",
            kind: .quickAction(id: "action.open_live_connections", icon: "arrow.left.arrow.right", titleKey: "liveconn.cmdk_open_title", subtitleKey: "liveconn.cmdk_group"),
            keywords: ["connections", "live", "traffic", "实时连接", "活跃连接", "连接列表", "sslj"]
        ),
        IcebergPaletteEntry(
            id: "action.close_all_connections",
            kind: .quickAction(id: "action.close_all_connections", icon: "xmark.circle", titleKey: "liveconn.cmdk_close_all_title", subtitleKey: "liveconn.cmdk_group"),
            keywords: ["close", "disconnect", "drop", "断开全部", "全部断开", "关闭连接", "dkqb"]
        ),
        IcebergPaletteEntry(
            id: "action.roam_network",
            kind: .quickAction(id: "action.roam_network", icon: "arrow.triangle.2.circlepath", titleKey: "liveconn.cmdk_roam_title", subtitleKey: "liveconn.cmdk_group"),
            keywords: ["roam", "reconnect", "refresh", "network", "漫游", "重连网络", "刷新网络", "my"]
        )
    ]

    @MainActor
    public static func filterPalette(
        specs: [IcebergCapabilitySpec],
        recentIds: [String],
        query rawQuery: String,
        localeStore: GlobalLocaleStore
    ) -> [IcebergPaletteEntry] {
        let q = _flxTrim(rawQuery).lowercased()
        let all = specs.map { IcebergPaletteEntry(id: $0.key, kind: .setting($0), keywords: $0.keywords) } + quickActions
        if q.isEmpty {
            let recentSet = Set(recentIds)
            var out: [IcebergPaletteEntry] = []
            for rid in recentIds {
                if let m = all.first(where: { $0.id == rid }) { out.append(m) }
            }
            for fallback in ["action.cycle_theme", "action.open_audit", "routing.mode"] where !recentSet.contains(fallback) {
                if let m = all.first(where: { $0.id == fallback }) { out.append(m) }
            }
            return out
        }
        let tokens = q.split(separator: " ").map(String.init)
        var scored: [(Int, IcebergPaletteEntry)] = []
        for entry in all {
            var haystack: [String] = [entry.id.lowercased()]
            haystack.append(contentsOf: entry.keywords.map { $0.lowercased() })
            switch entry.kind {
            case .setting(let spec):
                haystack.append(spec.domain.lowercased())
                haystack.append(localeStore.ui(spec.labelKey).lowercased())
                haystack.append(localeStore.ui(spec.descKey).lowercased())
            case .quickAction(_, _, let tk, let sk):
                haystack.append(localeStore.ui(tk).lowercased())
                haystack.append(localeStore.ui(sk).lowercased())
            }
            let joined = haystack.joined(separator: " ")
            guard tokens.allSatisfy({ joined.contains($0) }) else { continue }
            var score = 10
            if entry.id.lowercased() == q || entry.keywords.contains(where: { $0.lowercased() == q }) { score += 100 }
            else if entry.id.lowercased().contains(q) { score += 50 }
            else if haystack.contains(where: { $0.hasPrefix(q) }) { score += 30 }
            scored.append((score, entry))
        }
        scored.sort { lhs, rhs in lhs.0 != rhs.0 ? lhs.0 > rhs.0 : lhs.1.id < rhs.1.id }
        return scored.map(\.1)
    }

    @MainActor
    public static func formatValue(_ val: JSONValue, spec: IcebergCapabilitySpec?, localeStore: GlobalLocaleStore) -> String {
        switch val {
        case .bool(let b): return localeStore.ui(b ? "iceberg.val.on" : "iceberg.val.off")
        case .int(let i): return "\(i)"
        case .double(let d): return String(format: "%.0f", d)
        case .string(let s):
            if spec?.key == "routing.mode" { return localeStore.ui("mode.\(s)") }
            if spec?.key == "general.theme" { return localeStore.ui("prefs.theme.\(s)") }
            if s == "system" { return localeStore.ui("prefs.theme.system") }
            if s == "auto" { return localeStore.ui("iceberg.val.auto") }
            return s
        case .null: return "—"
        default: return "…"
        }
    }
}
