// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 30 (`feedback.*`) & Wave 31 (`circle.*`, `group.*`, `route.active_exits`) UDS/IPC RPC builders
/// for iOS App <-> `PacketTunnelProvider` (`handleAppMessage` -> `flx_engine_handle_rpc`).
public extension FlxIosRpcBuilder {
    private static func w31Human(_ extra: [String: Any] = [:]) -> [String: Any] {
        var base: [String: Any] = [
            "actor_kind": "human",
            "actor_id": "ios-app",
            "trust": "trusted_user"
        ]
        for (k, v) in extra { base[k] = v }
        return base
    }

    // MARK: - Wave 31 Multi-Circle Hard Isolation

    static func circleList(locale: String? = nil) -> String {
        requestJson(method: "circle.list", params: w31Human(), locale: locale)
    }

    static func circleCreate(circleId: String, displayName: String, locale: String? = nil) -> String {
        requestJson(
            method: "circle.create",
            params: w31Human(["circle_id": circleId, "display_name": displayName]),
            locale: locale
        )
    }

    static func circleToggle(circleId: String, enabled: Bool, locale: String? = nil) -> String {
        requestJson(
            method: "circle.toggle",
            params: w31Human(["circle_id": circleId, "enabled": enabled]),
            locale: locale
        )
    }

    static func circleSetVpnShare(
        circleId: String,
        mode: FlxVpnShareMode,
        targetGroupId: String? = nil,
        locale: String? = nil
    ) -> String {
        var extra: [String: Any] = ["circle_id": circleId, "mode": mode.rawValue]
        if let gid = targetGroupId, !gid.isEmpty { extra["target_group_id"] = gid }
        return requestJson(method: "circle.set_vpn_share", params: w31Human(extra), locale: locale)
    }

    static func circleAddBridge(
        srcCircle: String,
        srcPeer: String,
        dstCircle: String,
        dstPeer: String,
        dstPort: UInt16,
        locale: String? = nil
    ) -> String {
        requestJson(
            method: "circle.add_bridge",
            params: w31Human([
                "src_circle": srcCircle,
                "src_peer": srcPeer,
                "dst_circle": dstCircle,
                "dst_peer": dstPeer,
                "dst_port": Int(dstPort)
            ]),
            locale: locale
        )
    }

    // MARK: - Wave 31 Custom Outbound Groups & Concurrent Active Exits

    static func groupList(locale: String? = nil) -> String {
        requestJson(method: "group.list", params: w31Human(), locale: locale)
    }

    static func groupUpsert(_ group: FlxOutboundGroup, locale: String? = nil) -> String {
        requestJson(
            method: "group.upsert",
            params: w31Human([
                "group_id": group.groupId,
                "name": group.name,
                "enabled": group.enabled,
                "node_ids": group.nodeIds,
                "strategy": group.strategy.rawValue,
                "outage_policy": group.outagePolicy.rawValue,
                "bindings": group.bindings
            ]),
            locale: locale
        )
    }

    static func groupToggle(groupId: String, enabled: Bool, locale: String? = nil) -> String {
        requestJson(
            method: "group.toggle",
            params: w31Human(["group_id": groupId, "enabled": enabled]),
            locale: locale
        )
    }

    static func groupDelete(groupId: String, locale: String? = nil) -> String {
        requestJson(method: "group.delete", params: w31Human(["group_id": groupId]), locale: locale)
    }

    static func groupSelectPool(
        nodeIds: [String],
        strategy: FlxOutboundGroupStrategy = .fastest,
        outagePolicy: FlxOutagePolicy = .strictHold,
        enabled: Bool = true,
        locale: String? = nil
    ) -> String {
        requestJson(
            method: "group.select_pool",
            params: w31Human([
                "node_ids": nodeIds,
                "strategy": strategy.rawValue,
                "outage_policy": outagePolicy.rawValue,
                "enabled": enabled
            ]),
            locale: locale
        )
    }

    static func routeActiveExits(locale: String? = nil) -> String {
        requestJson(method: "route.active_exits", params: w31Human(), locale: locale)
    }

    // MARK: - Wave 30 Sovereign Feedback (Zero Silent Reporting)

