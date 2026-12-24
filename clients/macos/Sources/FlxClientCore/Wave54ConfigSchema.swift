// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Offline-ready mirror of the 20 authoritative `flx` specs (`4 L1 + 16 L3`) and pure bilingual
/// fuzzy palette search so `⌘K` stays `< 16ms` and 100% offline-capable.
public enum IcebergBuiltinSchema {
    private static var specTable: String { UiCopyCatalog.staticTable(0) }
    private static var actionTable: String { UiCopyCatalog.staticTable(1) }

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
        let q = _flxTrimLow(rawQuery)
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
            var haystack: [String] = [_flxLow(entry.id)]
            haystack.append(contentsOf: entry.keywords.map { _flxLow($0) })
            switch entry.kind {
            case .setting(let spec):
                haystack.append(_flxLow(spec.domain))
                haystack.append(localeStore.ui(spec.labelKey).lowercased())
                haystack.append(localeStore.ui(spec.descKey).lowercased())
            case .quickAction(_, _, let tk, let sk):
                haystack.append(localeStore.ui(tk).lowercased())
                haystack.append(localeStore.ui(sk).lowercased())
            }
            let joined = haystack.joined(separator: " ")
            guard tokens.allSatisfy({ joined.contains($0) }) else { continue }
            var score = 10
            if _flxLow(entry.id) == q || entry.keywords.contains(where: { _flxLow($0) == q }) { score += 100 }
            else if _flxLow(entry.id).contains(q) { score += 50 }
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
            if s == "system" { return localeStore.ui(_Uk.prefs_theme_system) }
            if s == "auto" { return localeStore.ui(_Uk.iceberg_val_auto) }
            return s
        case .null: return "—"
        default: return "…"
        }
    }
}
