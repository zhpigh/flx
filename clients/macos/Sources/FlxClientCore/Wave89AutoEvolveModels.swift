// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Single learned target entry returned by Wave 89B `route.evolve_status`.
public struct AutoEvolveRouteEntry: FlxJsonDecodable, FlxTestEquatable, Identifiable {
    public let target: String
    public let bestExit: String
    public let ladderTier: String
    public let ttfbMs: UInt64?
    public let lossBps: UInt32
    public let rstCount: UInt32

    public var id: String { "\(target)|\(bestExit)" }

    /// Strict zero-fake-0ms guard: only strictly positive TTFB renders as `"N ms"`; unmeasured or `0` renders `"—"`.
    public var formattedTtfbText: String {
        guard let ms = ttfbMs, ms > 0 else { return "—" }
        return "\(ms) ms"
    }

    public init(
        target: String,
        bestExit: String,
        ladderTier: String = "",
        ttfbMs: UInt64? = nil,
        lossBps: UInt32 = 0,
        rstCount: UInt32 = 0
    ) {
        self.target = target
        self.bestExit = bestExit
        self.ladderTier = ladderTier
        self.ttfbMs = (ttfbMs ?? 0) > 0 ? ttfbMs : nil
        self.lossBps = lossBps
        self.rstCount = rstCount
    }

    public init?(json: JSONValue) {
        guard let d = FlxJsonBox(json) else { return nil }
        let tgt = _flxTrim(d.str("target"))
        let exit = _flxTrim(d.str("best_exit"))
        guard !tgt.isEmpty, !exit.isEmpty else { return nil }
        self.target = tgt
        self.bestExit = exit
        self.ladderTier = _flxTrim(d.str("ladder_tier"))
        let rawTtfb = d.optU64("ttfb_ms")
        self.ttfbMs = (rawTtfb ?? 0) > 0 ? rawTtfb : nil
        self.lossBps = d.u32("loss_bps")
        self.rstCount = d.u32("rst_count")
    }
}

/// Snapshot decoded from Wave 89B `route.evolve_status`.
/// Degrades silently to `nil` on older daemons that do not expose `route.evolve_status`.
public struct AutoEvolveStatusSnapshot: FlxJsonDecodable, FlxTestEquatable {
    public static let maxDisplayedEntries = 3

    public let enabled: Bool
    public let entries: [AutoEvolveRouteEntry]

    public var shouldDisplayCard: Bool {
        enabled && !entries.isEmpty
    }

    public var displayedEntries: [AutoEvolveRouteEntry] {
        Array(entries.prefix(Self.maxDisplayedEntries))
    }

    public var overflowEntryCount: Int {
        max(0, entries.count - Self.maxDisplayedEntries)
    }

    public init(enabled: Bool, entries: [AutoEvolveRouteEntry]) {
        self.enabled = enabled
        self.entries = entries
    }

    public init?(json: JSONValue) {
        guard case .object(let root) = json, !root.isEmpty else { return nil }
        let payload = root["evolve"] ?? json
        guard let d = FlxJsonBox(payload) else { return nil }
        let listKey = payload["preferences"] != nil ? "preferences" : "entries"
        let hasEnabled = d.optBool("enabled") != nil
        let hasEntries = payload[listKey] != nil
        guard hasEnabled || hasEntries else { return nil }
        self.enabled = d.flag("enabled", true)
        self.entries = d.list(listKey, AutoEvolveRouteEntry.self)
    }
}

public extension FlxRpcTransport {
    /// Wave 89B auto-evolve observability probe (`route.evolve_status`).
    @inline(__always)
    func routeEvolveStatus(locale: String? = nil) async -> ResponseEnvelope {
        await _flxCallEmpty(self, "route.evolve_status", locale: locale)
    }

    /// Wave 89B one-click auto-evolve learning reset (`route.evolve_reset`).
    @inline(__always)
    func routeEvolveReset(locale: String? = nil) async -> ResponseEnvelope {
        await _flxCallActor(self, "route.evolve_reset", [:], reason: "macos auto-evolve reset", locale: locale)
    }
}

@MainActor
public extension AppViewModel {
    /// Silently refreshes Wave 89B auto-evolve status (`route.evolve_status`).
    /// Never mutates `lastEnvelope` or surfaces toasts/errors on older daemons.
    @inline(never)
    func refreshAutoEvolveStatus() async {
        let env = await transport.routeEvolveStatus(locale: localeStore.requestedLocale)
        autoEvolveStatus = env.ok ? AutoEvolveStatusSnapshot(json: env.facts) : nil
    }

    /// One-click reset of learned auto-evolve routing entries (`route.evolve_reset`).
    /// Degrades silently on older daemons returning `NOT_FOUND`.
    @discardableResult
    @inline(never)
    func resetAutoEvolveLearning() async -> Bool {
        guard !isResettingAutoEvolve else { return false }
        isResettingAutoEvolve = true
        defer { isResettingAutoEvolve = false }

        let env = await transport.routeEvolveReset(locale: localeStore.requestedLocale)
        if env.code == .notFound {
            autoEvolveStatus = nil
            return false
        }
        lastEnvelope = env
        guard env.ok else {
            let errText = localeStore.renderEnvelopeMessage(env)
            flashRuleFeedback(errText, isError: true)
            return false
        }
        autoEvolveStatus = AutoEvolveStatusSnapshot(
            enabled: autoEvolveStatus?.enabled ?? true,
            entries: []
        )
        flashRuleFeedback(localeStore.ui(_Uk.rules_evolve_reset_done), isError: false)
        return true
    }
}