    static func feedbackPreview(
        kind: FlxFeedbackKind = .bug,
        summary: String,
        reproSteps: [String] = [],
        includeEnv: Bool = true,
        locale: String? = nil
    ) -> String {
        var extra: [String: Any] = [
            "kind": kind.rawValue,
            "summary": summary,
            "include_env": includeEnv
        ]
        if !reproSteps.isEmpty { extra["repro_steps"] = reproSteps }
        return requestJson(method: "feedback.preview", params: w31Human(extra), locale: locale)
    }

    static func feedbackSubmit(
        channel: FlxFeedbackChannel,
        userConsented: Bool,
        kind: FlxFeedbackKind = .bug,
        summary: String,
        fromPendingCrash: Bool = false,
        locale: String? = nil
    ) -> String {
        requestJson(
            method: "feedback.submit",
            params: w31Human([
                "channel": channel.rawValue,
                "user_consented": userConsented,
                "from_pending_crash": fromPendingCrash,
                "kind": kind.rawValue,
                "summary": summary
            ]),
            locale: locale
        )
    }

    static func feedbackCrashPending(locale: String? = nil) -> String {
        requestJson(method: "feedback.crash_pending", params: w31Human(), locale: locale)
    }

    static func feedbackCrashDismiss(locale: String? = nil) -> String {
        requestJson(method: "feedback.crash_dismiss", params: w31Human(), locale: locale)
    }

    static func feedbackReportFriction(summary: String, locale: String? = nil) -> String {
        requestJson(
            method: "feedback.report_friction",
            params: w31Human(["summary": summary]),
            locale: locale
        )
    }
}

/// Consolidated ObservableObject store for iOS Wave 30 + Wave 31 state (lean footprint for <15 MB target).
public final class FlxIosWave3031Store: ObservableObject {
    @Published public var circles: [FlxCircle] = [.defaultPersonal]
    @Published public var selectedCircleId: String = "personal"
    @Published public var outboundGroups: [FlxOutboundGroup] = []
    @Published public var feedbackKind: FlxFeedbackKind = .bug {
        didSet {
            if feedbackKind != oldValue {
                feedbackPreview = nil
                feedbackUserConsented = false
            }
        }
    }
    @Published public var feedbackSummary: String = "" {
        didSet {
            if feedbackSummary != oldValue {
                feedbackPreview = nil
                feedbackUserConsented = false
            }
        }
    }
    @Published public var feedbackPreview: FlxFeedbackPreview?
    @Published public var feedbackUserConsented: Bool = false
    @Published public var lastFeedbackStatus: String = ""

    public init() {}

    public var shouldShowCircleSwitcher: Bool {
        FlxCircle.shouldShowSwitcher(circles: circles)
    }

    public var selectedCircle: FlxCircle {
        circles.first(where: { $0.circleId == selectedCircleId }) ?? circles.first ?? .defaultPersonal
    }

    public var activeExitSummary: FlxActiveExitSummary {
        FlxActiveExitSummary.compute(groups: outboundGroups, circles: circles)
    }

    @discardableResult
    public func createCircle(displayName: String) -> FlxCircle {
        let trimmed = displayName.trimmingCharacters(in: .whitespacesAndNewlines)
        let name = trimmed.isEmpty ? "Circle \(circles.count + 1)" : trimmed
        let slug = makeSlug(name, prefix: "circle", existing: Set(circles.map(\.circleId)))
        let nextSlot = (circles.map(\.subnetSlot).max() ?? 1) + 1
        let item = FlxCircle(circleId: slug, displayName: name, subnetSlot: nextSlot)
        circles.append(item)
        selectedCircleId = item.circleId
        return item
    }

    @discardableResult
    public func setCircleVpnShare(circleId: String, mode: FlxVpnShareMode, targetGroupId: String? = nil) -> Bool {
        guard let idx = circles.firstIndex(where: { $0.circleId == circleId }) else { return false }
        if mode == .disabled {
            circles[idx].vpnShareMode = .disabled
            circles[idx].vpnShareTargetGroupId = nil
            return true
        }
        let resolvedGid = (targetGroupId?.isEmpty == false ? targetGroupId : nil)
            ?? outboundGroups.first?.groupId
        guard let gid = resolvedGid, outboundGroups.contains(where: { $0.groupId == gid }) else {
            return false
        }
        circles[idx].vpnShareMode = mode
        circles[idx].vpnShareTargetGroupId = gid
        return true
    }

