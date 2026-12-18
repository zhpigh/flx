// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Multi-account slot pool, 429 cooldown failover, live TTFT/tok/s probing, and local tool scanning.
@MainActor
public extension AppViewModel {
    // MARK: - Multi-Account Slots & Cooldown Failover

    @discardableResult
    func addBrainAccountSlot(endpointId: String, label: String, secret: String? = nil) -> BrainAccountSlot? {
        guard let ep = brainState.config.endpoints.first(where: { $0.id == endpointId }) else { return nil }
        let rawSec = _flxTrim(secret)
        if !rawSec.isEmpty && rawSec.count < 8 {
            brainState.cloudNotice = localeStore.ui("brain.cloud.key_invalid")
            brainState.notifyChange()
            return nil
        }
        let nextIndex = ep.accountSlots.count + 1
        let slotId = "slot-\(nextIndex)-\(Int(Date().timeIntervalSince1970 * 1000) % 10_000)"
        var vref: String? = nil
        var displayLabel = _flxTrim(label)
        if !rawSec.isEmpty {
            let ref = "\(endpointId):\(slotId)"
            _ = brainVault?.saveSecret(ref: ref, secret: rawSec)
            vref = ref
            let masked = SovereignBrainConfig.maskKeyHint(rawSec)
            displayLabel = displayLabel.isEmpty ? masked : "\(displayLabel) (\(masked))"
        }
        if displayLabel.isEmpty { displayLabel = "Account \(nextIndex)" }
        let hasActive = ep.accountSlots.contains { $0.state == "active" }
        let slot = BrainAccountSlot(slotId: slotId, label: displayLabel, state: hasActive ? "standby" : "active", vaultKeyRef: vref)
        mutateBrain { cfg in
            if let idx = cfg.endpoints.firstIndex(where: { $0.id == endpointId }) {
                cfg.endpoints[idx].accountSlots.append(slot)
            }
        }
        brainState.newSlotLabelInput = ""
        brainState.newSlotSecretInput = ""
        brainState.newSlotEndpointId = nil
        brainState.notifyChange()
        return slot
    }

    func removeBrainAccountSlot(endpointId: String, slotId: String) {
        let ref = brainState.config.endpoints.first(where: { $0.id == endpointId })?
            .accountSlots.first(where: { $0.slotId == slotId })?.vaultKeyRef
        if let ref { _ = brainVault?.deleteSecret(ref: ref) }
        mutateBrain { cfg in
            guard let idx = cfg.endpoints.firstIndex(where: { $0.id == endpointId }) else { return }
            cfg.endpoints[idx].accountSlots.removeAll { $0.slotId == slotId }
            if !cfg.endpoints[idx].accountSlots.isEmpty,
               !cfg.endpoints[idx].accountSlots.contains(where: { $0.state == "active" }),
               let availIdx = cfg.endpoints[idx].accountSlots.firstIndex(where: { $0.state != "cooldown" }) {
                cfg.endpoints[idx].accountSlots[availIdx].state = "active"
            }
        }
    }

