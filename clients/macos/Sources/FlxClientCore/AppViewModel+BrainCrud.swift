// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Full live CRUD & model selection actions for `sovereign.brain.v1`.
@MainActor
public extension AppViewModel {
    internal var brainVault: SovereignVaultStore? {
        guard let dir = sovereignBrainStore?.directoryURL else { return nil }
        return SovereignVaultStore(directoryURL: dir)
    }

    // MARK: - Select Model / Toggle Enabled / Edit / Delete

    func selectBrainModel(endpointId: String, modelId: String, displayName: String? = nil) {
        let mid = _flxTrim(modelId)
        guard !mid.isEmpty else { return }
        mutateBrain { cfg in
            guard let idx = cfg.endpoints.firstIndex(where: { $0.id == endpointId }) else { return }
            cfg.endpoints[idx].selectedModelId = mid
            if !cfg.endpoints[idx].models.contains(where: { $0.id == mid }) {
                let prov = cfg.endpoints[idx].provider
                let entry = BrainModelEntry(
                    id: mid,
                    displayName: _flxTrim(displayName).isEmpty ? mid : _flxTrim(displayName),
                    capabilities: BrainCloudModelParser.inferCapabilities(provider: prov, modelId: mid),
                    supportsReasoning: BrainCloudModelParser.inferSupportsReasoning(provider: prov, modelId: mid)
                )
                cfg.endpoints[idx].models.append(entry)
            }
        }
    }

    func setBrainEndpointEnabled(_ endpointId: String, enabled: Bool) {
        mutateBrain { cfg in
            guard let idx = cfg.endpoints.firstIndex(where: { $0.id == endpointId }) else { return }
            cfg.endpoints[idx].enabled = enabled
            if !enabled && cfg.primaryEndpointId == endpointId {
                cfg.primaryEndpointId = cfg.endpoints.first(where: {
                    $0.id != endpointId && $0.enabled && $0.effectiveKind != .externalAgent
                        && ($0.effectiveKind == .cloudApi || ($0.installed && $0.loggedIn))
                })?.id
            } else if enabled && cfg.primaryEndpointId == nil && cfg.endpoints[idx].effectiveKind != .externalAgent {
                cfg.primaryEndpointId = endpointId
            }
        }
    }

    func beginEditingBrainEndpoint(_ endpointId: String) {
        guard let ep = brainState.config.endpoints.first(where: { $0.id == endpointId }) else { return }
        brainState.editingEndpointId = ep.id
        brainState.editDisplayNameInput = ep.displayName
        brainState.editBaseUrlInput = ep.baseUrl ?? SovereignBrainConfig.defaultCloudEndpointUrl(for: ep.provider) ?? ""
        brainState.editModelIdInput = ep.selectedModelId ?? ep.models.first?.id ?? ""
        brainState.editApiKeyInput = ""
        brainState.editRoute = ep.networkRoute
        brainState.editGuardrail = ep.externalGuardrail
        brainState.editEnabled = ep.enabled
        brainState.cloudNotice = nil
        brainState.notifyChange()
    }

    func cancelEditingBrainEndpoint() {
        brainState.editingEndpointId = nil
        brainState.editApiKeyInput = ""
        brainState.cloudNotice = nil
        brainState.notifyChange()
    }

