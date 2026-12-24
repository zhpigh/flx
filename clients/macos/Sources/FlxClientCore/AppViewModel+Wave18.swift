// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 18A orchestration on `AppViewModel`:
/// - Permanent 3-form pairing credential regeneration & first-time human approval (`pair.regenerate/pending/approve/reject`)
/// - 3-state sovereign mesh device lifecycle (`mesh.disconnect/reconnect/forget`)
/// - Sovereign subscription sharing (`mesh.sub_summaries/sub_sync_request/sub_sync_respond/sub_sync_revoke`)
/// - Read-only macOS firewall diagnosis & auto-recheck loop (`firewall.diagnose/recheck`)
@MainActor
public extension AppViewModel {
    /// Unified paired devices list combining Wave 18A `trustedPeers` with live `meshPeers` link metrics.
    var unifiedMeshDevices: [UnifiedMeshDevice] {
        let byId = Dictionary(uniqueKeysWithValues: meshPeers.map { ($0.id, $0) })
        var seen: Set<String> = []
        var result: [UnifiedMeshDevice] = trustedPeers.map { tp in
            seen.insert(tp.peerId)
            let live = byId[tp.peerId]
            let isOff = tp.lifecycleState == .disconnected
            return UnifiedMeshDevice(
                id: tp.peerId, name: tp.deviceName, virtualIp: tp.virtualIp,
                pubkeyFingerprint: tp.pubkeyFingerprint, lifecycleState: tp.lifecycleState,
                linkTruth: isOff ? .offline : (live?.linkTruth ?? .directVerified),
                lastRttMs: isOff ? nil : live?.lastRttMs,
                isOwnDevice: tp.isOwnDevice, isTrustedRecord: true, meshRecord: live
            )
        }
        for p in meshPeers where !seen.contains(p.id) {
            result.append(UnifiedMeshDevice(
                id: p.id, name: p.identity.hostname, virtualIp: p.identity.virtualIp,
                pubkeyFingerprint: p.identity.pubkeyFingerprint,
                lifecycleState: p.linkTruth == .offline ? .disconnected : .connected,
                linkTruth: p.linkTruth, lastRttMs: p.lastRttMs,
                isOwnDevice: false, isTrustedRecord: false, meshRecord: p
            ))
        }
        return result
    }

    // MARK: - Permanent Pairing Credential & First-Time Approval

    @inline(never)
    private func applyRegeneratePairEnv(_ env: ResponseEnvelope) {
        let safeEnv = env.redactingPairingUri()
        lastEnvelope = safeEnv
        if env.ok, let created = env.facts["credential"]?.decode(PairCreateResult.self) ?? env.facts.decode(PairCreateResult.self) {
            activePairSession = created; pairError = nil
            showToast(localeStore.ui(_Uk.pair_regenerated_toast), tone: .success, page: .devices, logToRuntime: true)
        } else {
            pairError = safeEnv.diagnostic ?? localeStore.renderEnvelopeMessage(safeEnv)
        }
    }

    func regeneratePairingCredential(relayUrl: String? = nil) async {
        let trimmed = _flxTrim(relayUrl ?? pairRelayInput)
        let effectiveRelay: String? = (trimmed.isEmpty || trimmed == "https://relay.flx.example") ? nil : trimmed
        isCreatingPair = true; pairCopied = false
        defer { isCreatingPair = false }
        let env = await transport.pairRegenerate(relayUrl: effectiveRelay, locale: localeStore.requestedLocale)
        applyRegeneratePairEnv(env)
    }

    func fetchPendingPairRequests() async {
        let env = await transport.pairPending(locale: localeStore.requestedLocale)
        if env.ok, let list = env.facts["pending"]?.decode([PendingPairRequest].self) {
            pendingPairRequests = list
        }
    }

    @discardableResult
    func approvePairRequest(_ request: PendingPairRequest, isOwnDevice: Bool = false) async -> TrustedPeerView? {
        await mutateTrustedPeer(
            method: "pair.approve",
            params: ["request_id": .string(request.requestId), "is_own_device": .bool(isOwnDevice)],
            reason: "macos approve pair request",
            toastKey: "devices.approved_toast",
            tone: .success,
            removePendingRequestId: request.requestId
        )
    }

    func rejectPairRequest(_ request: PendingPairRequest) async {
        isMutatingPeerLifecycle = true
        defer { isMutatingPeerLifecycle = false }
        let env = await transport.pairReject(requestId: request.requestId, locale: localeStore.requestedLocale)
        lastEnvelope = env
        if env.ok {
            pendingPairRequests.removeAll { $0.requestId == request.requestId }
            liquidError = nil
        } else {
            reportWave18Error(env, page: .devices, setLiquidError: true)
        }
    }

    // MARK: - 3-State Sovereign Mesh Device Lifecycle

