// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 48 `sovereign.brain.v1` view-model bindings: shared `brains.json` hot sync +
/// live Wave 46/47 daemon `brain.*` UDS RPC orchestration.
@MainActor
public extension AppViewModel {
    func startSovereignBrainSync() {
        guard let store = sovereignBrainStore else { return }
        brainState.config = store.current; brainState.notifyChange()
        store.setOnExternalChange { [weak self] cfg in self?.brainState.config = cfg; self?.brainState.notifyChange() }
        store.startWatching()
    }

    func stopSovereignBrainSync() {
        sovereignBrainStore?.setOnExternalChange(nil); sovereignBrainStore?.stopWatching()
    }

    func reloadBrainConfig() {
        if let store = sovereignBrainStore { brainState.config = store.reloadNow(); brainState.notifyChange() }
    }

    @inline(never)
    internal func mutateBrain(_ body: (inout SovereignBrainConfig) -> Void) {
        if let store = sovereignBrainStore { _ = store.mutateAndWrite(body); brainState.config = store.current }
        else { body(&brainState.config) }
        brainState.notifyChange()
    }

    func setBrainPrimary(_ id: String) {
        mutateBrain { cfg in
            guard let ep = cfg.endpoints.first(where: { $0.id == id }),
                  ep.effectiveKind != .externalAgent else { return }
            cfg.primaryEndpointId = id
        }
    }
    func setBrainReasoningEffort(_ effort: BrainReasoningEffort) { mutateBrain { $0.reasoningEffort = effort } }
    func setBrainQuotaFailover(_ on: Bool) { mutateBrain { $0.quotaFailoverEnabled = on } }
    func setBrainBudget(enabled: Bool, autoDegradeToLocal: Bool) {
        mutateBrain { $0.budgetEnabled = enabled; $0.budgetAutoDegradeToLocal = autoDegradeToLocal }
    }
    func selectBrainCloudModel(endpointId: String, modelId: String) {
        mutateBrain { if let i = $0.endpoints.firstIndex(where: { $0.id == endpointId }) { $0.endpoints[i].selectedModelId = modelId } }
    }
    func setBrainExternalGuardrail(_ g: BrainExternalGuardrail, endpointId: String) {
        mutateBrain { if let i = $0.endpoints.firstIndex(where: { $0.id == endpointId && $0.kind == .externalAgent }) { $0.endpoints[i].externalGuardrail = g } }
    }
    func setBrainScenarioSlot(_ slotKey: String, endpointId: String?) {
        mutateBrain { cfg in
            let eid = _flxTrim(endpointId)
            if slotKey == "privacy_local", !eid.isEmpty,
               !cfg.endpoints.contains(where: { $0.id == eid && $0.isLocalOfflineCapable }) { return }
            if !eid.isEmpty { cfg.scenarioSlots[slotKey] = eid } else { cfg.scenarioSlots.removeValue(forKey: slotKey) }
        }
    }
    func switchBrainAccountSlot(endpointId: String, slotId: String) {
        mutateBrain { cfg in
            guard let i = cfg.endpoints.firstIndex(where: { $0.id == endpointId }) else { return }
            for j in cfg.endpoints[i].accountSlots.indices {
                if cfg.endpoints[i].accountSlots[j].slotId == slotId { cfg.endpoints[i].accountSlots[j].state = "active" }
                else if cfg.endpoints[i].accountSlots[j].state == "active" { cfg.endpoints[i].accountSlots[j].state = "standby" }
            }
        }
    }
    func setBrainNetworkRoute(_ route: BrainNetworkRoute, endpointId: String? = nil) {
        mutateBrain { cfg in
            for i in cfg.endpoints.indices where endpointId == nil || cfg.endpoints[i].id == endpointId {
                cfg.endpoints[i].networkRoute = route
            }
        }
        let ep = brainState.config.cloudEndpoints.first ?? brainState.config.primaryEndpoint
        let model = ep?.selectedModelId ?? ep?.models.first?.id
        if !_flxTrim(model).isEmpty || !_flxTrim(ep?.baseUrl).isEmpty {
            _flxRunTask { await self.probeBrainRoute(model: model, endpoint: ep?.baseUrl, overrideMode: route) }
        }
    }

    func openBrainShareModal(endpointId: String? = nil) {
        brainState.shareTargetEndpointId = endpointId ?? brainState.config.primaryEndpoint?.id
        brainState.shareStep = 1; brainState.shareError = nil; brainState.shareNotice = nil
        brainState.isShareModalPresented = true; brainState.notifyChange()
        _flxRunTask { await self.fetchBrainSyncStatus() }
    }