    @discardableResult
    func saveEditedBrainEndpoint(
        endpointId: String,
        displayName: String,
        baseUrl: String?,
        selectedModelId: String?,
        newApiKey: String? = nil,
        networkRoute: BrainNetworkRoute? = nil,
        externalGuardrail: BrainExternalGuardrail? = nil,
        enabled: Bool? = nil,
        allowLoopback: Bool = false
    ) -> Bool {
        guard let existing = brainState.config.endpoints.first(where: { $0.id == endpointId }) else { return false }
        let cleanName = _flxTrim(displayName)
        let cleanUrl = _flxTrim(baseUrl)
        let effLoopback = allowLoopback || existing.provider.lowercased() == "custom_openai"
        if existing.effectiveKind == .cloudApi && !cleanUrl.isEmpty {
            guard BrainCloudModelParser.isSafeCloudUrl(cleanUrl, allowLoopback: effLoopback) else {
                brainState.cloudNotice = localeStore.ui("brain.cloud.invalid_url")
                brainState.notifyChange()
                return false
            }
        }
        let rawKey = _flxTrim(newApiKey)
        if !rawKey.isEmpty && rawKey.count < 8 {
            brainState.cloudNotice = localeStore.ui("brain.cloud.key_invalid")
            brainState.notifyChange()
            return false
        }
        let cleanModel = _flxTrim(selectedModelId)
        var vaultRefToWrite: (String, String)? = nil
        var maskedLabel: String? = nil
        if !rawKey.isEmpty {
            let ref = "\(endpointId):slot-primary"
            vaultRefToWrite = (ref, rawKey)
            maskedLabel = SovereignBrainConfig.maskKeyHint(rawKey)
        }
        if let pair = vaultRefToWrite { _ = brainVault?.saveSecret(ref: pair.0, secret: pair.1) }
        mutateBrain { cfg in
            guard let idx = cfg.endpoints.firstIndex(where: { $0.id == endpointId }) else { return }
            if !cleanName.isEmpty { cfg.endpoints[idx].displayName = cleanName }
            if existing.effectiveKind == .cloudApi {
                cfg.endpoints[idx].baseUrl = cleanUrl.isEmpty ? nil : cleanUrl
            }
            if let route = networkRoute { cfg.endpoints[idx].networkRoute = route }
            if let g = externalGuardrail, cfg.endpoints[idx].effectiveKind == .externalAgent {
                cfg.endpoints[idx].externalGuardrail = g
            }
            if let en = enabled { cfg.endpoints[idx].enabled = en }
            if !cleanModel.isEmpty {
                cfg.endpoints[idx].selectedModelId = cleanModel
                if !cfg.endpoints[idx].models.contains(where: { $0.id == cleanModel }) {
                    let prov = cfg.endpoints[idx].provider
                    cfg.endpoints[idx].models.append(BrainModelEntry(
                        id: cleanModel, displayName: cleanModel,
                        capabilities: BrainCloudModelParser.inferCapabilities(provider: prov, modelId: cleanModel),
                        supportsReasoning: BrainCloudModelParser.inferSupportsReasoning(provider: prov, modelId: cleanModel)
                    ))
                }
            }
            if let pair = vaultRefToWrite, let mask = maskedLabel {
                let slot = BrainAccountSlot(slotId: "slot-primary", label: mask, state: "active", vaultKeyRef: pair.0)
                if cfg.endpoints[idx].accountSlots.isEmpty {
                    cfg.endpoints[idx].accountSlots = [slot]
                } else {
                    cfg.endpoints[idx].accountSlots[0].label = mask
                    cfg.endpoints[idx].accountSlots[0].vaultKeyRef = pair.0
                }
            }
            if cfg.endpoints[idx].enabled == false && cfg.primaryEndpointId == endpointId {
                cfg.primaryEndpointId = cfg.endpoints.first(where: {
                    $0.id != endpointId && $0.enabled && $0.effectiveKind != .externalAgent
                })?.id
            }
        }
        brainState.editingEndpointId = nil
        brainState.editApiKeyInput = ""
        brainState.cloudNotice = nil
        brainState.notifyChange()
        return true
    }

    func deleteBrainEndpoint(_ endpointId: String) {
        let removedRefs: [String] = brainState.config.endpoints
            .first(where: { $0.id == endpointId })?
            .accountSlots.compactMap(\.vaultKeyRef) ?? []
        for ref in removedRefs { _ = brainVault?.deleteSecret(ref: ref) }
        mutateBrain { cfg in
            cfg.endpoints.removeAll { $0.id == endpointId }
            for (slotKey, mappedId) in cfg.scenarioSlots where mappedId == endpointId {
                cfg.scenarioSlots.removeValue(forKey: slotKey)
            }
            if cfg.primaryEndpointId == endpointId {
                cfg.primaryEndpointId = cfg.primaryEligibleEndpoints.first?.id
            }
        }
        if brainState.expandedToolId == endpointId { brainState.expandedToolId = nil }
        if brainState.editingEndpointId == endpointId { brainState.editingEndpointId = nil }
        if brainState.pendingDeleteEndpointId == endpointId { brainState.pendingDeleteEndpointId = nil }
        brainState.notifyChange()
    }

