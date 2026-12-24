// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 30A/B (`feedback.*`) & Wave 31A/B (`circle.*`, `group.*`, `route.active_exits`) RPC wrappers.
public extension FlxRpcTransport {
    @inline(__always)
    private func callW31(
        _ method: String,
        extra: [String: JSONValue] = [:],
        actorKind: String = "human",
        actorId: String = "macos",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await _flxCallActor(self, method, extra, actorKind: actorKind, actorId: actorId, trust: "trusted_user", locale: locale)
    }

    // MARK: - Wave 30B: Sovereign Feedback & Crash Notice

    func feedbackPreview(
        kind: FeedbackKind = .bug,
        summary: String,
        reproSteps: [String] = [],
        includeEnv: Bool = true,
        contactOptional: String? = nil,
        locale: String? = nil
    ) async -> ResponseEnvelope {
        var extra: [String: JSONValue] = [
            "kind": .string(kind.rawValue),
            "summary": .string(summary),
            "include_env": .bool(includeEnv)
        ]
        if !reproSteps.isEmpty { extra["repro_steps"] = .array(reproSteps.map(JSONValue.string)) }
        if let c = contactOptional?.trimmingCharacters(in: .whitespacesAndNewlines), !c.isEmpty {
            extra["contact_optional"] = .string(c)
        }
        return await callW31("feedback.preview", extra: extra, locale: locale)
    }

    func feedbackSubmit(
        channel: FeedbackChannel,
        userConsented: Bool,
        fromPendingCrash: Bool = false,
        kind: FeedbackKind = .bug,
        summary: String = "",
        reproSteps: [String] = [],
        includeEnv: Bool = true,
        contactOptional: String? = nil,
        clearPendingCrash: Bool? = nil,
        locale: String? = nil
    ) async -> ResponseEnvelope {
        var extra: [String: JSONValue] = [
            "channel": .string(channel.rawValue),
            "user_consented": .bool(userConsented),
            "from_pending_crash": .bool(fromPendingCrash)
        ]
        if !fromPendingCrash {
            extra["kind"] = .string(kind.rawValue)
            extra["summary"] = .string(summary)
            extra["include_env"] = .bool(includeEnv)
            if !reproSteps.isEmpty { extra["repro_steps"] = .array(reproSteps.map(JSONValue.string)) }
            if let c = contactOptional?.trimmingCharacters(in: .whitespacesAndNewlines), !c.isEmpty {
                extra["contact_optional"] = .string(c)
            }
        }
        if let clearPendingCrash { extra["clear_pending_crash"] = .bool(clearPendingCrash) }
        return await callW31("feedback.submit", extra: extra, locale: locale)
    }

    @inline(__always)
    func feedbackCrashPending(locale: String? = nil) async -> ResponseEnvelope {
        await callW31("feedback.crash_pending", locale: locale)
    }

    @inline(__always)
    func feedbackCrashDismiss(locale: String? = nil) async -> ResponseEnvelope {
        await callW31("feedback.crash_dismiss", locale: locale)
    }

    // MARK: - Wave 31B: Sovereign Multi-Circle Hard Isolation

    @inline(__always)
    func circleList(locale: String? = nil) async -> ResponseEnvelope {
        await callW31("circle.list", locale: locale)
    }

    @inline(__always)
    func circleCreate(circleId: String, displayName: String, locale: String? = nil) async -> ResponseEnvelope {
        await callW31("circle.create", extra: [
            "circle_id": .string(circleId),
            "display_name": .string(displayName)
        ], locale: locale)
    }

    @inline(__always)
    func circleToggle(circleId: String, enabled: Bool, locale: String? = nil) async -> ResponseEnvelope {
        await callW31("circle.toggle", extra: [
            "circle_id": .string(circleId),
            "enabled": .bool(enabled)
        ], locale: locale)
    }

    func circleSetVpnShare(
        circleId: String,
        mode: VpnShareMode,
        targetGroupId: String? = nil,
        locale: String? = nil
    ) async -> ResponseEnvelope {
        var extra: [String: JSONValue] = [
            "circle_id": .string(circleId),
            "mode": .string(mode.rawValue)
        ]
        if let gid = targetGroupId, !gid.isEmpty {
            extra["target_group_id"] = .string(gid)
        }
        return await callW31("circle.set_vpn_share", extra: extra, locale: locale)
    }

    // MARK: - Wave 31B: Custom Outbound Groups & Concurrent Active Exits

    @inline(__always)
    func groupList(locale: String? = nil) async -> ResponseEnvelope {
        await callW31("group.list", locale: locale)
    }

    @inline(__always)
    func groupUpsert(
        groupId: String,
        name: String,
        enabled: Bool = true,
        nodeIds: [String],
        strategy: OutboundGroupStrategy = .fastest,
        outagePolicy: OutagePolicy = .strictHold,
        bindings: [String] = [],
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await callW31("group.upsert", extra: [
            "group_id": .string(groupId),
            "name": .string(name),
            "enabled": .bool(enabled),
            "node_ids": .array(nodeIds.map(JSONValue.string)),
            "strategy": .string(strategy.rawValue),
            "outage_policy": .string(outagePolicy.rawValue),
            "bindings": .array(bindings.map(JSONValue.string))
        ], locale: locale)
    }

    @inline(__always)
    func groupToggle(groupId: String, enabled: Bool, locale: String? = nil) async -> ResponseEnvelope {
        await callW31("group.toggle", extra: [
            "group_id": .string(groupId),
            "enabled": .bool(enabled)
        ], locale: locale)
    }

    @inline(__always)
    func groupDelete(groupId: String, locale: String? = nil) async -> ResponseEnvelope {
        await callW31("group.delete", extra: ["group_id": .string(groupId)], locale: locale)
    }

    @inline(__always)
    func groupSelectPool(
        nodeIds: [String],
        strategy: OutboundGroupStrategy = .fastest,
        outagePolicy: OutagePolicy = .strictHold,
        enabled: Bool = true,
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await callW31("group.select_pool", extra: [
            "node_ids": .array(nodeIds.map(JSONValue.string)),
            "strategy": .string(strategy.rawValue),
            "outage_policy": .string(outagePolicy.rawValue),
            "enabled": .bool(enabled)
        ], locale: locale)
    }

    @inline(__always)
    func routeActiveExits(locale: String? = nil) async -> ResponseEnvelope {
        await callW31("route.active_exits", locale: locale)
    }
}
