// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 30B (Sanitized Feedback & Crash Banner) + Wave 31B (Multi-Circle Hard Isolation,
/// Custom Outbound Groups & Concurrent Active Exit Capsule) orchestration on `AppViewModel`.
@MainActor
public extension AppViewModel {
    // MARK: - Progressive Disclosure Computed Helpers

    var activeSelectedCircle: CircleItemView? {
        wave3031.circles.first { $0.circleId == wave3031.selectedCircleId } ?? wave3031.circles.first
    }

    var shouldShowCircleSwitcher: Bool {
        wave3031.circles.count > 1
    }

    var activeCircleMeshDevices: [UnifiedMeshDevice] {
        let cid = activeSelectedCircle?.circleId ?? "personal"
        if let scoped = wave3031.circlePeersByCircleId[cid] {
            return scoped.map { p in
                UnifiedMeshDevice(
                    id: p.id, name: p.identity.hostname, virtualIp: p.identity.virtualIp,
                    pubkeyFingerprint: p.identity.pubkeyFingerprint,
                    lifecycleState: p.linkTruth == .offline ? .disconnected : .connected,
                    linkTruth: p.linkTruth, lastRttMs: p.lastRttMs,
                    isOwnDevice: false, isTrustedRecord: false, meshRecord: p
                )
            }
        }
        return unifiedMeshDevices
    }

    var shouldShowConcurrentExitCapsule: Bool {
        let s = wave3031.activeExits
        return s.capsuleVisible || s.activeGroupCount > 1 || s.borrowedCircleCount > 0
    }

    var strictHoldOutageGroups: [ActiveExitGroupItem] {
        wave3031.activeExits.activeGroups.filter {
            $0.outagePolicy == .strictHold && $0.poolSize > 0 && $0.healthyCount == 0
        }
    }

    // MARK: - Wave 30B: Feedback & Pending Crash Notice

    func fetchPendingCrash() async {
        let env = await transport.feedbackCrashPending(locale: localeStore.requestedLocale)
        guard env.ok else { return }
        if env.facts["has_pending"]?.boolValue == true,
           let notice = CrashNoticeView(json: env.facts["notice"]) {
            wave3031.pendingCrashNotice = notice
            wave3031.pendingCrashPreview = FeedbackPreviewData(json: env.facts["preview"])
        } else {
            wave3031.pendingCrashNotice = nil
            wave3031.pendingCrashPreview = nil
        }
    }

    func dismissPendingCrash() async {
        let env = await transport.feedbackCrashDismiss(locale: localeStore.requestedLocale)
        lastEnvelope = env
        if env.ok {
            wave3031.pendingCrashNotice = nil
            wave3031.pendingCrashPreview = nil
        }
    }

    func openFeedbackSheet(fromPendingCrash: Bool = false) {
        wave3031.feedbackFromPendingCrash = fromPendingCrash
        wave3031.feedbackError = nil
        wave3031.lastFeedbackOutcome = nil
        wave3031.feedbackPreview = fromPendingCrash ? wave3031.pendingCrashPreview : nil
        wave3031.isFeedbackSheetPresented = true
    }