    // MARK: - Add Cloud Model + Real `/v1/models` Fetch + Add External Assistant

    func openAddBrainModal(provider: String? = nil, category: Int = 0) {
        let prov = _flxTrim(provider).lowercased()
        if !prov.isEmpty {
            brainState.activeCloudProvider = prov
            brainState.cloudBaseUrlInput = SovereignBrainConfig.defaultCloudEndpointUrl(for: prov) ?? ""
            brainState.addModalCategory = 0
        } else {
            brainState.addModalCategory = category
            if brainState.cloudBaseUrlInput.isEmpty {
                brainState.cloudBaseUrlInput = SovereignBrainConfig.defaultCloudEndpointUrl(for: brainState.activeCloudProvider) ?? ""
            }
        }
        brainState.addDisplayNameInput = ""
        brainState.addManualModelInput = ""
        brainState.addSelectedModelId = ""
        brainState.addFetchedModels = []
        brainState.cloudKeyInput = ""
        brainState.cloudNotice = nil
        brainState.addModelExpanded = true
        brainState.notifyChange()
    }

    @discardableResult
    func fetchCloudModelsPreview(
        provider: String,
        baseUrl: String,
        apiKey: String,
        allowLoopback: Bool = false,
        session: URLSession = .shared
    ) async -> [BrainModelEntry] {
        let prov = _flxTrim(provider).lowercased()
        let key = _flxTrim(apiKey)
        let effUrl = _flxTrim(baseUrl).isEmpty ? (SovereignBrainConfig.defaultCloudEndpointUrl(for: prov) ?? "") : _flxTrim(baseUrl)
        let effLoopback = allowLoopback || prov == "custom_openai"
        guard BrainCloudModelParser.isSafeCloudUrl(effUrl, allowLoopback: effLoopback) else {
            brainState.cloudNotice = localeStore.ui("brain.cloud.invalid_url")
            brainState.notifyChange()
            return []
        }
        if !key.isEmpty && key.count < 8 {
            brainState.cloudNotice = localeStore.ui("brain.cloud.key_invalid")
            brainState.notifyChange()
            return []
        }
        brainState.isFetchingModels = true
        brainState.cloudNotice = nil
        brainState.notifyChange()
        let res = await BrainLiveNetworkClient.fetchModels(
            provider: prov, baseUrl: effUrl, apiKey: key.isEmpty ? nil : key,
            allowLoopback: effLoopback, session: session
        )
        brainState.isFetchingModels = false
        if !res.models.isEmpty {
            brainState.addFetchedModels = res.models
            if brainState.addSelectedModelId.isEmpty { brainState.addSelectedModelId = res.models[0].id }
            let speedText = BrainSpeedFormatter.formatSpeed(ttftMs: res.ttftMs, tokPerSec: nil, localeStore: localeStore)
            brainState.cloudNotice = localeStore.ui("brain.cloud.fetched_count", params: ["count": "\(res.models.count)", "speed": speedText])
        } else if let sk = BrainSpeedFormatter.statusCopyKey(for: res.status) {
            brainState.cloudNotice = localeStore.ui(sk)
        }
        brainState.notifyChange()
        return res.models
    }