    func dismissBrainShareModal() {
        brainState.isShareModalPresented = false; brainState.shareError = nil; brainState.notifyChange()
    }

    /// Gate for on-demand AI features (e.g. smart troubleshooting / natural-language rules).
    /// Zero noise normally; surfaces a gentle notice with a direct link to Settings -> AI & Models
    /// only when the user explicitly clicks an AI feature while no model is configured.
    @discardableResult
    func requestOnDemandAiFeature() -> Bool {
        if !brainState.config.isColdStart {
            if brainState.aiRequiredNoticeVisible {
                brainState.aiRequiredNoticeVisible = false
                brainState.notifyChange()
            }
            return true
        }
        brainState.aiRequiredNoticeVisible = true
        brainState.notifyChange()
        return false
    }

    func dismissOnDemandAiNotice() {
        guard brainState.aiRequiredNoticeVisible else { return }
        brainState.aiRequiredNoticeVisible = false
        brainState.notifyChange()
    }

    @inline(never)
    private func _execBrainRpc(_ method: String, _ extra: [String: JSONValue] = [:], mutating: Bool = false) async -> ResponseEnvelope {
        if mutating { brainState.isMutatingShare = true; brainState.shareError = nil; brainState.shareNotice = nil; brainState.notifyChange() }
        let env = await transport.callBrainRpc(method, extra: extra, locale: localeStore.requestedLocale)
        if mutating { brainState.isMutatingShare = false; brainState.notifyChange() }
        return env
    }

    @inline(never)
    private func _applySyncStatus(_ env: ResponseEnvelope) -> BrainSyncStatusView? {
        guard env.ok else { return nil }
        let s = env.facts["sync"]
        var revoked: [String] = []
        if case .array(let items) = s?["revoked_device_ids"] { for it in items { if let str = it.stringValue { revoked.append(str) } } }
        let view = BrainSyncStatusView(
            syncEpoch: s?["sync_epoch"]?.uint64Value ?? 1,
            activeDevices: Int(s?["active_devices"]?.uint64Value ?? 0),
            revokedDevices: Int(s?["revoked_devices"]?.uint64Value ?? 0),
            wearableDevices: Int(s?["wearable_devices"]?.uint64Value ?? 0),
            activeLeases: Int(env.facts["active_leases"]?.uint64Value ?? 0),
            revokedLeases: Int(env.facts["revoked_leases"]?.uint64Value ?? 0),
            oriCrdtEpoch: env.facts["ori_crdt_epoch"]?.uint64Value ?? 1,
            revokedDeviceIds: revoked
        )
        brainState.syncStatus = view; brainState.notifyChange()
        return view
    }

    @inline(never)
    private func _applyLeaseIssued(_ env: ResponseEnvelope, fallbackKind: String, subjectId: String, maxCalls: UInt32) -> BrainLeaseIssuedView? {
        guard env.ok, let lo = env.facts["lease"], let lid = lo["lease_id"]?.stringValue, let tok = env.facts["token"]?.stringValue else {
            brainState.shareError = localeStore.renderEnvelopeMessage(env); brainState.notifyChange(); return nil
        }
        let issued = BrainLeaseIssuedView(
            leaseId: lid, kind: lo["kind"]?.stringValue ?? fallbackKind, subjectId: lo["subject_id"]?.stringValue ?? subjectId,
            pureInferenceNoTools: lo["pure_inference_no_tools"]?.boolValue ?? true, zeroKeyOnly: lo["zero_key_only"]?.boolValue ?? true,
            maxCalls: UInt32(lo["max_calls"]?.uint64Value ?? UInt64(maxCalls)),
            remainingCalls: UInt32(lo["remaining_calls"]?.uint64Value ?? UInt64(maxCalls)),
            expiresAtMs: lo["expires_at_ms"]?.uint64Value ?? 0, tokenFingerprint: lo["token_fingerprint"]?.stringValue ?? "",
            oneTimeToken: tok, revoked: lo["revoked"]?.boolValue ?? false
        )
        brainState.lastIssuedLease = issued; brainState.notifyChange()
        return issued
    }

    @inline(never)
    private func _applyRouteDecision(_ env: ResponseEnvelope) -> BrainRouteDecisionView? {
        guard env.ok, let dec = env.facts["decision"] else {
            if !env.ok {
                brainState.cloudNotice = localeStore.renderEnvelopeMessage(env)
                brainState.notifyChange()
            }
            return nil
        }
        let v = BrainRouteDecisionView(
            target: dec["target"]?.stringValue ?? "direct", region: dec["region"]?.stringValue ?? "unknown",
            selectedOutbound: dec["selected_outbound"]?.stringValue, blocked: dec["blocked"]?.boolValue ?? false
        )
        brainState.lastRouteDecision = v; brainState.notifyChange()
        return v
    }

