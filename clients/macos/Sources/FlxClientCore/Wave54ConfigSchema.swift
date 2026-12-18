// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Offline-ready mirror of the 20 authoritative `flx` specs (`4 L1 + 16 L3`) and pure bilingual
/// fuzzy palette search so `⌘K` stays `< 16ms` and 100% offline-capable.
public enum IcebergBuiltinSchema {
    private static let specTable: String = """
    general.language|general|L1|enum|system,zh-CN,zh-TW,en,ja,ko,fr,de,es,pt,ru,ar,hi|||s:system|R0|0|language,locale,语言,中文,英文,yy
    general.theme|general|L1|enum|system,light,dark|||s:system|R0|0|theme,appearance,dark,light,主题,外观,深色,浅色,zt
    routing.mode|routing|L1|enum|rule,global,direct|||s:rule|R1|0|mode,routing,rule,global,direct,模式,分流,全局,直连,ms
    routing.exit_outbound|routing|L1|string||||s:auto|R2|15|exit_outbound,outbound,node,proxy,出口,节点,代理出口,ck
    inbound.mixed_port|inbound|L3|int||1024|65535|i:7890|R2|0|mixed_port,port,listen,inbound,端口,监听端口,混合端口,dk
    capture.tun_enabled|capture|L3|bool||||b:0|R2|0|tun_enabled,tun,capture,虚拟网卡,透明代理,wk
    safety.kill_switch|safety|L3|bool||||b:1|R3|0|kill_switch,killswitch,safety,断网保护,防泄漏,熔断,dw
    dns.fake_ip|dns|L3|bool||||b:1|R1|0|fake_ip,fakeip,dns,虚拟IP,防污染,fip
    routing.sniffing|routing|L3|bool||||b:1|R1|0|sniffing,sni,tls,http,域名嗅探,嗅探,xt
    routing.strict_hold|routing|L3|bool||||b:1|R2|0|strict_hold,outage,hold,严格锁定,防逃逸,断连保护,sd
    dns.fallback_enabled|dns|L3|bool||||b:1|R1|0|dns_fallback_enabled,dns,fallback,备用DNS,DNS回退,ht
    routing.auto_update_geo|routing|L3|bool||||b:1|R0|0|auto_update_geo,geoip,geosite,geo,规则自动更新,地理库,gx
    routing.geo_update_interval_hours|routing|L3|int||1|168|i:24|R0|0|geo_update_interval_hours,geo,interval,更新间隔,规则周期
    dns.cache_ttl_secs|dns|L3|int||30|3600|i:300|R0|0|dns_cache_ttl_secs,dns,cache,DNS缓存,缓存时间
    dns.ipv6_enabled|dns|L3|bool||||b:0|R1|0|dns_ipv6_enabled,ipv6,aaaa,dns,双栈
    heal.auto_failover|heal|L3|bool||||b:1|R1|0|auto_failover,failover,heal,自愈,故障转移,自动切换
    heal.probe_timeout_ms|heal|L3|int||200|10000|i:1500|R0|0|probe_timeout_ms,probe,timeout,heal,探测超时,测速超时
    inbound.idle_timeout_secs|inbound|L3|int||15|3600|i:120|R0|0|idle_timeout_secs,idle,timeout,inbound,空闲超时,连接回收
    privacy.wifi_guard_enabled|privacy|L3|bool||||b:1|R1|0|wifi_guard_enabled,wifi,guard,privacy,Wi-Fi护盾,公共网络
    safety.deadman_window_sec|safety|L3|int||5|60|i:15|R2|0|deadman_window_sec,deadman,rollback,safety,防失联,回滚倒计时
    """

    private static let actionTable: String = """
    action.cycle_theme|circle.lefthalf.filled|iceberg.action.cycle_theme|iceberg.nav.general|theme,dark,light,appearance,深色,浅色,外观,主题
    action.sync_prefs_other_apps|arrow.triangle.2.circlepath.circle|iceberg.action.sync_others|iceberg.nav.general|sync,other,apps,appearance,language,同步,其他软件,外观,语言
    action.open_audit|clock.arrow.circlepath|iceberg.adv.audit_log|settings.nav.activity_log|audit,log,history,time machine,操作日志,历史,时间机器,撤销
    action.open_settings|gearshape|nav.settings|iceberg.nav.general|settings,preferences,设置,偏好
    action.reset_all|arrow.counterclockwise|iceberg.l2.reset_all|iceberg.nav.advanced|reset,default,restore,恢复默认,重置
    action.open_live_connections|arrow.left.arrow.right|liveconn.cmdk_open_title|liveconn.cmdk_group|connections,live,traffic,实时连接,活跃连接,连接列表,sslj
    action.close_all_connections|xmark.circle|liveconn.cmdk_close_all_title|liveconn.cmdk_group|close,disconnect,drop,断开全部,全部断开,关闭连接,dkqb
    action.roam_network|arrow.triangle.2.circlepath|liveconn.cmdk_roam_title|liveconn.cmdk_group|roam,reconnect,refresh,network,漫游,重连网络,刷新网络,my
    """

    private static func parseDef(_ raw: String) -> JSONValue {
        if raw.hasPrefix("b:") { return .bool(raw == "b:1") }
        if raw.hasPrefix("i:"), let n = Int64(raw.dropFirst(2)) { return .int(n) }
        return .string(raw.hasPrefix("s:") ? String(raw.dropFirst(2)) : raw)
    }

    public static let flxSpecs: [IcebergCapabilitySpec] = specTable.split(separator: "\n").compactMap { line in
        let c = line.split(separator: "|", omittingEmptySubsequences: false).map(String.init)
        guard c.count == 11, let tier = IcebergTier(rawValue: c[2]),
              let vt = IcebergValueType(rawValue: c[3]), let risk = IcebergRiskLevel(rawValue: c[8]) else { return nil }
        let k = c[0]
        let ev = c[4].isEmpty ? [] : c[4].split(separator: ",").map(String.init)
        let kw = c[10].isEmpty ? [] : c[10].split(separator: ",").map(String.init)
        return IcebergCapabilitySpec(
            key: k, domain: c[1], tier: tier, valueType: vt, enumValues: ev,
            min: Double(c[5]), max: Double(c[6]), defaultValue: parseDef(c[7]),
            riskLevel: risk, confirmWindowSec: UInt32(c[9]) ?? 0,
            labelKey: "flx.cfg.\(k).label", descKey: "flx.cfg.\(k).desc", keywords: kw
        )
    }

    public static var defaultEffective: [String: JSONValue] {
        var out: [String: JSONValue] = [:]
        for s in flxSpecs { out[s.key] = s.defaultValue }
        return out
    }

    public static let proxyRoutingSpecKeys: Set<String> = [
        "inbound.mixed_port", "capture.tun_enabled", "routing.sniffing", "routing.strict_hold", "dns.fake_ip"
    ]

    public static let quickActions: [IcebergPaletteEntry] = actionTable.split(separator: "\n").compactMap { line in
        let c = line.split(separator: "|", omittingEmptySubsequences: false).map(String.init)
        guard c.count == 5 else { return nil }
        return IcebergPaletteEntry(
            id: c[0],
            kind: .quickAction(id: c[0], icon: c[1], titleKey: c[2], subtitleKey: c[3]),
            keywords: c[4].split(separator: ",").map(String.init)
        )
    }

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