    @discardableResult
    func loadFeedbackPreview(
        kind: FeedbackKind,
        summary: String,
        reproSteps: [String] = [],
        includeEnv: Bool = true,
        contactOptional: String? = nil
    ) async -> FeedbackPreviewData? {
        let trimmed = summary.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            wave3031.feedbackError = localeStore.ui("fb.err_empty")
            return nil
        }
        wave3031.isLoadingFeedbackPreview = true
        wave3031.feedbackError = nil
        defer { wave3031.isLoadingFeedbackPreview = false }
        let env = await transport.feedbackPreview(
            kind: kind, summary: trimmed, reproSteps: reproSteps,
            includeEnv: includeEnv, contactOptional: contactOptional,
            locale: localeStore.requestedLocale
        )
        lastEnvelope = env
        if env.ok, let preview = FeedbackPreviewData(json: env.facts["preview"]) {
            wave3031.feedbackPreview = preview
            return preview
        }
        wave3031.feedbackError = env.diagnostic ?? localeStore.renderEnvelopeMessage(env)
        return nil
    }

    @discardableResult
    func submitFeedback(
        channel: FeedbackChannel,
        userConsented: Bool,
        kind: FeedbackKind,
        summary: String,
        reproSteps: [String] = [],
        includeEnv: Bool = true,
        contactOptional: String? = nil
    ) async -> FeedbackSubmitOutcome? {
        guard userConsented else {
            wave3031.feedbackError = localeStore.ui("fb.err_consent")
            return nil
        }
        wave3031.isSubmittingFeedback = true
        wave3031.feedbackError = nil
        defer { wave3031.isSubmittingFeedback = false }

        let fromCrash = wave3031.feedbackFromPendingCrash
        let env = await transport.feedbackSubmit(
            channel: channel, userConsented: true, fromPendingCrash: fromCrash,
            kind: kind, summary: summary.trimmingCharacters(in: .whitespacesAndNewlines),
            reproSteps: reproSteps, includeEnv: includeEnv, contactOptional: contactOptional,
            clearPendingCrash: fromCrash ? true : nil, locale: localeStore.requestedLocale
        )
        lastEnvelope = env
        if env.ok, let outcome = FeedbackSubmitOutcome(facts: env.facts) {
            wave3031.lastFeedbackOutcome = outcome
            if outcome.pendingCrashCleared || fromCrash {
                wave3031.pendingCrashNotice = nil
                wave3031.pendingCrashPreview = nil
            }
            showToast(localeStore.ui("fb.sent_toast"), tone: .success, page: activePage, logToRuntime: true)
            return outcome
        }
        wave3031.feedbackError = env.diagnostic ?? localeStore.renderEnvelopeMessage(env)
        return nil
    }

    // MARK: - Wave 31B: Custom Outbound Groups & Multi-Select Pool

    func fetchOutboundGroups() async {
        let loc = localeStore.requestedLocale
        async let gEnv = transport.groupList(locale: loc)
        async let eEnv = transport.routeActiveExits(locale: loc)
        let (groupsRes, exitsRes) = await (gEnv, eEnv)
        if groupsRes.ok, let arr = groupsRes.facts["groups"]?.w31Array {
            wave3031.outboundGroups = arr.compactMap(OutboundGroupView.init(json:))
        }
        if exitsRes.ok {
            wave3031.activeExits = ActiveExitSummaryView(json: exitsRes.facts["active_exit_summary"])
        }
    }

    func fetchActiveExits() async {
        let env = await transport.routeActiveExits(locale: localeStore.requestedLocale)
        if env.ok {
            wave3031.activeExits = ActiveExitSummaryView(json: env.facts["active_exit_summary"])
        }
    }

    func toggleNodeMultiSelection(_ nodeName: String) {
        if wave3031.selectedNodeIdsForPool.contains(nodeName) {
            wave3031.selectedNodeIdsForPool.remove(nodeName)
        } else {
            wave3031.selectedNodeIdsForPool.insert(nodeName)
        }
    }

    func openGroupSheet(preselectedNodes: [String] = [], editing: OutboundGroupView? = nil) {
        wave3031.editingGroup = editing
        wave3031.draftGroupNodeIds = editing?.nodeIds ?? preselectedNodes
        wave3031.isGroupSheetPresented = true
    }

    @discardableResult
    func saveOutboundGroup(
        groupId: String? = nil,
        name: String,
        enabled: Bool = true,
        nodeIds: [String],
        strategy: OutboundGroupStrategy,
        outagePolicy: OutagePolicy,
        bindings: [String] = []
    ) async -> OutboundGroupView? {
        let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, !nodeIds.isEmpty else { return nil }
        wave3031.isMutatingGroup = true
        defer { wave3031.isMutatingGroup = false }
        let existingIds = Set(wave3031.outboundGroups.map(\.groupId))
        let gid = groupId ?? Wave3031Slug.makeSlug(from: trimmed, prefix: "grp", existing: existingIds)
        let env = await transport.groupUpsert(
            groupId: gid, name: trimmed, enabled: enabled, nodeIds: nodeIds,
            strategy: strategy, outagePolicy: outagePolicy, bindings: bindings,
            locale: localeStore.requestedLocale
        )
        lastEnvelope = env
        guard env.ok, let saved = OutboundGroupView(json: env.facts["group"]) else {
            showToast(env.diagnostic ?? localeStore.renderEnvelopeMessage(env), tone: .error, page: .connect, logToRuntime: true)
            return nil
        }
        wave3031.selectedNodeIdsForPool.removeAll()
        wave3031.isGroupSheetPresented = false
        await fetchOutboundGroups()
        showToast(localeStore.ui("w31.group_saved_toast", params: ["name": saved.name, "count": "\(saved.nodeIds.count)"]), tone: .success, page: .connect, logToRuntime: true)
        return saved
    }

    func addNode(_ nodeName: String, toGroup group: OutboundGroupView) async {
        var nextNodes = group.nodeIds
        if !nextNodes.contains(nodeName) { nextNodes.append(nodeName) }
        _ = await saveOutboundGroup(
            groupId: group.groupId, name: group.name, enabled: group.enabled,
            nodeIds: nextNodes, strategy: group.strategy,
            outagePolicy: group.outagePolicy, bindings: group.bindings
        )
    }

    @discardableResult
    func toggleOutboundGroup(groupId: String, enabled: Bool) async -> OutboundGroupView? {
        wave3031.isMutatingGroup = true
        defer { wave3031.isMutatingGroup = false }
        let env = await transport.groupToggle(groupId: groupId, enabled: enabled, locale: localeStore.requestedLocale)
        lastEnvelope = env
        guard env.ok, let updated = OutboundGroupView(json: env.facts["group"]) else {
            showToast(env.diagnostic ?? localeStore.renderEnvelopeMessage(env), tone: .error, page: .connect, logToRuntime: true)
            return nil
        }
        await fetchOutboundGroups()
        if !enabled {
            showToast(localeStore.ui("w31.group_paused_toast", params: ["name": updated.name]), tone: .info, page: .connect, logToRuntime: true)
        }
        return updated
    }

    @discardableResult
    func deleteOutboundGroup(groupId: String) async -> Bool {
        wave3031.isMutatingGroup = true
        defer { wave3031.isMutatingGroup = false }
        let env = await transport.groupDelete(groupId: groupId, locale: localeStore.requestedLocale)
        lastEnvelope = env
        guard env.ok else {
            showToast(env.diagnostic ?? localeStore.renderEnvelopeMessage(env), tone: .error, page: .connect, logToRuntime: true)
            return false
        }
        await fetchOutboundGroups()
        await fetchCircles()
        return true
    }

    func temporarilyFallbackGroupToDefault(groupId: String) async {
        guard let group = wave3031.outboundGroups.first(where: { $0.groupId == groupId }) else { return }
        _ = await saveOutboundGroup(
            groupId: group.groupId, name: group.name, enabled: group.enabled,
            nodeIds: group.nodeIds, strategy: group.strategy,
            outagePolicy: .fallbackDefault, bindings: group.bindings
        )
    }

    // MARK: - Wave 31B: Multi-Circle Hard Isolation & Per-Circle VPN Share

    func fetchCircles() async {
        let loc = localeStore.requestedLocale
        async let cEnv = transport.circleList(locale: loc)
        async let gEnv = transport.groupList(locale: loc)
        async let eEnv = transport.routeActiveExits(locale: loc)
        let (circlesRes, groupsRes, exitsRes) = await (cEnv, gEnv, eEnv)
        if circlesRes.ok, let arr = circlesRes.facts["circles"]?.w31Array {
            let parsed = arr.compactMap(CircleItemView.init(json:))
            wave3031.circles = parsed
            if !parsed.contains(where: { $0.circleId == wave3031.selectedCircleId }), let first = parsed.first {
                wave3031.selectedCircleId = first.circleId
            }
        }
        if groupsRes.ok, let arr = groupsRes.facts["groups"]?.w31Array {
            wave3031.outboundGroups = arr.compactMap(OutboundGroupView.init(json:))
        }
        if exitsRes.ok {
            wave3031.activeExits = ActiveExitSummaryView(json: exitsRes.facts["active_exit_summary"])
        }
    }

    @discardableResult
    func createCircle(displayName: String, circleId: String? = nil) async -> CircleItemView? {
        let trimmed = displayName.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }
        wave3031.isMutatingCircle = true
        defer { wave3031.isMutatingCircle = false }
        let existing = Set(wave3031.circles.map(\.circleId))
        let slug = circleId ?? Wave3031Slug.makeSlug(from: trimmed, prefix: "circle", existing: existing)
        let env = await transport.circleCreate(circleId: slug, displayName: trimmed, locale: localeStore.requestedLocale)
        lastEnvelope = env
        guard env.ok, let created = CircleItemView(json: env.facts["circle"]) else {
            showToast(env.diagnostic ?? localeStore.renderEnvelopeMessage(env), tone: .error, page: .devices, logToRuntime: true)
            return nil
        }
        wave3031.selectedCircleId = created.circleId
        wave3031.isNewCircleSheetPresented = false
        await fetchCircles()
        showToast(localeStore.ui("w31.circle_created_toast", params: ["name": created.displayName]), tone: .success, page: .devices, logToRuntime: true)
        return created
    }

    @discardableResult
    func setCircleVpnShare(
        circleId: String,
        mode: VpnShareMode,
        targetGroupId: String? = nil
    ) async -> CircleItemView? {
        wave3031.isMutatingCircle = true
        defer { wave3031.isMutatingCircle = false }
        let prev = wave3031.circles.first { $0.circleId == circleId }
        var resolvedGroupId = targetGroupId ?? prev?.vpnShareTargetGroupId ?? wave3031.outboundGroups.first(where: \.enabled)?.groupId ?? wave3031.outboundGroups.first?.groupId
        if mode != .disabled && (resolvedGroupId == nil || resolvedGroupId?.isEmpty == true) {
            let fallbackNodes = routableUserNodes.isEmpty ? [status?.selectedOutbound ?? "direct"] : Array(routableUserNodes.prefix(3).map(\.name))
            let defaultGrpEnv = await transport.groupUpsert(
                groupId: "default-shared-exit",
                name: localeStore.ui("w31.default_shared_group"),
                enabled: true,
                nodeIds: fallbackNodes,
                strategy: .fastest,
                outagePolicy: .strictHold,
                bindings: [],
                locale: localeStore.requestedLocale
            )
            if defaultGrpEnv.ok, let g = OutboundGroupView(json: defaultGrpEnv.facts["group"]) {
                resolvedGroupId = g.groupId
            }
        }
        let env = await transport.circleSetVpnShare(
            circleId: circleId, mode: mode,
            targetGroupId: mode == .disabled ? nil : resolvedGroupId,
            locale: localeStore.requestedLocale
        )
        lastEnvelope = env
        guard env.ok, let updated = CircleItemView(json: env.facts["circle"]) else {
            showToast(env.diagnostic ?? localeStore.renderEnvelopeMessage(env), tone: .error, page: .devices, logToRuntime: true)
            return nil
        }
        if mode != .disabled && prev?.isVpnShareEnabled != true {
            wave3031.vpnShareNoticeCircleId = circleId
        } else if mode == .disabled && wave3031.vpnShareNoticeCircleId == circleId {
            wave3031.vpnShareNoticeCircleId = nil
        }
        await fetchCircles()
        return updated
    }
}