    @discardableResult
    func fetchBrainSyncStatus() async -> BrainSyncStatusView? {
        _applySyncStatus(await _execBrainRpc("brain.sync.status"))
    }

    @inline(never)
    private func _failShare(_ key: String) -> BrainLeaseIssuedView? {
        brainState.shareError = localeStore.ui(key); brainState.shareNotice = nil; brainState.notifyChange()
        return nil
    }

    @inline(never)
    private func _prepShareLease(
        target: BrainShareTarget, subjectId: String, allowedModels: [String],
        maxCalls: UInt32, ttlHours: Int, deviceId: String?, parentDeviceId: String?
    ) -> [String: JSONValue]? {
        guard (1...BrainShareTarget.maxLeaseTtlHours).contains(ttlHours) else { _ = _failShare("brain.share.expiry_exceeded"); return nil }
        var extra: [String: JSONValue] = [
            "kind": .string(target.daemonLeaseKind), "subject_id": .string(subjectId),
            "max_calls": .int(Int64(maxCalls)), "ttl_secs": .int(Int64(ttlHours * 3600)),
            "pure_inference_no_tools": .bool(true)
        ]
        if target == .wearables {
            let wid = _flxTrim(deviceId ?? brainState.wearableDeviceIdInput)
            let pid = _flxTrim(parentDeviceId ?? brainState.wearableParentDeviceIdInput)
            guard !wid.isEmpty, !pid.isEmpty else { _ = _failShare("brain.share.wearable_ids_required"); return nil }
            extra["device_id"] = .string(wid); extra["parent_device_id"] = .string(pid)
        }
        let ep = brainState.shareTargetEndpointId.flatMap { id in brainState.config.endpoints.first { $0.id == id } } ?? brainState.config.primaryEndpoint
        let models = allowedModels.isEmpty ? [ep?.selectedModelId ?? ep?.models.first?.id ?? "default-model"] : allowedModels
        extra["allowed_models"] = .array(models.map(JSONValue.string))
        return extra
    }

    @discardableResult
    @inline(never)
    func issueBrainShareLease(
        target: BrainShareTarget, subjectId: String = "guest-share",
        allowedModels: [String] = [], maxCalls: UInt32 = 100, ttlHours: Int = 24,
        deviceId: String? = nil, parentDeviceId: String? = nil
    ) async -> BrainLeaseIssuedView? {
        guard let extra = _prepShareLease(target: target, subjectId: subjectId, allowedModels: allowedModels, maxCalls: maxCalls, ttlHours: ttlHours, deviceId: deviceId, parentDeviceId: parentDeviceId) else { return nil }
        let issued = _applyLeaseIssued(await _execBrainRpc("brain.lease.issue", extra, mutating: true), fallbackKind: target.daemonLeaseKind, subjectId: subjectId, maxCalls: maxCalls)
        if issued != nil { _ = await fetchBrainSyncStatus() }
        return issued
    }

    @discardableResult
    func revokeBrainLease(_ leaseId: String, reason: String = "manual_revoke") async -> Bool {
        await _runRevoke("brain.lease.revoke", ["lease_id": .string(leaseId), "reason": .string(reason)], leaseId: leaseId)
    }

    @discardableResult
    func revokeBrainDevice(_ deviceId: String, reason: String = "lost_device_revoke") async -> Bool {
        let id = _flxTrim(deviceId)
        guard !id.isEmpty else { return false }
        return await _runRevoke("brain.device.revoke", ["device_id": .string(id), "reason": .string(reason)], leaseId: nil)
    }

    private func _runRevoke(_ method: String, _ extra: [String: JSONValue], leaseId: String?) async -> Bool {
        let env = await _execBrainRpc(method, extra, mutating: true)
        guard env.ok else { brainState.shareError = localeStore.renderEnvelopeMessage(env); brainState.notifyChange(); return false }
        if let lid = leaseId, brainState.lastIssuedLease?.leaseId == lid { brainState.lastIssuedLease?.revoked = true }
        brainState.shareNotice = localeStore.ui(_Uk.brain_share_revoked_done); brainState.notifyChange()
        _ = await fetchBrainSyncStatus()
        return true
    }

