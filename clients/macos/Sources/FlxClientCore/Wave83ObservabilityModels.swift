// SPDX-License-Identifier: Apache-2.0

import Foundation

/// On-demand L1 multiplexed tunnel observability snapshot returned by `l1.observability`.
/// Gracefully supports both flat snake_case keys and grouped sub-object shapes while
/// safely degrading to hidden (`shouldDisplaySummaryStrip == false`) when `activeTunnels == 0`
/// or when an older daemon does not expose `l1.observability`.
public struct L1ObservabilitySnapshot: FlxTestEquatable {
    public let activeTunnels: Int
    public let upBps: UInt64
    public let downBps: UInt64
    public let dnsCacheHitRatePct: Double?

    /// Strictly visible ONLY when at least 1 multiplexed L1 tunnel is active (zero noise at idle).
    public var shouldDisplaySummaryStrip: Bool {
        activeTunnels > 0
    }

    public init(
        activeTunnels: Int,
        upBps: UInt64 = 0,
        downBps: UInt64 = 0,
        dnsCacheHitRatePct: Double? = nil
    ) {
        self.activeTunnels = max(0, activeTunnels)
        self.upBps = upBps
        self.downBps = downBps
        if let pct = dnsCacheHitRatePct, pct.isFinite {
            self.dnsCacheHitRatePct = min(100.0, max(0.0, pct))
        } else {
            self.dnsCacheHitRatePct = nil
        }
    }

    /// Format a compact monochrome summary strip line using localized templates and tabular digits.
    /// Returns `nil` when `activeTunnels == 0`.
    @MainActor
    public func formattedSummaryLine(localeStore: GlobalLocaleStore) -> String? {
        guard shouldDisplaySummaryStrip else { return nil }
        let up = TrafficFormatter.formatSpeed(upBps)
        let down = TrafficFormatter.formatSpeed(downBps)
        if let pctText = formattedDnsHitRateText {
            return localeStore.ui(
                "liveconn.tunnel_summary",
                params: [
                    "count": "\(activeTunnels)",
                    "up": up,
                    "down": down,
                    "dns": pctText
                ]
            )
        }
        return localeStore.ui(
            "liveconn.tunnel_summary_no_dns",
            params: [
                "count": "\(activeTunnels)",
                "up": up,
                "down": down
            ]
        )
    }

    /// Formatted integer/one-decimal percentage string (e.g. `"92%"` or `"92.5%"`), nil if unavailable.
    public var formattedDnsHitRateText: String? {
        guard let pct = dnsCacheHitRatePct, pct.isFinite else { return nil }
        let clamped = min(100.0, max(0.0, pct))
        let rounded = clamped.rounded()
        if abs(clamped - rounded) < 0.05 {
            return "\(Int(rounded))%"
        }
        return String(format: "%.1f%%", clamped)
    }

    /// Forward-compatible, fail-safe decoder over `ResponseEnvelope.facts`.
    /// Returns `nil` for empty or unrecognized legacy payloads so older daemons degrade silently.
    @inline(never)
    public static func decode(from facts: JSONValue) -> L1ObservabilitySnapshot? {
        guard case .object(let root) = facts, !root.isEmpty else { return nil }

        let tunnelsObj = root["tunnels"] ?? root["mux_tunnels"] ?? root["flx_sock"]
        let trafficObj = root["throughput"] ?? root["traffic"] ?? root["bandwidth"]
        let connectionsObj = root["connections"]
        let dnsObj = root["dns_cache"] ?? root["dns"]

        let parsedActiveTunnels = extractActiveTunnels(root: root, tunnelsObj: tunnelsObj)
        let parsedUp = extractUInt64(
            from: [root, trafficObj, connectionsObj, tunnelsObj],
            keys: ["up_bps", "tx_bps", "upload_bps", "egress_bps"]
        )
        let parsedDown = extractUInt64(
            from: [root, trafficObj, connectionsObj, tunnelsObj],
            keys: ["down_bps", "rx_bps", "download_bps", "ingress_bps"]
        )
        let parsedDnsPct = extractDnsHitRatePct(root: root, dnsObj: dnsObj)

        guard parsedActiveTunnels != nil || parsedUp != nil || parsedDown != nil || parsedDnsPct != nil else {
            return nil
        }

        return L1ObservabilitySnapshot(
            activeTunnels: parsedActiveTunnels ?? 0,
            upBps: parsedUp ?? 0,
            downBps: parsedDown ?? 0,
            dnsCacheHitRatePct: parsedDnsPct
        )
    }