    @discardableResult
    func disconnectTrustedPeer(peerId: String) async -> TrustedPeerView? {
        await mutateTrustedPeer(
            method: "mesh.disconnect", params: ["peer_id": .string(peerId)],
            reason: "macos disconnect trusted peer", toastKey: "devices.disconnected_toast", tone: .info
        )
    }

    @discardableResult
    func reconnectTrustedPeer(peerId: String) async -> TrustedPeerView? {
        await mutateTrustedPeer(
            method: "mesh.reconnect", params: ["peer_id": .string(peerId)],
            reason: "macos reconnect trusted peer", toastKey: "devices.reconnected_toast", tone: .success
        )
    }

    @inline(never)
    private func applyForgetTrustedPeer(_ env: ResponseEnvelope, peerId: String) -> Bool {
        lastEnvelope = env
        guard env.ok else { reportWave18Error(env, page: .devices, setLiquidError: true); return false }
        let name = trustedPeers.first { $0.peerId == peerId }?.deviceName
            ?? meshPeers.first { $0.id == peerId }?.identity.hostname ?? peerId
        trustedPeers.removeAll { $0.peerId == peerId }
        meshPeers.removeAll { $0.id == peerId }
        activeSubShareGrants.removeAll { $0.peerId == peerId }
        peerSubSummaries.removeAll { $0.peerId == peerId }
        liquidError = nil
        showToast(localeStore.ui(_Uk.devices_forgotten_toast, "device", name), tone: .info, page: .devices, logToRuntime: true)
        return true
    }

    @discardableResult
    func forgetTrustedPeer(peerId: String) async -> Bool {
        isMutatingPeerLifecycle = true
        defer { isMutatingPeerLifecycle = false }
        let env = await transport.meshForget(peerId: peerId, locale: localeStore.requestedLocale)
        guard applyForgetTrustedPeer(env, peerId: peerId) else { return false }
        await fetchDevicesCollections()
        return true
    }

    // MARK: - Sovereign Subscription Sharing

    func fetchPeerSubscriptionSummaries() async {
        let connected = trustedPeers.filter { $0.lifecycleState == .connected }
        guard !connected.isEmpty else {
            peerSubSummaries = []
            return
        }
        var items: [PeerSubSummaryItem] = []
        for peer in connected {
            let env = await transport.meshSubSummaries(peerId: peer.peerId, locale: localeStore.requestedLocale)
            if env.ok, let summaries = env.facts["summaries"]?.decode([SubSummaryView].self) {
                items.append(contentsOf: summaries.map { PeerSubSummaryItem(peerId: peer.peerId, peerName: peer.deviceName, summary: $0) })
            }
        }
        peerSubSummaries = items
    }

    @inline(never)
    private func applyPeerSubSyncRequest(_ env: ResponseEnvelope, group: String) -> SubShareRequestView? {
        lastEnvelope = env
        guard env.ok, let req = env.facts["request"]?.decode(SubShareRequestView.self) else {
            reportWave18Error(env, page: .connect, setLiquidError: false); return nil
        }
        if let grant = env.facts["delivery"]?.decode(SubShareDeliveryView.self)?.grant {
            upsertById(&activeSubShareGrants, item: grant)
            incomingSubShareRequests.removeAll { $0.requestId == req.requestId }
            showToast(localeStore.ui(_Uk.subs_share_synced_toast, "group", group), tone: .success, page: .connect, logToRuntime: true)
        } else {
            upsertById(&incomingSubShareRequests, item: req)
            showToast(localeStore.ui(_Uk.subs_share_requested_toast, "group", group), tone: .info, page: .connect, logToRuntime: true)
        }
        return req
    }

    @discardableResult
    func requestPeerSubscriptionSync(peerId: String, group: String, autoSync: Bool = false) async -> SubShareRequestView? {
        isMutatingSubShare = true
        defer { isMutatingSubShare = false }
        let env = await transport.meshSubSyncRequest(
            peerId: peerId, group: group, autoSync: autoSync, locale: localeStore.requestedLocale
        )
        guard let req = applyPeerSubSyncRequest(env, group: group) else { return nil }
        await fetchPeerSubscriptionSummaries()
        return req
    }

    @inline(never)
    private func applyRespondSubShare(_ env: ResponseEnvelope, requestId: String, mode: SubShareMode) -> SubShareDeliveryView? {
        lastEnvelope = env
        guard env.ok, let delivery = env.facts["delivery"]?.decode(SubShareDeliveryView.self) else {
            reportWave18Error(env, page: .connect, setLiquidError: false); return nil
        }
        incomingSubShareRequests.removeAll { $0.requestId == requestId }
        if let grant = delivery.grant { upsertById(&activeSubShareGrants, item: grant) }
        let key = mode == .reject ? "subs.share_rejected_toast" : "subs.share_approved_toast"
        showToast(localeStore.ui(key, "group", delivery.request.group), tone: mode == .reject ? .info : .success, page: .connect, logToRuntime: true)
        return delivery
    }