    @discardableResult
    func saveAddedCloudEndpoint(
        provider: String,
        displayName: String,
        baseUrl: String,
        apiKey: String,
        selectedModelId: String,
        fetchedModels: [BrainModelEntry],
        setAsPrimary: Bool = false,
        allowLoopback: Bool = false
    ) -> BrainEndpointEntry? {
        let prov = _flxTrim(provider).lowercased()
        let effUrl = _flxTrim(baseUrl).isEmpty ? (SovereignBrainConfig.defaultCloudEndpointUrl(for: prov) ?? "") : _flxTrim(baseUrl)
        let effLoopback = allowLoopback || prov == "custom_openai"
        guard BrainCloudModelParser.isSafeCloudUrl(effUrl, allowLoopback: effLoopback) else {
            brainState.cloudNotice = localeStore.ui("brain.cloud.invalid_url")
            brainState.notifyChange()
            return nil
        }
        let rawKey = _flxTrim(apiKey)
        if !rawKey.isEmpty && rawKey.count < 8 {
            brainState.cloudNotice = localeStore.ui("brain.cloud.key_invalid")
            brainState.notifyChange()
            return nil
        }
        let existing = brainState.config.cloudEndpoints.first { $0.provider.lowercased() == prov && prov != "custom_openai" }
        let epId = existing?.id ?? (prov == "custom_openai" ? "cloud-custom-\(Int(Date().timeIntervalSince1970))" : "cloud-\(prov)")
        let cleanName = _flxTrim(displayName).isEmpty ? prov.capitalized : _flxTrim(displayName)
        var models = fetchedModels
        let selId = _flxTrim(selectedModelId).isEmpty ? (models.first?.id ?? "") : _flxTrim(selectedModelId)
        if !selId.isEmpty && !models.contains(where: { $0.id == selId }) {
            models.insert(BrainModelEntry(
                id: selId, displayName: selId,
                capabilities: BrainCloudModelParser.inferCapabilities(provider: prov, modelId: selId),
                supportsReasoning: BrainCloudModelParser.inferSupportsReasoning(provider: prov, modelId: selId)
            ), at: 0)
        }
        var slots = existing?.accountSlots ?? []
        if !rawKey.isEmpty {
            let ref = "\(epId):slot-primary"
            _ = brainVault?.saveSecret(ref: ref, secret: rawKey)
            let masked = SovereignBrainConfig.maskKeyHint(rawKey)
            let slot = BrainAccountSlot(slotId: "slot-primary", label: masked, state: "active", vaultKeyRef: ref)
            if let sIdx = slots.firstIndex(where: { $0.slotId == "slot-primary" || $0.slotId == "default" }) {
                slots[sIdx] = slot
            } else {
                slots.insert(slot, at: 0)
            }
        }
        let caps = Array(Set(models.flatMap(\.capabilities) + ["chat"])).sorted()
        let entry = BrainEndpointEntry(
            id: epId, displayName: cleanName, kind: .cloudApi, provider: prov,
            brandIconId: SovereignBrainConfig.canonicalBrandIconId(kind: .cloudApi, providerOrId: prov),
            enabled: true, baseUrl: effUrl, selectedModelId: selId.isEmpty ? nil : selId,
            models: models, capabilities: caps, accountSlots: slots,
            networkRoute: existing?.networkRoute ?? .followFlxSmart,
            installed: true, loggedIn: true
        )
        mutateBrain { cfg in
            if let idx = cfg.endpoints.firstIndex(where: { $0.id == epId }) {
                cfg.endpoints[idx] = entry
            } else {
                cfg.endpoints.append(entry)
            }
            if setAsPrimary || cfg.primaryEndpointId == nil {
                cfg.primaryEndpointId = epId
            }
        }
        brainState.cloudKeyInput = ""
        brainState.addManualModelInput = ""
        brainState.addModelExpanded = false
        brainState.activeTab = 1
        brainState.notifyChange()
        return entry
    }

    @discardableResult
    func addExternalBrainAssistant(
        name: String,
        provider: String,
        guardrail: BrainExternalGuardrail = .readOnlyQa
    ) -> BrainEndpointEntry? {
        let cleanName = _flxTrim(name)
        let prov = _flxTrim(provider).lowercased()
        guard !cleanName.isEmpty else { return nil }
        let safeProv = prov.isEmpty ? "external_bot" : prov
        let epId = "ext-\(safeProv)-\(Int(Date().timeIntervalSince1970 * 1000) % 100_000)"
        let entry = BrainEndpointEntry(
            id: epId, displayName: cleanName, kind: .externalAgent, provider: safeProv,
            brandIconId: SovereignBrainConfig.canonicalBrandIconId(kind: .externalAgent, providerOrId: safeProv),
            enabled: true, capabilities: ["delegate"],
            externalGuardrail: guardrail, installed: true, loggedIn: true
        )
        mutateBrain { cfg in cfg.endpoints.append(entry) }
        brainState.newExternalNameInput = ""
        brainState.addModelExpanded = false
        brainState.activeTab = 2
        brainState.notifyChange()
        return entry
    }
}