    @discardableResult
    @inline(never)
    func probeBrainRoute(model: String?, endpoint: String?, overrideMode: BrainNetworkRoute = .followFlxSmart) async -> BrainRouteDecisionView? {
        let m = _flxTrim(model), e = _flxTrim(endpoint)
        guard !m.isEmpty || !e.isEmpty else {
            brainState.cloudNotice = localeStore.ui(_Uk.brain_cloud_model_or_endpoint_required); brainState.notifyChange()
            return nil
        }
        if brainState.cloudNotice != nil { brainState.cloudNotice = nil; brainState.notifyChange() }
        var extra: [String: JSONValue] = ["override_mode": .string(overrideMode.rpcOverrideMode), "privacy_sensitive": .bool(false)]
        if !m.isEmpty { extra["model"] = .string(m) }
        if !e.isEmpty { extra["endpoint"] = .string(e) }
        return _applyRouteDecision(await _execBrainRpc("brain.route_model", extra))
    }

    /// Format a live `brain.route_model` decision into concise human-readable copy.
    func formatBrainRouteDecision(_ decision: BrainRouteDecisionView) -> String {
        if decision.blocked { return localeStore.ui(_Uk.brain_cloud_route_result_blocked) }
        if _flxTrimLow(decision.target) == "direct" {
            return localeStore.ui(_Uk.brain_cloud_route_result_direct)
        }
        let outbound = _flxTrim(decision.selectedOutbound)
        if !outbound.isEmpty {
            return localeStore.ui(_Uk.brain_cloud_route_result_flx, "outbound", outbound)
        }
        return localeStore.ui(_Uk.brain_cloud_route_result_flx_auto)
    }

    @inline(never)
    private func _prepCloudBrainTest(provider: String, displayName: String) -> (String?, String?, BrainNetworkRoute)? {
        let prov = _flxTrimLow(provider)
        let rawKey = _flxTrim(brainState.cloudKeyInput)
        let customAddr = _flxTrim(brainState.cloudBaseUrlInput)
        let existing = brainState.config.cloudEndpoints.first { _flxLow($0.provider) == prov }
        let defaultAddr = SovereignBrainConfig.defaultCloudEndpointUrl(for: prov)
        let effectiveAddr = !customAddr.isEmpty ? customAddr : _flxTrim(existing?.baseUrl ?? defaultAddr)
        if !rawKey.isEmpty {
            guard rawKey.count >= 8 else { brainState.cloudNotice = localeStore.ui(_Uk.brain_cloud_key_invalid); brainState.notifyChange(); return nil }
            if effectiveAddr.isEmpty && existing?.selectedModelId == nil && (existing?.models.isEmpty ?? true) {
                brainState.cloudNotice = localeStore.ui(_Uk.brain_cloud_model_or_endpoint_required); brainState.notifyChange(); return nil
            }
            let masked = SovereignBrainConfig.maskKeyHint(rawKey)
            brainState.cloudKeyInput = ""
            mutateBrain { cfg in
                let slot = BrainAccountSlot(slotId: "default", label: masked, state: "active", vaultKeyRef: "local_masked:\(prov)")
                if let idx = cfg.endpoints.firstIndex(where: { $0.kind == .cloudApi && _flxLow($0.provider) == prov }) {
                    if !customAddr.isEmpty { cfg.endpoints[idx].baseUrl = customAddr }
                    if let sIdx = cfg.endpoints[idx].accountSlots.firstIndex(where: { $0.slotId == "default" }) { cfg.endpoints[idx].accountSlots[sIdx] = slot }
                    else { cfg.endpoints[idx].accountSlots.insert(slot, at: 0) }
                } else {
                    cfg.endpoints.append(BrainEndpointEntry(id: "cloud-\(prov)", displayName: displayName, kind: .cloudApi, provider: prov, baseUrl: effectiveAddr.isEmpty ? nil : effectiveAddr, accountSlots: [slot], networkRoute: .followFlxSmart))
                }
            }
        }
        let ep = brainState.config.cloudEndpoints.first { _flxLow($0.provider) == prov }
        return (ep?.selectedModelId ?? ep?.models.first?.id, effectiveAddr.isEmpty ? nil : effectiveAddr, ep?.networkRoute ?? .followFlxSmart)
    }

    /// Validate any typed cloud key, persist ONLY a masked placeholder status (`•••• xxxx`)
    /// per `sovereign.brain.v1` (zero plaintext in disk/logs/Debug), and probe live routing.
    @discardableResult
    @inline(never)
    func submitCloudBrainTest(provider: String, displayName: String) async -> BrainRouteDecisionView? {
        guard let p = _prepCloudBrainTest(provider: provider, displayName: displayName) else { return nil }
        return await probeBrainRoute(model: p.0, endpoint: p.1, overrideMode: p.2)
    }
}