    private static func extractActiveTunnels(root: [String: JSONValue], tunnelsObj: JSONValue?) -> Int? {
        if let direct = extractInt(
            from: [root],
            keys: ["active_tunnels", "active_mux_tunnels", "tunnel_count"]
        ) {
            return max(0, direct)
        }
        if let nested = extractInt(
            from: [tunnelsObj],
            keys: ["active_tunnels", "active_mux_tunnels", "active_count", "active", "tunnel_count", "count"]
        ) {
            return max(0, nested)
        }
        if case .array(let items) = tunnelsObj {
            let activeItems = items.filter { item in
                if let isActive = item["active"]?.boolValue { return isActive }
                if let state = item["state"]?.stringValue?.lowercased() {
                    return state == "active" || state == "open" || state == "connected"
                }
                return true
            }
            return activeItems.count
        }
        return nil
    }

    private static func extractDnsHitRatePct(root: [String: JSONValue], dnsObj: JSONValue?) -> Double? {
        if let pct = extractDouble(
            from: [root, dnsObj],
            keys: ["dns_cache_hit_rate_pct", "hit_rate_pct", "cache_hit_rate_pct", "dns_hit_rate_pct"]
        ) {
            return min(100.0, max(0.0, pct))
        }
        if let ratio = extractDouble(
            from: [root, dnsObj],
            keys: ["dns_cache_hit_rate", "hit_rate", "cache_hit_rate", "dns_hit_rate"]
        ) {
            let scaled = (ratio >= 0.0 && ratio <= 1.0) ? (ratio * 100.0) : ratio
            return min(100.0, max(0.0, scaled))
        }
        let hits = extractUInt64(from: [root, dnsObj], keys: ["dns_cache_hits", "cache_hits", "hits"])
        let misses = extractUInt64(from: [root, dnsObj], keys: ["dns_cache_misses", "cache_misses", "misses"])
        if let h = hits, let m = misses {
            let total = h &+ m
            if total > 0 {
                return min(100.0, max(0.0, (Double(h) * 100.0) / Double(total)))
            }
            return nil
        }
        return nil
    }

    private static func extractInt(from sources: [Any?], keys: [String]) -> Int? {
        for source in sources {
            for key in keys {
                if let val = lookupValue(in: source, key: key) {
                    if case .int(let i) = val { return Int(i) }
                    if case .double(let d) = val, d.isFinite { return Int(d.rounded()) }
                }
            }
        }
        return nil
    }

    private static func extractUInt64(from sources: [Any?], keys: [String]) -> UInt64? {
        for source in sources {
            for key in keys {
                if let val = lookupValue(in: source, key: key)?.uint64Value {
                    return val
                }
            }
        }
        return nil
    }

    private static func extractDouble(from sources: [Any?], keys: [String]) -> Double? {
        for source in sources {
            for key in keys {
                if let val = lookupValue(in: source, key: key) {
                    switch val {
                    case .double(let d) where d.isFinite: return d
                    case .int(let i): return Double(i)
                    default: break
                    }
                }
            }
        }
        return nil
    }

    private static func lookupValue(in source: Any?, key: String) -> JSONValue? {
        if let dict = source as? [String: JSONValue] {
            return dict[key]
        }
        if let jv = source as? JSONValue, case .object(let dict) = jv {
            return dict[key]
        }
        return nil
    }
}

/// Wave 83B optional L1 observability JSON-RPC 2.0 wrapper on `FlxRpcTransport`.
public extension FlxRpcTransport {
    func l1Observability(locale: String? = nil) async -> ResponseEnvelope {
        await call(method: "l1.observability", params: .object([:]), locale: locale)
    }
}