    @inline(never)
    private func applyRevokeSubShare(_ env: ResponseEnvelope, grantId: String) -> SubShareRevokeOutcome? {
        lastEnvelope = env
        guard env.ok, let outcome = env.facts["revocation"]?.decode(SubShareRevokeOutcome.self) else {
            reportWave18Error(env, page: .connect, setLiquidError: false); return nil
        }
        let revokedSet = Set(outcome.revokedGrantIds)
        activeSubShareGrants.removeAll { revokedSet.contains($0.grantId) || $0.grantId == grantId }
        showToast(localeStore.ui(_Uk.subs_share_revoked_toast), tone: .info, page: .connect, logToRuntime: true)
        return outcome
    }

    @discardableResult
    func respondSubShareRequest(requestId: String, mode: SubShareMode) async -> SubShareDeliveryView? {
        isMutatingSubShare = true
        defer { isMutatingSubShare = false }
        let env = await transport.meshSubSyncRespond(requestId: requestId, mode: mode, locale: localeStore.requestedLocale)
        guard let delivery = applyRespondSubShare(env, requestId: requestId, mode: mode) else { return nil }
        await fetchPeerSubscriptionSummaries()
        return delivery
    }

    @discardableResult
    func revokeSubShareGrant(grantId: String) async -> SubShareRevokeOutcome? {
        isMutatingSubShare = true
        defer { isMutatingSubShare = false }
        let env = await transport.meshSubSyncRevoke(grantId: grantId, locale: localeStore.requestedLocale)
        guard let outcome = applyRevokeSubShare(env, grantId: grantId) else { return nil }
        await fetchPeerSubscriptionSummaries()
        return outcome
    }

    // MARK: - Read-Only Firewall Diagnosis & Recheck Loop

    func diagnoseFirewall() async {
        let env = await transport.firewallDiagnose(os: "macos", locale: localeStore.requestedLocale)
        if env.ok, let diag = env.facts["firewall"]?.decode(FirewallDiagnosis.self) {
            firewallDiagnosis = diag
            if diag.status == .blocked { showFirewallClearedBanner = false }
        }
    }

    @discardableResult
    func recheckFirewall() async -> FirewallDiagnosis? {
        isRecheckingFirewall = true
        defer { isRecheckingFirewall = false }
        let wasBlocked = firewallDiagnosis?.status == .blocked
        let env = await transport.firewallRecheck(os: "macos", locale: localeStore.requestedLocale)
        lastEnvelope = env
        guard env.ok, let diag = env.facts["firewall"]?.decode(FirewallDiagnosis.self) else { return nil }
        firewallDiagnosis = diag
        if wasBlocked && diag.status == .open {
            showFirewallClearedBanner = true
            firewallClearedTask?.cancel()
            firewallClearedTask = Task { [weak self] in
                try? await Task.sleep(nanoseconds: 2_200_000_000)
                guard !Task.isCancelled else { return }
                self?.showFirewallClearedBanner = false
            }
        } else if diag.status == .blocked {
            showFirewallClearedBanner = false
        }
        return diag
    }

    // MARK: - Private Shared Helpers

    @inline(never)
    private func mutateTrustedPeer(
        method: String,
        params: [String: JSONValue],
        reason: String,
        toastKey: String,
        tone: ToastTone,
        removePendingRequestId: String? = nil
    ) async -> TrustedPeerView? {
        isMutatingPeerLifecycle = true
        defer { isMutatingPeerLifecycle = false }
        let env = await _flxCallTrusted(transport, method, params, reason: reason, locale: localeStore.requestedLocale)
        lastEnvelope = env
        guard env.ok, let peer = env.facts["peer"]?.decode(TrustedPeerView.self) else {
            reportWave18Error(env, page: .devices, setLiquidError: true)
            return nil
        }
        if let rid = removePendingRequestId { pendingPairRequests.removeAll { $0.requestId == rid } }
        upsertById(&trustedPeers, item: peer)
        liquidError = nil
        showToast(localeStore.ui(toastKey, "device", peer.deviceName), tone: tone, page: .devices, logToRuntime: true)
        await fetchDevicesCollections()
        return peer
    }

    private func reportWave18Error(_ env: ResponseEnvelope, page: AppPage, setLiquidError: Bool) {
        let errText = env.diagnostic ?? localeStore.renderEnvelopeMessage(env)
        if setLiquidError { liquidError = errText }
        showToast(errText, tone: .error, page: page, logToRuntime: true)
    }

    private func upsertById<T: Identifiable>(_ list: inout [T], item: T) {
        if let idx = list.firstIndex(where: { $0.id == item.id }) { list[idx] = item }
        else { list.append(item) }
    }
}