    @discardableResult
    public func upsertGroup(
        name: String,
        nodeIds: [String],
        strategy: FlxOutboundGroupStrategy = .fastest,
        outagePolicy: FlxOutagePolicy = .strictHold
    ) -> FlxOutboundGroup {
        let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
        let clean = trimmed.isEmpty ? "Pool \(outboundGroups.count + 1)" : trimmed
        let gid = makeSlug(clean, prefix: "grp", existing: Set(outboundGroups.map(\.groupId)))
        let grp = FlxOutboundGroup(
            groupId: gid, name: clean, nodeIds: nodeIds, strategy: strategy, outagePolicy: outagePolicy
        )
        outboundGroups.append(grp)
        return grp
    }

    public func toggleGroupEnabled(groupId: String) {
        guard let idx = outboundGroups.firstIndex(where: { $0.groupId == groupId }) else { return }
        outboundGroups[idx].enabled.toggle()
    }

    public func toggleGroupStrictHold(groupId: String) {
        guard let idx = outboundGroups.firstIndex(where: { $0.groupId == groupId }) else { return }
        outboundGroups[idx].outagePolicy = outboundGroups[idx].isStrictHold ? .fallbackDefault : .strictHold
    }

    public func deleteGroup(groupId: String) {
        outboundGroups.removeAll { $0.groupId == groupId }
        for idx in circles.indices where circles[idx].vpnShareTargetGroupId == groupId {
            circles[idx].vpnShareMode = .disabled
            circles[idx].vpnShareTargetGroupId = nil
        }
    }

    @discardableResult
    public func generateFeedbackPreview(knownHosts: [String] = [], locale: String = "en", theme: String = "system") -> FlxFeedbackPreview? {
        feedbackUserConsented = false
        let prev = FlxSovereignFeedbackSanitizer.buildPreview(
            kind: feedbackKind, rawSummary: feedbackSummary, locale: locale, theme: theme, knownHosts: knownHosts
        )
        feedbackPreview = prev
        lastFeedbackStatus = prev == nil ? "EmptySummary" : "Preview ready (\(prev!.id))"
        return prev
    }

    public func submitFeedback(channel: FlxFeedbackChannel) -> FlxFeedbackSubmitGateResult {
        let gate = FlxSovereignFeedbackSanitizer.evaluateConsentGate(
            userConsented: feedbackUserConsented, channel: channel, preview: feedbackPreview
        )
        switch gate {
        case .allowed(let ch):
            lastFeedbackStatus = "Submitted via \(ch.rawValue)"
        case .denied(let code):
            lastFeedbackStatus = code
        }
        return gate
    }

    private static let reservedSlugs: Set<String> = [
        "localhost", "local", "flx", "mesh", "default", "all", "any",
        "system", "admin", "root", "direct", "reject"
    ]

    private func makeSlug(_ raw: String, prefix: String, existing: Set<String>) -> String {
        let allowed = raw.lowercased().map { ch -> Character in
            (ch >= "a" && ch <= "z") || (ch >= "0" && ch <= "9") ? ch : "-"
        }
        let collapsed = String(allowed)
            .split(separator: "-")
            .joined(separator: "-")
        var base = (collapsed.isEmpty || Self.reservedSlugs.contains(collapsed))
            ? "\(prefix)-\(circles.count + outboundGroups.count + 1)"
            : String(collapsed.prefix(26))
        while base.hasSuffix("-") { base.removeLast() }
        if base.isEmpty || Self.reservedSlugs.contains(base) {
            base = "\(prefix)-\(circles.count + outboundGroups.count + 1)"
        }
        var candidate = base
        var n = 2
        while existing.contains(candidate) || Self.reservedSlugs.contains(candidate) {
            candidate = "\(String(base.prefix(24)))-\(n)"
            n += 1
        }
        return candidate
    }
}