    /// Marks `slotId` as cooling down (e.g., on 429 quota exhaustion) and, if `quotaFailoverEnabled`,
    /// immediately switches to the next available standby slot on the same endpoint.
    @discardableResult
    func triggerBrainSlotCooldown(
        endpointId: String,
        slotId: String,
        cooldownSecs: Int = 60,
        nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000)
    ) -> String? {
        let clampedSecs = max(1, min(86_400, cooldownSecs))
        let untilMs = nowMs + Int64(clampedSecs) * 1000
        var switchedToSlotId: String? = nil
        mutateBrain { cfg in
            guard let idx = cfg.endpoints.firstIndex(where: { $0.id == endpointId }),
                  let sIdx = cfg.endpoints[idx].accountSlots.firstIndex(where: { $0.slotId == slotId }) else { return }
            cfg.endpoints[idx].accountSlots[sIdx].state = "cooldown"
            cfg.endpoints[idx].accountSlots[sIdx].cooldownUntilMs = untilMs
            guard cfg.quotaFailoverEnabled else { return }
            if let nextIdx = cfg.endpoints[idx].accountSlots.indices.first(where: { j in
                j != sIdx && (cfg.endpoints[idx].accountSlots[j].state != "cooldown"
                    || (cfg.endpoints[idx].accountSlots[j].cooldownUntilMs ?? 0) <= nowMs)
            }) {
                cfg.endpoints[idx].accountSlots[nextIdx].state = "active"
                cfg.endpoints[idx].accountSlots[nextIdx].cooldownUntilMs = nil
                switchedToSlotId = cfg.endpoints[idx].accountSlots[nextIdx].slotId
            }
        }
        return switchedToSlotId
    }

    func refreshExpiredBrainCooldowns(nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000)) {
        mutateBrain { cfg in
            for i in cfg.endpoints.indices {
                var recoveredPrimary = false
                for j in cfg.endpoints[i].accountSlots.indices {
                    if cfg.endpoints[i].accountSlots[j].state == "cooldown",
                       let until = cfg.endpoints[i].accountSlots[j].cooldownUntilMs,
                       nowMs >= until {
                        cfg.endpoints[i].accountSlots[j].state = "standby"
                        cfg.endpoints[i].accountSlots[j].cooldownUntilMs = nil
                        if j == 0 { recoveredPrimary = true }
                    }
                }
                if recoveredPrimary && !cfg.endpoints[i].accountSlots.isEmpty {
                    for j in cfg.endpoints[i].accountSlots.indices {
                        if j == 0 { cfg.endpoints[i].accountSlots[j].state = "active" }
                        else if cfg.endpoints[i].accountSlots[j].state == "active" { cfg.endpoints[i].accountSlots[j].state = "standby" }
                    }
                }
            }
        }
    }

    // MARK: - Real Connectivity & TTFT/tok/s Speedtest Probe + Local Scan

    @discardableResult
    func probeBrainEndpointSpeed(
        endpointId: String,
        modelId: String? = nil,
        allowLoopback: Bool = false,
        session: URLSession = .shared
    ) async -> BrainProbeOutcome? {
        guard let ep = brainState.config.endpoints.first(where: { $0.id == endpointId }) else { return nil }
        brainState.probingEndpointIds.insert(endpointId)
        brainState.notifyChange()
        let activeSlot = ep.accountSlots.first(where: { $0.state == "active" }) ?? ep.accountSlots.first
        let secret = activeSlot?.vaultKeyRef.flatMap { brainVault?.readSecret(ref: $0) }
        let outcome = await BrainLiveNetworkClient.probeEndpoint(ep, apiKey: secret, allowLoopback: allowLoopback, session: session)
        brainState.probingEndpointIds.remove(endpointId)
        let targetModelId = _flxTrim(modelId).isEmpty ? (ep.selectedModelId ?? ep.models.first?.id) : _flxTrim(modelId)
        mutateBrain { cfg in
            guard let idx = cfg.endpoints.firstIndex(where: { $0.id == endpointId }) else { return }
            if !outcome.discoveredModels.isEmpty {
                let existingById = Dictionary(uniqueKeysWithValues: cfg.endpoints[idx].models.map { ($0.id, $0) })
                var merged: [BrainModelEntry] = []
                for var dm in outcome.discoveredModels {
                    if let prev = existingById[dm.id] {
                        dm.benchStatus = prev.benchStatus; dm.ttftMs = prev.ttftMs; dm.tokPerSec = prev.tokPerSec
                    }
                    merged.append(dm)
                }
                cfg.endpoints[idx].models = merged
                if cfg.endpoints[idx].selectedModelId == nil { cfg.endpoints[idx].selectedModelId = merged.first?.id }
            }
            let effectiveMid = targetModelId ?? cfg.endpoints[idx].selectedModelId ?? cfg.endpoints[idx].models.first?.id ?? "default"
            if let mIdx = cfg.endpoints[idx].models.firstIndex(where: { $0.id == effectiveMid }) {
                cfg.endpoints[idx].models[mIdx].benchStatus = outcome.status
                cfg.endpoints[idx].models[mIdx].ttftMs = outcome.ttftMs
                cfg.endpoints[idx].models[mIdx].tokPerSec = outcome.tokPerSec
            } else {
                cfg.endpoints[idx].models.append(BrainModelEntry(
                    id: effectiveMid, displayName: effectiveMid,
                    capabilities: cfg.endpoints[idx].capabilities,
                    supportsReasoning: cfg.endpoints[idx].supportsReasoning,
                    benchStatus: outcome.status, ttftMs: outcome.ttftMs, tokPerSec: outcome.tokPerSec
                ))
                if cfg.endpoints[idx].selectedModelId == nil { cfg.endpoints[idx].selectedModelId = effectiveMid }
            }
        }
        if outcome.status == "rate_limited_429", let active = activeSlot {
            _ = triggerBrainSlotCooldown(endpointId: endpointId, slotId: active.slotId, cooldownSecs: outcome.retryAfterSecs ?? 60)
        }
        brainState.notifyChange()
        return outcome
    }

    func scanLocalBrainTools(session: URLSession = .shared) async {
        brainState.isScanningLocal = true
        brainState.notifyChange()
        let discovered = await BrainLiveNetworkClient.scanLocalTools(session: session)
        brainState.isScanningLocal = false
        mutateBrain { cfg in
            for item in discovered where item.effectiveKind == .localTool {
                if let idx = cfg.endpoints.firstIndex(where: { $0.id == item.id || ($0.effectiveKind == .localTool && $0.provider.lowercased() == item.provider.lowercased()) }) {
                    cfg.endpoints[idx].installed = true
                    cfg.endpoints[idx].loggedIn = true
                    if !item.models.isEmpty {
                        cfg.endpoints[idx].models = item.models
                        if cfg.endpoints[idx].selectedModelId == nil { cfg.endpoints[idx].selectedModelId = item.models.first?.id }
                    }
                } else {
                    cfg.endpoints.append(item)
                }
            }
            if cfg.primaryEndpointId == nil {
                cfg.primaryEndpointId = cfg.primaryEligibleEndpoints.first?.id
            }
        }
        brainState.notifyChange()
    }
}
